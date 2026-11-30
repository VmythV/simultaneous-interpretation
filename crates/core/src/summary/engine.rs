//! 总结引擎：进行中按片整理笔记（可选更新实时思维导图）；结束后并行生成报告。
//!
//! 结束后的编排：补齐片段笔记 → 同时开始「思维导图（流式）」「总览」「待办与决定」→ 思维导图出来后各章节并行。
//! 每完成一部分就落盘并通知界面；中途退出后可以从保存的状态继续（只补没完成的部分）。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow, bail};
use chrono::{Datelike, TimeZone, Timelike};
use futures_util::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Semaphore;
use tokio::task::JoinHandle;

use super::prompts::{self, Context};
use super::transcript::{self, ChunkRule, Line};
use super::types::*;
use crate::llm::{self, Chat};
use crate::translate::LlmConfig;

#[derive(Debug, Clone)]
pub struct SummaryConfig {
    /// 生成报告用的模型
    pub llm: LlmConfig,
    /// 整理片段笔记、实时思维导图用的模型
    pub note_llm: LlmConfig,
    /// 报告语言，如 "zh"
    pub language: String,
    /// 固定场景；None 为让模型判断
    pub scene: Option<Scene>,
    /// 用户的额外要求
    pub extra: String,
    pub chunk: ChunkRule,
    /// 进行中维护实时思维导图
    pub live_outline: bool,
}

#[derive(Debug, Clone)]
pub struct SessionInfo {
    pub id: String,
    /// Unix 毫秒
    pub started_at: u64,
    pub ended_at: Option<u64>,
    /// mic / system / both
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    #[default]
    Idle,
    /// 进行中，按片整理
    Live,
    /// 正在生成报告
    Generating,
    Done,
    Failed,
}

/// 一次记录的全部总结数据（保存为 history/<id>.summary.json）
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SummaryState {
    pub version: u32,
    pub phase: Phase,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub notes: Vec<ChunkNote>,
    /// 实时思维导图
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<ReportDoc>,
    pub speakers: Vec<ReportSpeaker>,
    /// 给界面看的进度说明，如 "整理片段（3/12）"
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum SummaryEvent {
    /// 状态有变化（完整快照）
    State { id: String, state: Box<SummaryState> },
    /// 思维导图生成中（目前为止的全文）
    MindmapDelta { id: String, text: String },
}

/// 重新生成的范围
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Regenerate {
    /// 只补没完成 / 失败的部分
    Missing,
    /// 复用片段笔记，报告全部重新生成
    Report,
    /// 连片段笔记也重新整理
    Full,
}

pub type Sink = Arc<dyn Fn(SummaryEvent) + Send + Sync>;

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// 本地时间："2026年11月27日 周五 14:00"
pub fn local_date(ms: u64) -> String {
    const WEEK: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];
    match chrono::Local.timestamp_millis_opt(ms as i64).single() {
        Some(d) => format!(
            "{}年{}月{}日 周{} {:02}:{:02}",
            d.year(),
            d.month(),
            d.day(),
            WEEK[d.weekday().num_days_from_monday() as usize],
            d.hour(),
            d.minute()
        ),
        None => String::new(),
    }
}

struct Inner {
    http: reqwest::Client,
    cfg: SummaryConfig,
    info: Mutex<SessionInfo>,
    sem: Arc<Semaphore>,
    state: Mutex<SummaryState>,
    /// 已经分进片段的最后一句（含正在整理的）
    chunked_upto: Mutex<Option<u64>>,
    next_index: AtomicU32,
    jobs: Mutex<Vec<JoinHandle<()>>>,
    outline_running: AtomicBool,
    outline_again: AtomicBool,
    store: Option<PathBuf>,
    sink: Sink,
}

#[derive(Clone)]
pub struct Summarizer {
    inner: Arc<Inner>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct OverviewOut {
    title: String,
    scene: String,
    summary: String,
    highlights: Vec<Highlight>,
    numbers: Vec<KeyNumber>,
    keywords: Vec<Keyword>,
    names: Vec<NameHint>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ChapterOut {
    paragraphs: Vec<String>,
    points: Vec<Point>,
    quotes: Vec<Quote>,
    table: Option<Table>,
    callout: Option<Callout>,
}

impl Summarizer {
    /// prev：之前保存的状态（继续生成、重新生成时传入）
    pub fn new(http: reqwest::Client, cfg: SummaryConfig, info: SessionInfo, sem: Arc<Semaphore>, store: Option<PathBuf>, prev: Option<SummaryState>, sink: Sink) -> Self {
        let state = prev.unwrap_or_default();
        let upto = state.notes.iter().map(|n| n.last_id).max();
        let next = state.notes.iter().map(|n| n.index + 1).max().unwrap_or(0);
        Self {
            inner: Arc::new(Inner {
                http,
                cfg,
                info: Mutex::new(info),
                sem,
                state: Mutex::new(state),
                chunked_upto: Mutex::new(upto),
                next_index: AtomicU32::new(next),
                jobs: Mutex::new(Vec::new()),
                outline_running: AtomicBool::new(false),
                outline_again: AtomicBool::new(false),
                store,
                sink,
            }),
        }
    }

    pub fn id(&self) -> String {
        self.inner.info.lock().unwrap().id.clone()
    }

    pub fn state(&self) -> SummaryState {
        self.inner.state.lock().unwrap().clone()
    }

    /// 进行中：送入目前的全部句子（按时间顺序）；切出已经完整的片段，在后台整理
    ///
    /// 内部用 tokio::spawn，必须在 Tokio 运行时里调用（flush 同理），否则会 panic
    pub fn feed(&self, lines: &[Line], labels: &HashMap<String, String>) {
        self.inner.feed(lines, labels, false);
    }

    /// 「立即总结」：把还没整理的内容马上整理。必须在 Tokio 运行时里调用
    pub fn flush(&self, lines: &[Line], labels: &HashMap<String, String>) {
        self.inner.feed(lines, labels, true);
    }

    /// 等进行中切出的片段都整理完
    pub async fn wait_notes(&self) {
        let jobs: Vec<JoinHandle<()>> = self.inner.jobs.lock().unwrap().drain(..).collect();
        join_all(jobs).await;
    }

    /// 标记为失败（取消时）并保存
    pub fn fail(&self, message: &str) {
        {
            let mut st = self.inner.state.lock().unwrap();
            st.phase = Phase::Failed;
            st.error = Some(message.to_string());
            st.stage = None;
        }
        self.inner.save_emit();
    }

    /// 停止所有后台任务（取消生成）
    pub fn abort(&self) {
        for j in self.inner.jobs.lock().unwrap().drain(..) {
            j.abort();
        }
    }

    /// 结束：整理剩下的内容，等所有片段整理完，然后生成报告
    pub async fn finish(&self, lines: Vec<Line>, labels: HashMap<String, String>, ended_at: u64) -> Result<()> {
        self.inner.info.lock().unwrap().ended_at = Some(ended_at);
        self.inner.feed(&lines, &labels, true);
        let jobs: Vec<JoinHandle<()>> = self.inner.jobs.lock().unwrap().drain(..).collect();
        join_all(jobs).await;
        self.generate(lines, labels, Regenerate::Missing).await
    }

    /// 生成（或重新生成）报告
    pub async fn generate(&self, lines: Vec<Line>, labels: HashMap<String, String>, mode: Regenerate) -> Result<()> {
        let res = self.inner.clone().generate(Arc::new(lines), labels, mode).await;
        if let Err(e) = &res {
            let mut st = self.inner.state.lock().unwrap();
            st.phase = Phase::Failed;
            st.error = Some(e.to_string());
            st.stage = None;
            drop(st);
            self.inner.save_emit();
        }
        res
    }
}

impl Inner {
    fn emit(&self, ev: SummaryEvent) {
        (self.sink)(ev);
    }

    fn id(&self) -> String {
        self.info.lock().unwrap().id.clone()
    }

    /// 落盘并通知界面
    fn save_emit(&self) {
        let snapshot = {
            let mut st = self.state.lock().unwrap();
            st.version = 1;
            st.updated_at = now_ms();
            st.clone()
        };
        if let Some(path) = &self.store {
            let tmp = path.with_extension("tmp");
            let ok = serde_json::to_vec(&snapshot).ok().and_then(|b| std::fs::write(&tmp, b).ok()).and_then(|_| std::fs::rename(&tmp, path).ok());
            if ok.is_none() {
                eprintln!("保存总结失败：{}", path.display());
            }
        }
        self.emit(SummaryEvent::State { id: self.id(), state: Box::new(snapshot) });
    }

    fn duration_ms(&self, lines: &[Line]) -> u64 {
        let info = self.info.lock().unwrap();
        let by_time = info.ended_at.unwrap_or_else(now_ms).saturating_sub(info.started_at);
        let by_lines = lines.last().map(|l| l.end_ms).unwrap_or(0);
        by_time.max(by_lines)
    }

    fn context_parts(&self, lines: &[Line]) -> (String, u64, String, bool) {
        let started = self.info.lock().unwrap().started_at;
        let speakers = self.state.lock().unwrap().speakers.clone();
        (local_date(started), self.duration_ms(lines), transcript::speaker_legend(&speakers), !speakers.is_empty())
    }

    fn scene(&self) -> Option<Scene> {
        self.cfg.scene.or_else(|| {
            let st = self.state.lock().unwrap();
            st.report.as_ref().filter(|r| r.status.overview == PartStatus::Done).map(|r| r.meta.scene)
        })
    }

    fn feed(self: &Arc<Self>, lines: &[Line], labels: &HashMap<String, String>, final_: bool) {
        {
            let mut st = self.state.lock().unwrap();
            transcript::assign_tokens(&mut st.speakers, lines, labels);
            if st.phase == Phase::Idle {
                st.phase = Phase::Live;
            }
        }
        let from = match *self.chunked_upto.lock().unwrap() {
            Some(id) => lines.iter().position(|l| l.id > id).unwrap_or(lines.len()),
            None => 0,
        };
        for (a, b) in transcript::plan_chunks(lines, from, self.cfg.chunk, final_) {
            *self.chunked_upto.lock().unwrap() = Some(lines[b].id);
            let index = self.next_index.fetch_add(1, Ordering::SeqCst);
            let chunk: Vec<Line> = lines[a..=b].to_vec();
            let all: Vec<Line> = lines.to_vec();
            let me = self.clone();
            let job = tokio::spawn(async move {
                match me.make_note(index, &chunk, &all).await {
                    Ok(note) => {
                        {
                            let mut st = me.state.lock().unwrap();
                            st.notes.retain(|n| n.index != note.index);
                            st.notes.push(note);
                            st.notes.sort_by_key(|n| n.start_ms);
                        }
                        me.save_emit();
                        if me.cfg.live_outline {
                            me.update_outline(all);
                        }
                    }
                    Err(e) => eprintln!("整理片段 {} 失败：{e}", index + 1),
                }
            });
            let mut jobs = self.jobs.lock().unwrap();
            jobs.retain(|j| !j.is_finished());
            jobs.push(job);
        }
    }

    async fn make_note(&self, index: u32, chunk: &[Line], all: &[Line]) -> Result<ChunkNote> {
        let speakers = self.state.lock().unwrap().speakers.clone();
        let (date, duration, legend, has_speakers) = self.context_parts(all);
        let ctx = Context { scene: self.scene(), date: &date, duration_ms: duration, legend: &legend, has_speakers, language: &self.cfg.language, extra: &self.cfg.extra };
        let range = (chunk[0].start_ms, chunk[chunk.len() - 1].end_ms);
        let prompt = prompts::note_task(&ctx, range, &transcript::format_lines(chunk, &speakers));
        let _permit = self.sem.acquire().await?;
        let v: Value = llm::chat_json(&self.http, &self.cfg.note_llm, &Chat { system: prompts::SYSTEM, user: &prompt, temperature: 0.3, max_tokens: Some(3000), json: true }).await?;
        let mut note: ChunkNote = from_model(v)?;
        note.index = index;
        note.start_ms = range.0;
        note.end_ms = range.1;
        note.first_id = chunk[0].id;
        note.last_id = chunk[chunk.len() - 1].id;
        if note.title.trim().is_empty() {
            note.title = format!("片段 {}", index + 1);
        }
        Ok(note)
    }

    /// 实时思维导图：同一时间只跑一个，期间有新笔记就再跑一次
    fn update_outline(self: &Arc<Self>, lines: Vec<Line>) {
        if self.outline_running.swap(true, Ordering::SeqCst) {
            self.outline_again.store(true, Ordering::SeqCst);
            return;
        }
        let me = self.clone();
        tokio::spawn(async move {
            loop {
                if let Err(e) = me.outline_once(&lines).await {
                    eprintln!("更新实时思维导图失败：{e}");
                }
                if !me.outline_again.swap(false, Ordering::SeqCst) {
                    break;
                }
            }
            me.outline_running.store(false, Ordering::SeqCst);
        });
    }

    async fn outline_once(&self, lines: &[Line]) -> Result<()> {
        let (notes, prev) = {
            let st = self.state.lock().unwrap();
            (st.notes.clone(), st.outline.clone().unwrap_or_default())
        };
        if notes.is_empty() {
            return Ok(());
        }
        let (date, duration, legend, has_speakers) = self.context_parts(lines);
        let ctx = Context { scene: self.scene(), date: &date, duration_ms: duration, legend: &legend, has_speakers, language: &self.cfg.language, extra: &self.cfg.extra };
        let prompt = prompts::live_outline_task(&ctx, &prompts::notes_text(&notes), &prev);
        let _permit = self.sem.acquire().await?;
        let md = llm::chat(&self.http, &self.cfg.note_llm, &Chat { system: prompts::SYSTEM, user: &prompt, temperature: 0.3, max_tokens: Some(1500), json: false }, None).await?;
        self.state.lock().unwrap().outline = Some(strip_fence(&md));
        self.save_emit();
        Ok(())
    }

    fn set_stage(&self) {
        let mut st = self.state.lock().unwrap();
        let Some(r) = &st.report else { return };
        let s = &r.status;
        let mut parts = vec![&s.overview, &s.actions, &s.mindmap];
        parts.extend(r.chapters.iter().map(|c| &c.status));
        let total = parts.len();
        let done = parts.iter().filter(|p| matches!(p, PartStatus::Done | PartStatus::Failed { .. })).count();
        let text = if s.mindmap != PartStatus::Done { "正在生成思维导图".to_string() } else { format!("正在生成报告（{done}/{total}）") };
        st.stage = Some(text);
    }

    fn with_report(&self, f: impl FnOnce(&mut ReportDoc)) {
        {
            let mut st = self.state.lock().unwrap();
            if let Some(r) = st.report.as_mut() {
                f(r);
            }
        }
        self.set_stage();
        self.save_emit();
    }

    /// 补齐没有被笔记覆盖的句子（直播剩下的、整理失败的、历史记录没有笔记的）。完成后重新编号
    async fn ensure_notes(self: &Arc<Self>, lines: &[Line]) -> Result<()> {
        let covered = |id: u64, notes: &[ChunkNote]| notes.iter().any(|n| id >= n.first_id && id <= n.last_id);
        let notes = self.state.lock().unwrap().notes.clone();
        // 连续的未覆盖区间各自分片
        let mut plans: Vec<Vec<Line>> = Vec::new();
        let mut i = 0;
        while i < lines.len() {
            if covered(lines[i].id, &notes) {
                i += 1;
                continue;
            }
            let start = i;
            while i < lines.len() && !covered(lines[i].id, &notes) {
                i += 1;
            }
            let seg = &lines[start..i];
            for (a, b) in transcript::plan_chunks(seg, 0, self.cfg.chunk, true) {
                plans.push(seg[a..=b].to_vec());
            }
        }
        let total = plans.len();
        if total > 0 {
            let done = AtomicU32::new(0);
            self.state.lock().unwrap().stage = Some(format!("正在整理内容（0/{total}）"));
            self.save_emit();
            let base = self.next_index.fetch_add(total as u32, Ordering::SeqCst);
            let results = join_all(plans.iter().enumerate().map(|(k, chunk)| {
                let done = &done;
                async move {
                    let r = self.make_note(base + k as u32, chunk, lines).await;
                    let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                    let mut st = self.state.lock().unwrap();
                    if let Ok(note) = &r {
                        st.notes.push(note.clone());
                    }
                    st.stage = Some(format!("正在整理内容（{n}/{total}）"));
                    drop(st);
                    self.save_emit();
                    r
                }
            }))
            .await;
            if let Some(Err(e)) = results.into_iter().find(|r| r.is_err()) {
                bail!("整理内容失败：{e}");
            }
        }
        let mut st = self.state.lock().unwrap();
        st.notes.sort_by_key(|n| n.start_ms);
        for (k, n) in st.notes.iter_mut().enumerate() {
            n.index = k as u32;
        }
        Ok(())
    }

    fn base_report(&self, lines: &[Line]) -> ReportDoc {
        let info = self.info.lock().unwrap().clone();
        let speakers = self.state.lock().unwrap().speakers.clone();
        let duration = self.duration_ms(lines);
        ReportDoc {
            version: 1,
            id: info.id.clone(),
            meta: ReportMeta {
                title: String::new(),
                scene: self.cfg.scene.unwrap_or_default(),
                started_at: info.started_at,
                duration_ms: duration,
                source: info.source.clone(),
                language: self.cfg.language.clone(),
                model: self.cfg.llm.model.clone(),
                generated_at: now_ms(),
            },
            stats: stats(lines, &speakers, duration),
            speakers,
            ..Default::default()
        }
    }

    async fn generate(self: Arc<Self>, lines: Arc<Vec<Line>>, labels: HashMap<String, String>, mode: Regenerate) -> Result<()> {
        {
            let mut st = self.state.lock().unwrap();
            transcript::assign_tokens(&mut st.speakers, &lines, &labels);
            if mode == Regenerate::Full {
                st.notes.clear();
                st.outline = None;
            }
            st.phase = Phase::Generating;
            st.error = None;
        }
        if mode == Regenerate::Full {
            *self.chunked_upto.lock().unwrap() = None;
            self.next_index.store(0, Ordering::SeqCst);
        }
        if lines.iter().map(|l| l.text.chars().count()).sum::<usize>() < 20 {
            bail!("内容太少，没有可以总结的内容");
        }
        // 报告骨架：重新生成时从头来；只补缺时保留已完成的部分，并刷新统计和说话人
        let mut fresh = self.base_report(&lines);
        {
            let mut st = self.state.lock().unwrap();
            match st.report.take() {
                Some(mut old) if mode == Regenerate::Missing => {
                    old.stats = fresh.stats;
                    old.speakers = fresh.speakers;
                    old.meta.duration_ms = fresh.meta.duration_ms;
                    st.report = Some(old);
                }
                _ => {
                    fresh.status = PartStatuses::default();
                    st.report = Some(fresh);
                }
            }
        }
        self.save_emit();

        self.ensure_notes(&lines).await?;
        let notes = self.state.lock().unwrap().notes.clone();
        if notes.is_empty() {
            bail!("内容太少，没有可以总结的内容");
        }
        let notes_txt = prompts::notes_text(&notes);
        let (date, duration, legend, has_speakers) = self.context_parts(&lines);
        let ctx = Context { scene: self.cfg.scene, date: &date, duration_ms: duration, legend: &legend, has_speakers, language: &self.cfg.language, extra: &self.cfg.extra };

        let status = self.state.lock().unwrap().report.as_ref().map(|r| r.status.clone()).unwrap_or_default();
        let need = |s: &PartStatus| *s != PartStatus::Done;
        self.with_report(|r| {
            for s in [&mut r.status.overview, &mut r.status.actions, &mut r.status.mindmap] {
                if need(s) {
                    *s = PartStatus::Pending;
                }
            }
        });

        let mm = async {
            if need(&status.mindmap) {
                self.with_report(|r| r.status.mindmap = PartStatus::Running);
                match self.mindmap(&ctx, &notes_txt, notes.len()).await {
                    Ok(md) => {
                        let (clean, divs) = prompts::parse_outline_chapters(&md);
                        let chapters = build_chapters(&divs, &notes, duration);
                        let root = clean.lines().find_map(|l| l.strip_prefix("# ")).map(|s| s.trim().to_string());
                        self.with_report(|r| {
                            r.mindmap = Some(clean.clone());
                            r.chapters = chapters;
                            r.status.mindmap = PartStatus::Done;
                            if r.meta.title.is_empty()
                                && let Some(t) = root
                            {
                                r.meta.title = t;
                            }
                        });
                    }
                    Err(e) => {
                        self.with_report(|r| {
                            r.status.mindmap = PartStatus::Failed { error: e.to_string() };
                            r.status.chapters = PartStatus::Failed { error: "思维导图没有生成，无法划分章节".into() };
                        });
                        return;
                    }
                }
            }
            self.chapters(&ctx, &lines, &notes).await;
        };
        let ov = async {
            if need(&status.overview) {
                self.with_report(|r| r.status.overview = PartStatus::Running);
                let res = self.overview(&ctx, &notes_txt).await;
                self.with_report(|r| match res {
                    Ok(o) => {
                        if !o.title.trim().is_empty() {
                            r.meta.title = o.title.trim().to_string();
                        }
                        if self.cfg.scene.is_none()
                            && let Some(s) = Scene::parse(&o.scene)
                        {
                            r.meta.scene = s;
                        }
                        let mut hints = o.names;
                        hints.extend(notes.iter().flat_map(|n| n.names.clone()));
                        hints.retain(|h| !h.name.trim().is_empty() && h.speaker.starts_with('S'));
                        let mut seen = std::collections::HashSet::new();
                        hints.retain(|h| seen.insert(h.speaker.clone()));
                        r.name_hints = hints;
                        r.overview = Some(Overview { summary: o.summary, highlights: o.highlights, numbers: o.numbers, keywords: o.keywords });
                        r.status.overview = PartStatus::Done;
                    }
                    Err(e) => r.status.overview = PartStatus::Failed { error: e.to_string() },
                });
            }
        };
        let ac = async {
            if need(&status.actions) {
                self.with_report(|r| r.status.actions = PartStatus::Running);
                let res = self.actions(&ctx, &notes_txt).await;
                self.with_report(|r| match res {
                    Ok(a) => {
                        r.actions = Some(a);
                        r.status.actions = PartStatus::Done;
                    }
                    Err(e) => r.status.actions = PartStatus::Failed { error: e.to_string() },
                });
            }
        };
        tokio::join!(mm, ov, ac);

        {
            let mut st = self.state.lock().unwrap();
            if let Some(r) = st.report.as_mut() {
                if r.meta.title.is_empty() {
                    r.meta.title = format!("{} 的记录", local_date(r.meta.started_at));
                }
                r.meta.generated_at = now_ms();
            }
            st.phase = Phase::Done;
            st.stage = None;
        }
        self.save_emit();
        Ok(())
    }

    async fn mindmap(&self, ctx: &Context<'_>, notes: &str, count: usize) -> Result<String> {
        let prompt = prompts::mindmap_task(ctx, notes, count);
        let _permit = self.sem.acquire().await?;
        let mut text = String::new();
        let mut last = Instant::now();
        let id = self.id();
        let sink = self.sink.clone();
        let mut on_delta = |d: &str| {
            text.push_str(d);
            if last.elapsed() >= Duration::from_millis(250) {
                last = Instant::now();
                sink(SummaryEvent::MindmapDelta { id: id.clone(), text: strip_ranges(&text) });
            }
        };
        let md = llm::chat(&self.http, &self.cfg.llm, &Chat { system: prompts::SYSTEM, user: &prompt, temperature: 0.3, max_tokens: Some(2000), json: false }, Some(&mut on_delta)).await?;
        let md = strip_fence(&md);
        if !md.lines().any(|l| l.trim_start().starts_with("## ")) {
            bail!("思维导图格式不对");
        }
        Ok(md)
    }

    async fn overview(&self, ctx: &Context<'_>, notes: &str) -> Result<OverviewOut> {
        let prompt = prompts::overview_task(ctx, notes);
        let _permit = self.sem.acquire().await?;
        let v: Value = llm::chat_json(&self.http, &self.cfg.llm, &Chat { system: prompts::SYSTEM, user: &prompt, temperature: 0.3, max_tokens: Some(2500), json: true }).await?;
        from_model(v)
    }

    async fn actions(&self, ctx: &Context<'_>, notes: &str) -> Result<Actions> {
        let prompt = prompts::actions_task(ctx, notes);
        let _permit = self.sem.acquire().await?;
        let v: Value = llm::chat_json(&self.http, &self.cfg.llm, &Chat { system: prompts::SYSTEM, user: &prompt, temperature: 0.2, max_tokens: Some(6000), json: true }).await?;
        let mut a: Actions = from_model(v)?;
        a.todos.retain(|t| !t.task.trim().is_empty());
        Ok(a)
    }

    /// 各章节并行生成（只生成还没完成的章节）
    async fn chapters(&self, ctx: &Context<'_>, lines: &[Line], notes: &[ChunkNote]) {
        let (chapters, outline) = {
            let st = self.state.lock().unwrap();
            let r = st.report.as_ref();
            (r.map(|r| r.chapters.clone()).unwrap_or_default(), r.and_then(|r| r.mindmap.clone()).unwrap_or_default())
        };
        if chapters.is_empty() {
            self.with_report(|r| r.status.chapters = PartStatus::Failed { error: "没有划分出章节".into() });
            return;
        }
        self.with_report(|r| {
            r.status.chapters = PartStatus::Running;
            for c in &mut r.chapters {
                if c.status != PartStatus::Done {
                    c.status = PartStatus::Pending;
                }
            }
        });
        let speakers = self.state.lock().unwrap().speakers.clone();
        join_all(chapters.iter().enumerate().filter(|(_, c)| c.status != PartStatus::Done).map(|(i, c)| {
            let speakers = &speakers;
            let outline = &outline;
            async move {
                let res = self.chapter(ctx, outline, c, lines, notes, speakers).await;
                self.with_report(|r| {
                    let Some(ch) = r.chapters.get_mut(i) else { return };
                    match res {
                        Ok(out) => {
                            ch.paragraphs = out.paragraphs;
                            ch.points = out.points;
                            ch.quotes = out.quotes;
                            ch.table = out.table.filter(|t| !t.columns.is_empty() && !t.rows.is_empty());
                            ch.callout = out.callout.filter(|c| !c.text.trim().is_empty()).map(|mut c| {
                                c.kind = if c.kind.contains("warn") || c.kind.contains("注意") { "warn".into() } else { "note".into() };
                                c
                            });
                            ch.status = PartStatus::Done;
                        }
                        Err(e) => ch.status = PartStatus::Failed { error: e.to_string() },
                    }
                });
            }
        }))
        .await;
        self.with_report(|r| {
            r.status.chapters = if r.chapters.iter().all(|c| c.status == PartStatus::Done) {
                PartStatus::Done
            } else {
                PartStatus::Failed { error: "部分章节生成失败".into() }
            };
        });
    }

    async fn chapter(&self, ctx: &Context<'_>, outline: &str, c: &Chapter, lines: &[Line], notes: &[ChunkNote], speakers: &[ReportSpeaker]) -> Result<ChapterOut> {
        self.with_report(|r| {
            if let Some(ch) = r.chapters.iter_mut().find(|x| x.start_ms == c.start_ms && x.title == c.title) {
                ch.status = PartStatus::Running;
            }
        });
        let sel: Vec<Line> = lines.iter().filter(|l| l.start_ms >= c.start_ms && l.start_ms < c.end_ms.max(c.start_ms + 1)).cloned().collect();
        let raw = transcript::format_lines(&sel, speakers);
        let (material, is_notes) = if raw.chars().count() > 14_000 {
            let ns: Vec<ChunkNote> = notes.iter().filter(|n| n.start_ms < c.end_ms && n.end_ms > c.start_ms).cloned().collect();
            (prompts::notes_text(&ns), true)
        } else {
            (raw, false)
        };
        if material.trim().is_empty() {
            return Err(anyhow!("这一部分没有内容"));
        }
        let prompt = prompts::chapter_task(ctx, outline, &c.title, (c.start_ms, c.end_ms), &material, is_notes);
        let _permit = self.sem.acquire().await?;
        let v: Value = llm::chat_json(&self.http, &self.cfg.llm, &Chat { system: prompts::SYSTEM, user: &prompt, temperature: 0.3, max_tokens: Some(5000), json: true }).await?;
        from_model(v)
    }
}

/// 去掉 ```markdown 包裹
fn strip_fence(s: &str) -> String {
    let t = s.trim();
    let t = t.strip_prefix("```markdown").or_else(|| t.strip_prefix("```md")).or_else(|| t.strip_prefix("```")).unwrap_or(t);
    t.strip_suffix("```").unwrap_or(t).trim().to_string()
}

/// 流式显示时去掉标题后面的片段编号
fn strip_ranges(md: &str) -> String {
    md.lines()
        .map(|l| {
            if l.trim_start().starts_with("## ")
                && let Some(i) = l.rfind(" [")
            {
                return l[..i].to_string();
            }
            l.to_string()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// 按思维导图的划分得到章节和时间范围（相邻章节首尾相接）
fn build_chapters(divs: &[(String, Vec<u32>)], notes: &[ChunkNote], duration: u64) -> Vec<Chapter> {
    let n = notes.len() as u32;
    let mut starts: Vec<(String, u32)> = divs.iter().filter_map(|(t, idx)| idx.iter().copied().filter(|i| *i < n).min().map(|m| (t.clone(), m))).collect();
    if starts.is_empty() && n > 0 {
        // 没有标片段编号：按分支数平均分
        let titles: Vec<String> = if divs.is_empty() { notes.iter().map(|x| x.title.clone()).collect() } else { divs.iter().map(|d| d.0.clone()).collect() };
        let k = (titles.len() as u32).clamp(1, n.min(8));
        starts = (0..k).map(|i| (titles[i as usize].clone(), i * n / k)).collect();
    }
    starts.sort_by_key(|s| s.1);
    starts.dedup_by_key(|s| s.1);
    if let Some(first) = starts.first_mut() {
        first.1 = 0;
    }
    let mut out = Vec::new();
    for (k, (title, first)) in starts.iter().enumerate() {
        let start_ms = if k == 0 { 0 } else { notes[*first as usize].start_ms };
        let end_ms = match starts.get(k + 1) {
            Some((_, next)) => notes[*next as usize].start_ms,
            None => duration.max(notes.last().map(|x| x.end_ms).unwrap_or(0)),
        };
        out.push(Chapter { title: title.clone(), start_ms, end_ms, ..Default::default() });
    }
    out
}

/// 本地统计：字数、句数、每人说话时长、每分钟字数
pub fn stats(lines: &[Line], speakers: &[ReportSpeaker], duration: u64) -> ReportStats {
    let mut speaking: Vec<SpeakingShare> = speakers.iter().map(|s| SpeakingShare { token: s.token.clone(), ms: 0 }).collect();
    let minutes = (duration.div_ceil(60_000)).max(1) as usize;
    let mut per_minute = vec![0u32; minutes];
    let mut chars = 0;
    for l in lines {
        let c = l.text.chars().filter(|c| !c.is_whitespace()).count();
        chars += c;
        let m = ((l.start_ms / 60_000) as usize).min(minutes - 1);
        per_minute[m] += c as u32;
        if let Some(key) = &l.speaker
            && let Some(i) = speakers.iter().position(|s| &s.key == key)
        {
            speaking[i].ms += l.end_ms.saturating_sub(l.start_ms).max(500);
        }
    }
    speaking.retain(|s| s.ms > 0);
    ReportStats { chars, sentences: lines.len(), speaking, per_minute }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(i: u32, start: u64, end: u64) -> ChunkNote {
        ChunkNote { index: i, start_ms: start, end_ms: end, title: format!("t{i}"), ..Default::default() }
    }

    #[test]
    fn chapters_from_divisions() {
        let notes = vec![note(0, 0, 300_000), note(1, 300_000, 600_000), note(2, 600_000, 900_000), note(3, 900_000, 1_200_000)];
        let divs = vec![("A".to_string(), vec![0]), ("B".to_string(), vec![1, 2]), ("C".to_string(), vec![3])];
        let ch = build_chapters(&divs, &notes, 1_250_000);
        assert_eq!(ch.len(), 3);
        assert_eq!((ch[1].start_ms, ch[1].end_ms), (300_000, 900_000));
        assert_eq!(ch[2].end_ms, 1_250_000);
        // 没标编号：平均分
        let ch = build_chapters(&[("X".into(), vec![]), ("Y".into(), vec![])], &notes, 1_200_000);
        assert_eq!(ch.len(), 2);
        assert_eq!(ch[1].start_ms, 600_000);
    }

    #[test]
    fn local_date_format() {
        assert!(local_date(1_795_766_400_000).contains("2026年"));
        assert_eq!(strip_ranges("# a\n## 性能 [2-4]\n- x"), "# a\n## 性能\n- x");
        assert_eq!(strip_fence("```markdown\n# a\n```"), "# a");
    }
}
