//! OpenAI 兼容 /chat/completions 流式翻译（SSE）

use anyhow::Result;

use super::{LlmConfig, TranslateRequest, build_messages};

/// 流式翻译：每收到一段增量就调用 `on_delta`，返回完整译文
pub async fn translate_stream(client: &reqwest::Client, cfg: &LlmConfig, req: &TranslateRequest, on_delta: impl FnMut(&str)) -> Result<String> {
    crate::llm::stream_messages(client, cfg, build_messages(req, cfg.prompt.as_deref()), cfg.temperature, on_delta).await
}
