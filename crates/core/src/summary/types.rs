//! 总结报告的数据结构（与前端 src/report/types.ts 一一对应）。
//! 大模型输出的 JSON 先经过 [`sanitize`] 清洗（去掉 null、把 "12:03" 换成毫秒、统一优先级写法），再解析成这些结构。

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scene {
    Meeting,
    Lecture,
    Interview,
    #[default]
    Other,
}

impl Scene {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_lowercase().as_str() {
            "meeting" | "会议" => Scene::Meeting,
            "lecture" | "course" | "讲座" | "课程" | "讲座课程" => Scene::Lecture,
            "interview" | "访谈" => Scene::Interview,
            "other" | "其他" => Scene::Other,
            _ => return None,
        })
    }
    pub fn label(self) -> &'static str {
        match self {
            Scene::Meeting => "会议",
            Scene::Lecture => "讲座或课程",
            Scene::Interview => "访谈",
            Scene::Other => "录音",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    High,
    #[default]
    Medium,
    Low,
}

/// 报告每一部分的生成状态
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum PartStatus {
    #[default]
    Pending,
    Running,
    Done,
    Failed {
        error: String,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PartStatuses {
    pub overview: PartStatus,
    pub mindmap: PartStatus,
    pub chapters: PartStatus,
    pub actions: PartStatus,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReportMeta {
    pub title: String,
    pub scene: Scene,
    pub started_at: u64,
    pub duration_ms: u64,
    /// mic / system / both
    pub source: String,
    pub language: String,
    pub model: String,
    pub generated_at: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpeakingShare {
    pub token: String,
    pub ms: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReportStats {
    pub chars: usize,
    pub sentences: usize,
    /// 每位说话人的说话时长
    pub speaking: Vec<SpeakingShare>,
    /// 每分钟字数
    pub per_minute: Vec<u32>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Highlight {
    pub title: String,
    pub detail: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyNumber {
    pub value: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Keyword {
    pub word: String,
    pub weight: f32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Overview {
    pub summary: String,
    pub highlights: Vec<Highlight>,
    pub numbers: Vec<KeyNumber>,
    pub keywords: Vec<Keyword>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Point {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Point>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Quote {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translation: Option<String>,
    /// 说话人代号（S1、S2…）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Table {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caption: Option<String>,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Callout {
    /// note / warn
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub text: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Chapter {
    pub title: String,
    pub start_ms: u64,
    pub end_ms: u64,
    pub paragraphs: Vec<String>,
    pub points: Vec<Point>,
    pub quotes: Vec<Quote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table: Option<Table>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub callout: Option<Callout>,
    /// 这一章自己的生成状态
    pub status: PartStatus,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Risk {
    pub text: String,
    pub level: Priority,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Todo {
    pub task: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub due: Option<String>,
    pub priority: Priority,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Actions {
    pub decisions: Vec<Item>,
    pub questions: Vec<Item>,
    pub risks: Vec<Risk>,
    pub todos: Vec<Todo>,
}

/// 报告里的说话人代号
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ReportSpeaker {
    /// S1、S2…（模型输出里写成 {{S1}}）
    pub token: String,
    /// 对应的说话人键（"mic"、"system:0"），渲染时据此取当前名字
    pub key: String,
    /// 生成时的名字（兜底）
    pub label: String,
}

/// 模型从内容里推测出的说话人名字
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NameHint {
    /// S2
    pub speaker: String,
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReportDoc {
    pub version: u32,
    pub id: String,
    pub meta: ReportMeta,
    pub stats: ReportStats,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overview: Option<Overview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mindmap: Option<String>,
    pub chapters: Vec<Chapter>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Actions>,
    pub speakers: Vec<ReportSpeaker>,
    pub name_hints: Vec<NameHint>,
    pub status: PartStatuses,
}

/// 片段笔记：每一片（约 5 分钟）一个
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChunkNote {
    pub index: u32,
    pub start_ms: u64,
    pub end_ms: u64,
    pub first_id: u64,
    pub last_id: u64,
    pub title: String,
    pub points: Vec<Point>,
    pub decisions: Vec<Item>,
    pub todos: Vec<Todo>,
    pub numbers: Vec<KeyNumber>,
    pub quotes: Vec<Quote>,
    pub questions: Vec<Item>,
    pub risks: Vec<Risk>,
    pub names: Vec<NameHint>,
}

// ───────────── 清洗模型输出 ─────────────

/// "12:03" / "1:02:03" / "12分03秒" → 毫秒
pub fn parse_clock(s: &str) -> Option<u64> {
    let s = s.trim().trim_start_matches('[').trim_end_matches(']');
    let nums: Vec<u64> = s.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect();
    let secs = match nums.as_slice() {
        [m, s] => m * 60 + s,
        [h, m, s] => h * 3600 + m * 60 + s,
        [s] if s.to_string().len() <= 4 => *s,
        _ => return None,
    };
    Some(secs * 1000)
}

fn priority(s: &str) -> &'static str {
    let s = s.trim().to_lowercase();
    if s.starts_with('h') || s.contains('高') || s.contains("紧急") {
        "high"
    } else if s.starts_with('l') || s.contains('低') {
        "low"
    } else {
        "medium"
    }
}

/// 递归清洗模型输出：去掉 null；`at` 字段的时间文字换成毫秒；priority / level 统一成 high/medium/low；
/// 本该是字符串的数字转成字符串
pub fn sanitize(v: &mut Value) {
    match v {
        Value::Object(map) => {
            map.retain(|_, x| !x.is_null());
            for (k, x) in map.iter_mut() {
                match (k.as_str(), &*x) {
                    ("at", Value::String(s)) => {
                        *x = parse_clock(s).map(Value::from).unwrap_or(Value::Null);
                    }
                    ("priority" | "level", Value::String(s)) => *x = Value::from(priority(s)),
                    ("text" | "title" | "value" | "label" | "note" | "task" | "owner" | "due" | "detail" | "summary" | "word", Value::Number(n)) => {
                        *x = Value::from(n.to_string());
                    }
                    _ => sanitize(x),
                }
            }
            map.retain(|_, x| !x.is_null());
        }
        Value::Array(items) => {
            items.retain(|x| !x.is_null());
            items.iter_mut().for_each(sanitize);
        }
        _ => {}
    }
}

/// 清洗后解析
pub fn from_model<T: serde::de::DeserializeOwned>(mut v: Value) -> anyhow::Result<T> {
    sanitize(&mut v);
    Ok(serde_json::from_value(v)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_and_sanitize() {
        assert_eq!(parse_clock("12:03"), Some(723_000));
        assert_eq!(parse_clock("1:02:03"), Some(3_723_000));
        assert_eq!(parse_clock("[05:00]"), Some(300_000));
        assert_eq!(parse_clock("abc"), None);
        let v = serde_json::json!({
            "title": null,
            "todos": [{"task": "写报告", "priority": "高", "at": "19:22", "owner": null}],
            "risks": [{"text": "人手不够", "level": "HIGH"}],
            "numbers": [{"value": 1.9, "label": "冷启动"}]
        });
        let n: ChunkNote = from_model(v).unwrap();
        assert_eq!(n.todos[0].priority, Priority::High);
        assert_eq!(n.todos[0].at, Some(1_162_000));
        assert_eq!(n.todos[0].owner, None);
        assert_eq!(n.risks[0].level, Priority::High);
        assert_eq!(n.numbers[0].value, "1.9");
    }

    #[test]
    fn status_serializes_like_frontend() {
        assert_eq!(serde_json::to_string(&PartStatus::Running).unwrap(), r#"{"state":"running"}"#);
        assert_eq!(serde_json::to_string(&PartStatus::Failed { error: "x".into() }).unwrap(), r#"{"state":"failed","error":"x"}"#);
    }
}
