//! 总结用的原文：一句一行，带时间和说话人代号；按时长 / 字数分片（在停顿或换人处切开）。

use std::collections::HashMap;

use super::types::ReportSpeaker;

/// 总结用的一句话
#[derive(Debug, Clone)]
pub struct Line {
    pub id: u64,
    /// 相对开始的毫秒数
    pub start_ms: u64,
    pub end_ms: u64,
    /// 说话人键（"mic"、"system:0"）；不区分说话人时为 None
    pub speaker: Option<String>,
    pub text: String,
}

/// 相对时间："12:03" / "1:02:03"
pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}

/// 说话人键 → 代号（S1、S2…，按首次出现编号，整场固定不变）
pub fn assign_tokens(speakers: &mut Vec<ReportSpeaker>, lines: &[Line], labels: &HashMap<String, String>) {
    for l in lines {
        let Some(key) = &l.speaker else { continue };
        if !speakers.iter().any(|s| &s.key == key) {
            let token = format!("S{}", speakers.len() + 1);
            speakers.push(ReportSpeaker { token, key: key.clone(), label: String::new() });
        }
    }
    for s in speakers.iter_mut() {
        if let Some(l) = labels.get(&s.key) {
            s.label = l.clone();
        }
    }
}

fn token_of<'a>(speakers: &'a [ReportSpeaker], key: &Option<String>) -> Option<&'a str> {
    key.as_ref().and_then(|k| speakers.iter().find(|s| &s.key == k)).map(|s| s.token.as_str())
}

/// 给模型看的说话人说明
pub fn speaker_legend(speakers: &[ReportSpeaker]) -> String {
    if speakers.is_empty() {
        return "录音没有区分说话人".into();
    }
    speakers
        .iter()
        .map(|s| {
            let who = if s.key == "mic" && s.label == "我" { "我（录音的人自己）".to_string() } else { s.label.clone() };
            format!("{} = {}", s.token, if who.is_empty() { "未知".into() } else { who })
        })
        .collect::<Vec<_>>()
        .join("；")
}

/// 原文排版：同一人连续、间隔不到 10 秒的句子合并成一行，行首是时间和说话人代号
pub fn format_lines(lines: &[Line], speakers: &[ReportSpeaker]) -> String {
    let mut out = String::new();
    let mut cur: Option<(u64, Option<&str>, u64)> = None; // (开始, 说话人, 上一句结束)
    for l in lines {
        let tok = token_of(speakers, &l.speaker);
        let text = l.text.trim();
        if text.is_empty() {
            continue;
        }
        match cur {
            Some((_, t, end)) if t == tok && l.start_ms.saturating_sub(end) < 10_000 && !out.ends_with('\n') => {
                out.push_str(text);
            }
            _ => {
                if !out.is_empty() {
                    out.push('\n');
                }
                match tok {
                    Some(t) => out.push_str(&format!("[{} {t}] {text}", clock(l.start_ms))),
                    None => out.push_str(&format!("[{}] {text}", clock(l.start_ms))),
                }
                cur = Some((l.start_ms, tok, l.end_ms));
            }
        }
        if let Some(c) = cur.as_mut() {
            c.2 = l.end_ms;
        }
    }
    out
}

/// 分片参数
#[derive(Debug, Clone, Copy)]
pub struct ChunkRule {
    /// 目标时长
    pub target_ms: u64,
    /// 字数上限（英文语速快、字符多）
    pub max_chars: usize,
}

impl Default for ChunkRule {
    fn default() -> Self {
        Self { target_ms: 5 * 60_000, max_chars: 4000 }
    }
}

/// 从 lines[from..] 切出已经完整的片段，返回每片的 (起, 止) 下标（止为包含）。
/// final_ 为假时只切能确定结束的片（后面还有句子）；为真时把剩下的也作为一片。
pub fn plan_chunks(lines: &[Line], from: usize, rule: ChunkRule, final_: bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = from;
    let mut chars = 0usize;
    let mut i = from;
    while i < lines.len() {
        chars += lines[i].text.chars().count();
        let dur = lines[i].end_ms.saturating_sub(lines[start].start_ms);
        let next = lines.get(i + 1);
        let natural_break = next.is_some_and(|n| n.start_ms.saturating_sub(lines[i].end_ms) >= 1500 || n.speaker != lines[i].speaker);
        let close = match next {
            Some(_) => chars >= rule.max_chars || (dur >= rule.target_ms && natural_break) || dur >= rule.target_ms * 8 / 5,
            None => final_,
        };
        if close {
            out.push((start, i));
            start = i + 1;
            chars = 0;
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: u64, start_s: u64, spk: Option<&str>, text: &str) -> Line {
        Line { id, start_ms: start_s * 1000, end_ms: start_s * 1000 + 3000, speaker: spk.map(String::from), text: text.into() }
    }

    #[test]
    fn tokens_and_format() {
        let lines = vec![line(1, 0, Some("mic"), "大家好。"), line(2, 4, Some("mic"), "开始吧。"), line(3, 9, Some("system:0"), "好的。")];
        let mut spk = Vec::new();
        let labels: HashMap<String, String> = [("mic".to_string(), "我".to_string()), ("system:0".to_string(), "对方".to_string())].into();
        assign_tokens(&mut spk, &lines, &labels);
        assert_eq!(spk.len(), 2);
        assert_eq!(speaker_legend(&spk), "S1 = 我（录音的人自己）；S2 = 对方");
        assert_eq!(format_lines(&lines, &spk), "[00:00 S1] 大家好。开始吧。\n[00:09 S2] 好的。");
    }

    #[test]
    fn chunks_cut_at_pauses() {
        // 每 20 秒一句，共 40 句（约 13 分钟）
        let lines: Vec<Line> = (0..40).map(|i| line(i, i * 20, Some(if i % 7 == 0 { "a" } else { "b" }), "这是一句话")).collect();
        let rule = ChunkRule { target_ms: 5 * 60_000, max_chars: 100_000 };
        let live = plan_chunks(&lines, 0, rule, false);
        assert_eq!(live.len(), 2);
        assert_eq!(live[0].0, 0);
        assert!(lines[live[0].1].end_ms >= 5 * 60_000);
        let all = plan_chunks(&lines, 0, rule, true);
        assert_eq!(all.len(), 3);
        assert_eq!(all.last().unwrap().1, 39);
        // 从中间接着切
        assert_eq!(plan_chunks(&lines, live[1].1 + 1, rule, false), vec![]);
    }
}
