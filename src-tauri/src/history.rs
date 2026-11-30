//! 历史记录：每次"开始 → 停止"保存为一个 JSON 文件，另有 index.json 存摘要；以及导出 TXT / Markdown / SRT。
//!
//! 目录：~/Library/Application Support/app.tingyi.desktop/history/

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tingyi_core::audio::Channel;
use tingyi_core::pipeline::PipelineEvent;
use tingyi_core::speaker::hub::SpeakerData;

use crate::settings::Source;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: u64,
    pub channel: Channel,
    pub text: String,
    #[serde(default)]
    pub translation: String,
    /// 相对开始时间的毫秒数（SRT 用）
    pub start_ms: u64,
    pub end_ms: u64,
    /// 说话人编号（这一路里从 0 开始）；不区分说话人时为空
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: String,
    /// Unix 毫秒
    pub started_at: u64,
    pub ended_at: u64,
    pub source: Source,
    pub target_lang: String,
    pub entries: Vec<Entry>,
    /// 说话人的名字：键是 "system:0" 这样的"通道:编号"（会议模式的"我"是 "mic"）
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub speaker_names: BTreeMap<String, String>,
    /// 是否保存了声纹（可以指定人数重新区分）。只在读取时填写，不写入文件
    #[serde(default, skip_deserializing)]
    pub has_voices: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    pub id: String,
    pub started_at: u64,
    pub ended_at: u64,
    pub source: Source,
    pub count: usize,
    pub preview: String,
    /// 总结报告的标题（生成过报告才有）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl Record {
    fn summary(&self) -> Summary {
        let first = self.entries.first();
        let preview = first.map(|e| if e.translation.is_empty() { e.text.clone() } else { format!("{} {}", e.text, e.translation) });
        Summary {
            id: self.id.clone(),
            started_at: self.started_at,
            ended_at: self.ended_at,
            source: self.source,
            count: self.entries.len(),
            preview: preview.unwrap_or_default().chars().take(80).collect(),
            title: None,
        }
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

struct Current {
    record: Record,
    started: Instant,
    /// uttId → 第一次出现（临时结果）的时间
    first_seen: HashMap<u64, u64>,
    /// 说话人比句子先到时暂存
    pending_speakers: HashMap<u64, u32>,
    save: bool,
    dirty: bool,
}

pub struct Recorder {
    dir: PathBuf,
    current: Mutex<Option<Current>>,
    index_lock: Mutex<()>,
}

impl Recorder {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, current: Mutex::new(None), index_lock: Mutex::new(()) }
    }

    /// 开始新的一次记录（上一次如有未写入的内容先写盘）
    pub fn begin(&self, source: Source, target_lang: &str, save: bool) {
        self.flush();
        let started_at = now_ms();
        *self.current.lock().unwrap() = Some(Current {
            record: Record {
                id: started_at.to_string(),
                started_at,
                ended_at: started_at,
                source,
                target_lang: target_lang.into(),
                entries: Vec::new(),
                speaker_names: BTreeMap::new(),
                has_voices: false,
            },
            started: Instant::now(),
            first_seen: HashMap::new(),
            pending_speakers: HashMap::new(),
            save,
            dirty: false,
        });
    }

    /// 结束本次记录。voices：区分说话人时的声纹数据，和记录一起保存
    pub fn end(&self, voices: Option<SpeakerData>) {
        let save_voices = {
            let mut guard = self.current.lock().unwrap();
            guard.as_mut().map(|c| {
                c.record.ended_at = now_ms();
                c.dirty = true;
                (c.save && !c.record.entries.is_empty()).then(|| c.record.id.clone())
            })
        };
        self.flush();
        if let (Some(Some(id)), Some(v)) = (save_voices, voices)
            && let Ok(path) = self.voices_path(&id)
            && let Err(e) = v.write(&path)
        {
            eprintln!("保存声纹失败：{e}");
        }
    }

    /// 当前记录的说话人名字
    pub fn speaker_names(&self) -> BTreeMap<String, String> {
        self.current.lock().unwrap().as_ref().map(|c| c.record.speaker_names.clone()).unwrap_or_default()
    }

    /// 给当前记录的说话人改名（name 为空表示恢复默认）
    pub fn set_speaker_name(&self, key: &str, name: &str) -> BTreeMap<String, String> {
        let mut guard = self.current.lock().unwrap();
        let Some(c) = guard.as_mut() else { return BTreeMap::new() };
        set_name(&mut c.record.speaker_names, key, name);
        c.dirty = true;
        c.record.speaker_names.clone()
    }

    pub fn on_event(&self, ev: &PipelineEvent) {
        let mut guard = self.current.lock().unwrap();
        let Some(c) = guard.as_mut() else { return };
        let now = c.started.elapsed().as_millis() as u64;
        match ev {
            PipelineEvent::SttPartial { utt_id, .. } => {
                c.first_seen.entry(*utt_id).or_insert(now);
            }
            PipelineEvent::SttFinal { channel, utt_id, text, latency_ms, .. } => {
                let start = c.first_seen.get(utt_id).copied().unwrap_or(now.saturating_sub(2000));
                let end = now.saturating_sub(*latency_ms).max(start);
                match c.record.entries.iter_mut().find(|e| e.id == *utt_id) {
                    Some(e) => e.text = text.clone(),
                    None => c.record.entries.push(Entry {
                        id: *utt_id,
                        channel: *channel,
                        text: text.clone(),
                        translation: String::new(),
                        start_ms: start,
                        end_ms: end,
                        speaker: c.pending_speakers.remove(utt_id),
                    }),
                }
                c.record.entries.sort_by_key(|e| e.id);
                c.dirty = true;
            }
            PipelineEvent::SttDiscard { utt_id, .. } => {
                c.record.entries.retain(|e| e.id != *utt_id);
                c.dirty = true;
            }
            PipelineEvent::TrDone { utt_id, text, .. } => {
                if let Some(e) = c.record.entries.iter_mut().find(|e| e.id == *utt_id) {
                    e.translation = text.clone();
                    c.dirty = true;
                }
            }
            PipelineEvent::Speaker { utt_id, speaker, .. } => match c.record.entries.iter_mut().find(|e| e.id == *utt_id) {
                Some(e) => {
                    e.speaker = Some(*speaker);
                    c.dirty = true;
                }
                None => {
                    c.pending_speakers.insert(*utt_id, *speaker);
                }
            },
            PipelineEvent::Speakers { labels } | PipelineEvent::SpeakersFinal { labels } => {
                let mut map: HashMap<u64, u32> = labels.iter().map(|l| (l.utt_id, l.speaker)).collect();
                for e in &mut c.record.entries {
                    if let Some(s) = map.remove(&e.id) {
                        e.speaker = Some(s);
                    }
                }
                // 还没有出现在记录里的句子（识别结果稍后才到）
                c.pending_speakers.extend(map);
                c.dirty = true;
            }
            _ => {}
        }
    }

    /// 有改动时写盘（定时调用）
    pub fn flush(&self) {
        let record = {
            let mut guard = self.current.lock().unwrap();
            let Some(c) = guard.as_mut() else { return };
            if !c.dirty || !c.save || c.record.entries.is_empty() {
                return;
            }
            c.dirty = false;
            c.record.clone()
        };
        if let Err(e) = self.write(&record) {
            eprintln!("保存历史记录失败：{e}");
        }
    }

    fn write(&self, record: &Record) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let path = self.dir.join(format!("{}.json", record.id));
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(record)?)?;
        std::fs::rename(&tmp, &path)?;
        let _g = self.index_lock.lock().unwrap();
        let mut index = self.read_index();
        let title = index.iter().find(|s| s.id == record.id).and_then(|s| s.title.clone());
        index.retain(|s| s.id != record.id);
        index.push(Summary { title, ..record.summary() });
        self.write_index(&mut index)
    }

    /// 报告生成后，把标题记进索引（列表里显示）
    pub fn set_title(&self, id: &str, title: &str) {
        let _g = self.index_lock.lock().unwrap();
        let mut index = self.read_index();
        if let Some(s) = index.iter_mut().find(|s| s.id == id) {
            s.title = Some(title.to_string()).filter(|t| !t.trim().is_empty());
            let _ = self.write_index(&mut index);
        }
    }

    /// 这条记录是否保存在本地
    pub fn is_saved(&self, id: &str) -> bool {
        self.safe_path(id).is_ok_and(|p| p.exists()) || self.current.lock().unwrap().as_ref().is_some_and(|c| c.record.id == id && c.save)
    }

    /// 总结数据的保存位置
    pub fn summary_path(&self, id: &str) -> anyhow::Result<PathBuf> {
        Ok(self.safe_path(id)?.with_extension("summary.json"))
    }

    /// 当前（或刚结束的）记录：id、是否保存到本地
    pub fn current_info(&self) -> Option<(String, bool)> {
        self.current.lock().unwrap().as_ref().map(|c| (c.record.id.clone(), c.save))
    }

    /// 当前记录的副本
    pub fn current_record(&self) -> Option<Record> {
        self.current.lock().unwrap().as_ref().map(|c| c.record.clone())
    }

    fn read_index(&self) -> Vec<Summary> {
        std::fs::read(self.dir.join("index.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    fn write_index(&self, index: &mut Vec<Summary>) -> anyhow::Result<()> {
        index.sort_by_key(|s| std::cmp::Reverse(s.started_at));
        std::fs::create_dir_all(&self.dir)?;
        std::fs::write(self.dir.join("index.json"), serde_json::to_vec(index)?)?;
        Ok(())
    }

    pub fn list(&self) -> Vec<Summary> {
        let _g = self.index_lock.lock().unwrap();
        let mut index = self.read_index();
        index.sort_by_key(|s| std::cmp::Reverse(s.started_at));
        index
    }

    fn safe_path(&self, id: &str) -> anyhow::Result<PathBuf> {
        anyhow::ensure!(!id.is_empty() && id.chars().all(|c| c.is_ascii_digit()), "无效的记录编号");
        Ok(self.dir.join(format!("{id}.json")))
    }

    fn voices_path(&self, id: &str) -> anyhow::Result<PathBuf> {
        Ok(self.safe_path(id)?.with_extension("voices"))
    }

    pub fn get(&self, id: &str) -> anyhow::Result<Record> {
        // 没有保存到本地的当前记录：从内存里取
        if let Some(r) = self.current_record().filter(|r| r.id == id)
            && !self.safe_path(id)?.exists()
        {
            return Ok(r);
        }
        let bytes = std::fs::read(self.safe_path(id)?).map_err(|_| anyhow::anyhow!("找不到这条记录"))?;
        let mut r: Record = serde_json::from_slice(&bytes)?;
        r.has_voices = self.voices_path(id)?.exists();
        Ok(r)
    }

    /// 修改已保存记录（改名、重新区分说话人）。正在进行的记录不能改
    fn update(&self, id: &str, f: impl FnOnce(&mut Record) -> anyhow::Result<()>) -> anyhow::Result<Record> {
        // 没有保存到本地的（关闭了"保存历史记录"）：只改内存里的那份
        if !self.safe_path(id)?.exists() {
            let mut guard = self.current.lock().unwrap();
            let c = guard.as_mut().filter(|c| c.record.id == id).ok_or_else(|| anyhow::anyhow!("找不到这条记录"))?;
            f(&mut c.record)?;
            return Ok(c.record.clone());
        }
        if self.current.lock().unwrap().as_ref().is_some_and(|c| c.record.id == id) {
            self.flush();
        }
        let mut r = self.get(id)?;
        f(&mut r)?;
        self.write(&r)?;
        // 正在进行（或刚结束）的就是这条：同步内存里的那份，免得之后写盘时被旧数据覆盖
        if let Some(c) = self.current.lock().unwrap().as_mut().filter(|c| c.record.id == id) {
            c.record.speaker_names = r.speaker_names.clone();
            let speakers: HashMap<u64, Option<u32>> = r.entries.iter().map(|e| (e.id, e.speaker)).collect();
            for e in &mut c.record.entries {
                if let Some(s) = speakers.get(&e.id) {
                    e.speaker = *s;
                }
            }
        }
        Ok(r)
    }

    pub fn rename_speaker(&self, id: &str, key: &str, name: &str) -> anyhow::Result<Record> {
        self.update(id, |r| {
            set_name(&mut r.speaker_names, key, name);
            Ok(())
        })
    }

    /// 用保存的声纹重新区分说话人。speakers：指定每一路的人数，None 为自动
    pub fn rediarize(&self, id: &str, speakers: Option<usize>) -> anyhow::Result<Record> {
        let data = SpeakerData::read(&self.voices_path(id)?)?;
        let labels: HashMap<u64, u32> = data.relabel(speakers).into_iter().map(|(_, utt, s)| (utt, s)).collect();
        self.update(id, |r| {
            for e in &mut r.entries {
                if let Some(s) = labels.get(&e.id) {
                    e.speaker = Some(*s);
                }
            }
            // 编号变了，原来起的名字不再对应
            r.speaker_names.retain(|k, _| !k.contains(':'));
            Ok(())
        })
    }

    pub fn delete(&self, id: &str) -> anyhow::Result<()> {
        let path = self.safe_path(id)?;
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(self.voices_path(id)?);
        let _ = std::fs::remove_file(self.summary_path(id)?);
        let _g = self.index_lock.lock().unwrap();
        let mut index = self.read_index();
        index.retain(|s| s.id != id);
        self.write_index(&mut index)
    }

    pub fn clear(&self) -> anyhow::Result<()> {
        let _g = self.index_lock.lock().unwrap();
        if self.dir.exists() {
            std::fs::remove_dir_all(&self.dir)?;
        }
        Ok(())
    }
}

fn set_name(names: &mut BTreeMap<String, String>, key: &str, name: &str) {
    let name = name.trim();
    if name.is_empty() {
        names.remove(key);
    } else {
        names.insert(key.to_string(), name.chars().take(20).collect());
    }
}

/// 每句话显示的说话人名字（与前端 src/lib/speakers.ts 规则一致）：
/// - 会议模式（两路都有）：麦克风是「我」；电脑声音分出多人时是「对方 1 / 2…」，只有一人时是「对方」
/// - 单一音源：分出多人时是「说话人 1 / 2…」，只有一人时不显示
/// - 起过名字的用名字
pub struct SpeakerNamer<'a> {
    meeting: bool,
    multi: HashMap<Channel, bool>,
    names: &'a BTreeMap<String, String>,
}

impl<'a> SpeakerNamer<'a> {
    pub fn new(entries: &[Entry], names: &'a BTreeMap<String, String>) -> Self {
        let meeting = entries.iter().any(|e| e.channel == Channel::Mic) && entries.iter().any(|e| e.channel == Channel::System);
        let mut seen: HashMap<Channel, std::collections::HashSet<u32>> = HashMap::new();
        for e in entries {
            if let Some(s) = e.speaker {
                seen.entry(e.channel).or_default().insert(s);
            }
        }
        let multi = seen.into_iter().map(|(c, s)| (c, s.len() > 1)).collect();
        Self { meeting, multi, names }
    }

    pub fn name(&self, e: &Entry) -> Option<String> {
        let ch = match e.channel {
            Channel::Mic => "mic",
            Channel::System => "system",
        };
        match e.speaker {
            None => self.meeting.then(|| self.names.get(ch).cloned().unwrap_or_else(|| e.channel.label().to_string())),
            Some(s) => {
                if let Some(n) = self.names.get(&format!("{ch}:{s}")) {
                    return Some(n.clone());
                }
                let multi = self.multi.get(&e.channel).copied().unwrap_or(false);
                match (self.meeting, multi) {
                    (true, true) => Some(format!("{} {}", e.channel.label(), s + 1)),
                    (true, false) => Some(e.channel.label().to_string()),
                    (false, true) => Some(format!("说话人 {}", s + 1)),
                    (false, false) => None,
                }
            }
        }
    }
}

/// 总结用的输入：每句话（带说话人键）和说话人当前的名字
pub fn summary_input(record: &Record) -> (Vec<tingyi_core::summary::Line>, HashMap<String, String>) {
    let namer = SpeakerNamer::new(&record.entries, &record.speaker_names);
    let mut labels = HashMap::new();
    let lines = record
        .entries
        .iter()
        .map(|e| {
            let ch = match e.channel {
                Channel::Mic => "mic",
                Channel::System => "system",
            };
            let key = namer.name(e).map(|name| {
                let key = e.speaker.map(|s| format!("{ch}:{s}")).unwrap_or_else(|| ch.to_string());
                labels.insert(key.clone(), name);
                key
            });
            tingyi_core::summary::Line { id: e.id, start_ms: e.start_ms, end_ms: e.end_ms, speaker: key, text: e.text.clone() }
        })
        .collect();
    (lines, labels)
}

// ───────────── 导出 ─────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Txt,
    Md,
    Srt,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Txt => "txt",
            Format::Md => "md",
            Format::Srt => "srt",
        }
    }
    pub fn filter_name(self) -> &'static str {
        match self {
            Format::Txt => "纯文本",
            Format::Md => "Markdown",
            Format::Srt => "SRT 字幕",
        }
    }
}

fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{:02}:{:02}", s / 60, s % 60) }
}

fn srt_time(ms: u64) -> String {
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

/// 渲染导出内容。title 由前端按本地时间格式化好传进来。
pub fn render(title: &str, entries: &[Entry], names: &BTreeMap<String, String>, format: Format) -> String {
    let namer = SpeakerNamer::new(entries, names);
    let who = |e: &Entry| namer.name(e).map(|n| format!("{n}：")).unwrap_or_default();
    let mut out = String::new();
    match format {
        Format::Txt => {
            out.push_str(&format!("{title}\n\n"));
            for e in entries {
                out.push_str(&format!("[{}] {}{}\n", clock(e.start_ms), who(e), e.text));
                if !e.translation.is_empty() {
                    out.push_str(&format!("{}\n", e.translation));
                }
                out.push('\n');
            }
        }
        Format::Md => {
            out.push_str(&format!("# {title}\n\n"));
            for e in entries {
                let speaker = namer.name(e).map(|n| format!(" · {n}")).unwrap_or_default();
                out.push_str(&format!("**{}{}**　{}\n", clock(e.start_ms), speaker, e.text));
                if !e.translation.is_empty() {
                    out.push_str(&format!("\n> {}\n", e.translation));
                }
                out.push('\n');
            }
        }
        Format::Srt => {
            for (i, e) in entries.iter().enumerate() {
                let end = if e.end_ms > e.start_ms { e.end_ms } else { e.start_ms + 2000 };
                out.push_str(&format!("{}\n{} --> {}\n", i + 1, srt_time(e.start_ms), srt_time(end)));
                if !e.translation.is_empty() {
                    out.push_str(&format!("{}\n", e.translation));
                }
                out.push_str(&format!("{}{}\n\n", who(e), e.text));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries() -> Vec<Entry> {
        vec![
            Entry { id: 1, channel: Channel::System, text: "Hello everyone.".into(), translation: "大家好。".into(), start_ms: 1200, end_ms: 2600, speaker: None },
            Entry { id: 2, channel: Channel::Mic, text: "你好。".into(), translation: "Hi.".into(), start_ms: 65_000, end_ms: 65_000, speaker: None },
        ]
    }

    #[test]
    fn renders_formats() {
        let names = BTreeMap::new();
        let txt = render("听译记录", &entries(), &names, Format::Txt);
        assert!(txt.contains("[00:01] 对方：Hello everyone.\n大家好。"));
        let md = render("听译记录", &entries(), &names, Format::Md);
        assert!(md.starts_with("# 听译记录"));
        assert!(md.contains("**01:05 · 我**　你好。"));
        let srt = render("x", &entries(), &names, Format::Srt);
        assert!(srt.starts_with("1\n00:00:01,200 --> 00:00:02,600\n大家好。\n对方：Hello everyone.\n\n2\n00:01:05,000 --> 00:01:07,000"));
    }

    #[test]
    fn speaker_names() {
        let mk = |id, channel, speaker| Entry { id, channel, text: "x".into(), translation: String::new(), start_ms: 0, end_ms: 0, speaker };
        // 会议：我 + 对方两人
        let es = vec![mk(1, Channel::Mic, None), mk(2, Channel::System, Some(0)), mk(3, Channel::System, Some(1))];
        let mut names = BTreeMap::new();
        let n = SpeakerNamer::new(&es, &names);
        assert_eq!(n.name(&es[0]).as_deref(), Some("我"));
        assert_eq!(n.name(&es[1]).as_deref(), Some("对方 1"));
        assert_eq!(n.name(&es[2]).as_deref(), Some("对方 2"));
        set_name(&mut names, "system:1", " Tom ");
        let n = SpeakerNamer::new(&es, &names);
        assert_eq!(n.name(&es[2]).as_deref(), Some("Tom"));
        // 单一音源只有一个人：不显示
        let one = vec![mk(1, Channel::System, Some(0)), mk(2, Channel::System, Some(0))];
        assert_eq!(SpeakerNamer::new(&one, &BTreeMap::new()).name(&one[0]), None);
        // 单一音源多人
        let two = vec![mk(1, Channel::Mic, Some(0)), mk(2, Channel::Mic, Some(1))];
        assert_eq!(SpeakerNamer::new(&two, &BTreeMap::new()).name(&two[1]).as_deref(), Some("说话人 2"));
        let txt = render("t", &es, &names, Format::Txt);
        assert!(txt.contains("Tom：x"));
    }

    #[test]
    fn recorder_roundtrip() {
        let dir = std::env::temp_dir().join(format!("tingyi-history-test-{}", now_ms()));
        let rec = Recorder::new(dir.clone());
        rec.begin(Source::Mic, "zh", true);
        rec.on_event(&PipelineEvent::SttPartial { channel: Channel::Mic, utt_id: 1, text: "你".into() });
        rec.on_event(&PipelineEvent::SttFinal { channel: Channel::Mic, utt_id: 1, text: "你好".into(), lang: None, latency_ms: 0 });
        rec.on_event(&PipelineEvent::TrDone { utt_id: 1, text: "Hello".into(), ttft_ms: 0, speech_to_first_ms: 0, speech_to_done_ms: 0 });
        rec.end(None);
        let list = rec.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].count, 1);
        let r = rec.get(&list[0].id).unwrap();
        assert_eq!(r.entries[0].translation, "Hello");
        rec.delete(&list[0].id).unwrap();
        assert!(rec.list().is_empty());
        assert!(rec.get("../etc").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
