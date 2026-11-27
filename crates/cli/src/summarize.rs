//! 总结的技术验证：对一条历史记录（JSON）生成报告，打印各部分完成的时间

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{Context, Result};
use serde_json::{Value, json};
use tingyi_core::summary::types::PartStatus;
use tingyi_core::summary::{ChunkRule, Line, Regenerate, SessionInfo, Summarizer, SummaryConfig, SummaryEvent};
use tokio::sync::Semaphore;

use crate::config;

pub struct Opts {
    pub live: bool,
    pub concurrency: usize,
    pub model: String,
    pub note_model: String,
    pub chunk_min: u64,
    pub language: String,
}

/// 读历史记录：返回 (句子, 说话人名字, 记录原文)
fn load(file: &Path) -> Result<(Vec<Line>, HashMap<String, String>, Value)> {
    let rec: Value = serde_json::from_slice(&std::fs::read(file)?).context("读取记录失败")?;
    let entries = rec["entries"].as_array().context("记录里没有 entries")?;
    let meeting = entries.iter().any(|e| e["channel"] == "mic") && entries.iter().any(|e| e["channel"] == "system");
    let mut lines = Vec::new();
    let mut per_channel: HashMap<String, std::collections::HashSet<u64>> = HashMap::new();
    for e in entries {
        let ch = e["channel"].as_str().unwrap_or("system").to_string();
        let spk = e["speaker"].as_u64();
        if let Some(s) = spk {
            per_channel.entry(ch.clone()).or_default().insert(s);
        }
        let key = match spk {
            Some(s) => Some(format!("{ch}:{s}")),
            None if meeting => Some(ch.clone()),
            None => None,
        };
        lines.push(Line {
            id: e["id"].as_u64().unwrap_or(0),
            start_ms: e["startMs"].as_u64().unwrap_or(0),
            end_ms: e["endMs"].as_u64().unwrap_or(0),
            speaker: key,
            text: e["text"].as_str().unwrap_or_default().to_string(),
        });
    }
    // 默认名字（与应用的规则一致）
    let mut labels = HashMap::new();
    for l in &lines {
        let Some(k) = &l.speaker else { continue };
        let (ch, n) = k.split_once(':').map(|(c, n)| (c, n.parse::<u64>().ok())).unwrap_or((k.as_str(), None));
        let base = if ch == "mic" { "我" } else { "对方" };
        let multi = per_channel.get(ch).is_some_and(|s| s.len() > 1);
        let label = match (meeting, n, multi) {
            (true, Some(n), true) => format!("{base} {}", n + 1),
            (true, _, _) => base.to_string(),
            (false, Some(n), _) => format!("说话人 {}", n + 1),
            _ => base.to_string(),
        };
        labels.insert(k.clone(), rec["speakerNames"][k].as_str().map(String::from).unwrap_or(label));
    }
    Ok((lines, labels, rec))
}

pub async fn summarize(file: &Path, out: &Path, o: Opts) -> Result<()> {
    let (lines, labels, rec) = load(file)?;
    let base = config::translate()?.llm;
    let cfg = SummaryConfig {
        llm: tingyi_core::translate::LlmConfig { model: o.model.clone(), ..base.clone() },
        note_llm: tingyi_core::translate::LlmConfig { model: o.note_model.clone(), ..base },
        language: o.language.clone(),
        scene: None,
        extra: String::new(),
        chunk: ChunkRule { target_ms: o.chunk_min * 60_000, ..Default::default() },
        live_outline: false,
    };
    let chars: usize = lines.iter().map(|l| l.text.chars().count()).sum();
    println!(
        "{} 句、{} 字、{:.0} 分钟；报告模型 {}，笔记模型 {}，并发 {}",
        lines.len(),
        chars,
        lines.last().map_or(0, |l| l.end_ms) as f64 / 60_000.0,
        o.model,
        o.note_model,
        o.concurrency
    );
    let info = SessionInfo {
        id: rec["id"].as_str().unwrap_or("test").to_string(),
        started_at: rec["startedAt"].as_u64().unwrap_or(0),
        ended_at: rec["endedAt"].as_u64(),
        source: rec["source"].as_str().unwrap_or("both").to_string(),
    };

    let t0 = Arc::new(Mutex::new(Instant::now()));
    let seen: Arc<Mutex<HashMap<String, String>>> = Default::default();
    let (t, s2) = (t0.clone(), seen.clone());
    let sink = Arc::new(move |ev: SummaryEvent| {
        let el = t.lock().unwrap().elapsed().as_secs_f64();
        let mut seen = s2.lock().unwrap();
        match ev {
            SummaryEvent::MindmapDelta { .. } => {
                if seen.insert("mmd".into(), String::new()).is_none() {
                    println!("  +{el:>6.1}s 思维导图开始输出");
                }
            }
            SummaryEvent::State { state, .. } => {
                let mut mark = |k: String, v: String| {
                    if seen.get(&k) != Some(&v) {
                        if v != "pending" {
                            println!("  +{el:>6.1}s {k}：{v}");
                        }
                        seen.insert(k, v);
                    }
                };
                mark("笔记".into(), format!("{} 段", state.notes.len()));
                if let Some(r) = &state.report {
                    let st = |s: &PartStatus| match s {
                        PartStatus::Pending => "pending".to_string(),
                        PartStatus::Running => "生成中".to_string(),
                        PartStatus::Done => "完成".to_string(),
                        PartStatus::Failed { error } => format!("失败（{error}）"),
                    };
                    mark("思维导图".into(), st(&r.status.mindmap));
                    mark("总览".into(), st(&r.status.overview));
                    mark("待办与决定".into(), st(&r.status.actions));
                    for c in &r.chapters {
                        mark(format!("章节「{}」", c.title), st(&c.status));
                    }
                }
            }
        }
    });
    let sem = Arc::new(Semaphore::new(o.concurrency));
    let s = Summarizer::new(reqwest::Client::new(), cfg, info, sem, Some(out.with_extension("state.json")), None, sink);
    let ended = rec["endedAt"].as_u64().unwrap_or(0);
    let total = Instant::now();
    if o.live {
        println!("模拟边听边整理：先整理进行中能切出的片段……");
        s.feed(&lines, &labels);
        s.wait_notes().await;
        println!("  进行中整理完 {} 段，用时 {:.1}s（这部分发生在会议进行中）", s.state().notes.len(), total.elapsed().as_secs_f64());
        *t0.lock().unwrap() = Instant::now();
        println!("点「停止」之后：");
        s.finish(lines.clone(), labels.clone(), ended).await?;
    } else {
        println!("事后生成（没有片段笔记）：");
        s.generate(lines.clone(), labels.clone(), Regenerate::Full).await?;
    }
    println!("完成，总耗时 {:.1}s（停止后 {:.1}s）", total.elapsed().as_secs_f64(), t0.lock().unwrap().elapsed().as_secs_f64());

    // 输出渲染报告需要的数据：报告 + 原文 + 说话人名字
    let state = s.state();
    let input = json!({ "doc": state.report, "entries": rec["entries"], "speakerNames": rec["speakerNames"] });
    std::fs::write(out, serde_json::to_vec_pretty(&input)?)?;
    println!("已写入 {}（scripts/report-sample.mjs --input {} 可以渲染成 HTML）", out.display(), out.display());
    Ok(())
}
