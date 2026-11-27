//! 通用的 OpenAI 兼容 /chat/completions 调用：流式 / 非流式、JSON 模式、失败重试。翻译和总结共用。

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use futures_util::StreamExt;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::stt::openai::truncate;
use crate::translate::LlmConfig;

/// 一次对话请求
pub struct Chat<'a> {
    pub system: &'a str,
    pub user: &'a str,
    pub temperature: f32,
    pub max_tokens: Option<u32>,
    /// 要求输出 JSON（response_format = json_object）
    pub json: bool,
}

/// 有的服务不支持 response_format：遇到一次后就不再带
static NO_JSON_MODE: AtomicBool = AtomicBool::new(false);

fn body(cfg: &LlmConfig, messages: Vec<Value>, chat: &Chat, stream: bool, json_mode: bool) -> Value {
    let mut body = json!({
        "model": cfg.model,
        "stream": stream,
        "temperature": chat.temperature,
        "messages": messages,
    });
    if let Some(n) = chat.max_tokens {
        body["max_tokens"] = json!(n);
    }
    if json_mode {
        body["response_format"] = json!({ "type": "json_object" });
    }
    if let (Some(Value::Object(extra)), Value::Object(map)) = (&cfg.extra_body, &mut body) {
        for (k, v) in extra {
            map.insert(k.clone(), v.clone());
        }
    }
    body
}

/// 可重试的错误：网络问题、限流、服务端错误
#[derive(Debug)]
struct Retryable(anyhow::Error);
impl std::fmt::Display for Retryable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for Retryable {}

async fn send(client: &reqwest::Client, cfg: &LlmConfig, body: &Value, timeout: Duration) -> Result<reqwest::Response> {
    let url = format!("{}/chat/completions", cfg.base_url.trim_end_matches('/'));
    let resp = client
        .post(&url)
        .bearer_auth(&cfg.api_key)
        .timeout(timeout)
        .json(body)
        .send()
        .await
        .map_err(|e| anyhow!(Retryable(anyhow!("请求大模型服务失败（{url}）：{e}"))))?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        let err = anyhow!("大模型服务返回 {status}：{}", truncate(&text, 300));
        if status.as_u16() == 429 || status.is_server_error() {
            bail!(Retryable(err));
        }
        return Err(err);
    }
    Ok(resp)
}

/// 流式读取 SSE，每段增量回调一次，返回完整文本
pub async fn read_stream(resp: reqwest::Response, mut on_delta: impl FnMut(&str)) -> Result<String> {
    let mut stream = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut full = String::new();
    'outer: while let Some(chunk) = stream.next().await {
        buf.extend_from_slice(&chunk.context("读取大模型输出失败")?);
        // 按行切分；只解码完整的行，避免把多字节汉字切断
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim().strip_prefix("data:") else { continue };
            let data = data.trim();
            if data == "[DONE]" {
                break 'outer;
            }
            let v: Value = match serde_json::from_str(data) {
                Ok(v) => v,
                Err(_) => continue,
            };
            if let Some(err) = v.get("error") {
                bail!("大模型服务报错：{err}");
            }
            if let Some(delta) = v["choices"][0]["delta"]["content"].as_str()
                && !delta.is_empty()
            {
                full.push_str(delta);
                on_delta(delta);
            }
        }
    }
    Ok(full.trim().to_string())
}

/// 流式对话（已拼好的 messages），翻译用
pub async fn stream_messages(client: &reqwest::Client, cfg: &LlmConfig, messages: Vec<Value>, temperature: f32, on_delta: impl FnMut(&str)) -> Result<String> {
    let chat = Chat { system: "", user: "", temperature, max_tokens: None, json: false };
    let resp = send(client, cfg, &body(cfg, messages, &chat, true, false), Duration::from_secs(60)).await.map_err(unwrap_retryable)?;
    read_stream(resp, on_delta).await
}

fn unwrap_retryable(e: anyhow::Error) -> anyhow::Error {
    match e.downcast::<Retryable>() {
        Ok(r) => r.0,
        Err(e) => e,
    }
}

fn messages(chat: &Chat) -> Vec<Value> {
    vec![json!({ "role": "system", "content": chat.system }), json!({ "role": "user", "content": chat.user })]
}

/// 一次对话，失败时退避重试（最多 3 次）。stream 为真时边收边回调（如思维导图）
pub async fn chat(client: &reqwest::Client, cfg: &LlmConfig, chat: &Chat<'_>, mut on_delta: Option<&mut (dyn FnMut(&str) + Send)>) -> Result<String> {
    let timeout = Duration::from_secs(180);
    let mut last_err = None;
    for attempt in 0..3 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(if attempt == 1 { 1500 } else { 4000 })).await;
        }
        let json_mode = chat.json && !NO_JSON_MODE.load(Ordering::Relaxed);
        let stream = on_delta.is_some();
        let resp = match send(client, cfg, &body(cfg, messages(chat), chat, stream, json_mode), timeout).await {
            Ok(r) => r,
            Err(e) if e.downcast_ref::<Retryable>().is_some() => {
                last_err = Some(unwrap_retryable(e));
                continue;
            }
            Err(e) if json_mode && e.to_string().contains("response_format") => {
                // 不支持 JSON 模式：以后都不带，立即重试
                NO_JSON_MODE.store(true, Ordering::Relaxed);
                last_err = Some(e);
                continue;
            }
            Err(e) => return Err(e),
        };
        let res = if let Some(cb) = on_delta.as_deref_mut() {
            read_stream(resp, |d| cb(d)).await
        } else {
            let v: Value = resp.json().await.context("解析大模型输出失败")?;
            if let Some(err) = v.get("error") {
                Err(anyhow!("大模型服务报错：{err}"))
            } else {
                Ok(v["choices"][0]["message"]["content"].as_str().unwrap_or_default().trim().to_string())
            }
        };
        match res {
            Ok(text) if !text.is_empty() => return Ok(text),
            Ok(_) => last_err = Some(anyhow!("大模型返回了空内容")),
            Err(e) => last_err = Some(e),
        }
    }
    Err(last_err.unwrap_or_else(|| anyhow!("大模型调用失败")))
}

/// 要求输出 JSON 的对话：解析失败时（多半是输出太长被截断）提醒模型精简后再请求一次
pub async fn chat_json<T: DeserializeOwned>(client: &reqwest::Client, cfg: &LlmConfig, req: &Chat<'_>) -> Result<T> {
    let text = chat(client, cfg, req, None).await?;
    let first = match parse_json(&text) {
        Ok(v) => return Ok(v),
        Err(e) => e,
    };
    let user = format!("{}\n\n（注意：上一次输出过长被截断了。这次请精简：减少条目数量、每条写短，确保输出完整的 JSON。）", req.user);
    let retry = Chat { system: req.system, user: &user, temperature: req.temperature, max_tokens: req.max_tokens, json: req.json };
    let text = chat(client, cfg, &retry, None).await?;
    parse_json(&text).map_err(|e| anyhow!("{first}；重试后仍然失败：{e}"))
}

/// 宽松解析：去掉 ```json 包裹，截取第一个 { 到最后一个 }
pub fn parse_json<T: DeserializeOwned>(text: &str) -> Result<T> {
    let t = text.trim();
    let t = t.strip_prefix("```json").or_else(|| t.strip_prefix("```")).unwrap_or(t);
    let t = t.strip_suffix("```").unwrap_or(t).trim();
    if let Ok(v) = serde_json::from_str(t) {
        return Ok(v);
    }
    let (Some(a), Some(b)) = (t.find('{'), t.rfind('}')) else { bail!("大模型没有按要求输出 JSON：{}", truncate(t, 200)) };
    serde_json::from_str(&t[a..=b]).map_err(|e| anyhow!("大模型输出的 JSON 无法解析（{e}）：{}", truncate(t, 200)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize, Debug)]
    struct X {
        a: i32,
    }

    #[test]
    fn lenient_json() {
        assert_eq!(parse_json::<X>("{\"a\":1}").unwrap().a, 1);
        assert_eq!(parse_json::<X>("```json\n{\"a\":2}\n```").unwrap().a, 2);
        assert_eq!(parse_json::<X>("好的，结果如下：{\"a\":3} 希望有帮助").unwrap().a, 3);
        assert!(parse_json::<X>("没有 JSON").is_err());
    }
}
