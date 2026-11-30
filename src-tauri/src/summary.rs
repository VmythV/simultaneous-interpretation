//! 总结：会话进行中把新内容交给总结引擎（每 15 秒）；停止后在后台生成报告；历史记录可以随时生成或重新生成。
//! 进度和结果通过 "summary" 事件推给前端（报告窗口、主窗口、历史记录）。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::async_runtime::JoinHandle;
use tauri::{AppHandle, Emitter, Manager};
use tingyi_core::pipeline::PipelineEvent;
use tingyi_core::summary::engine::Sink;
use tingyi_core::summary::{Phase, Regenerate, SessionInfo, Summarizer, SummaryEvent, SummaryState};
use tokio::sync::Semaphore;

use crate::history::{self, Record};
use crate::settings::Source;
use crate::state::AppState;

struct Live {
    id: String,
    summarizer: Summarizer,
    ticker: JoinHandle<()>,
    /// 开始时选了「结束后生成报告」
    report: bool,
}

struct Job {
    summarizer: Summarizer,
    task: Option<JoinHandle<()>>,
}

#[derive(Default)]
pub struct SummaryHub {
    live: Mutex<Option<Live>>,
    /// 生成中、生成过的（没有保存到本地的记录，总结只在内存里）
    jobs: Mutex<HashMap<String, Job>>,
}

fn source_str(s: Source) -> &'static str {
    match s {
        Source::Mic => "mic",
        Source::System => "system",
        Source::Both => "both",
    }
}

fn sink(app: &AppHandle) -> Sink {
    let app = app.clone();
    Arc::new(move |ev: SummaryEvent| {
        if let SummaryEvent::State { id, state } = &ev
            && state.phase == Phase::Done
            && let Some(r) = &state.report
        {
            app.state::<AppState>().history.set_title(id, &r.meta.title);
            let _ = app.emit("history-changed", ());
        }
        let _ = app.emit("summary", &ev);
    })
}

fn make(app: &AppHandle, record: &Record, ended: bool, prev: Option<SummaryState>) -> Result<Summarizer, String> {
    let state = app.state::<AppState>();
    let settings = state.settings();
    let cfg = settings.summary_config()?;
    let info = SessionInfo {
        id: record.id.clone(),
        started_at: record.started_at,
        ended_at: ended.then_some(record.ended_at),
        source: source_str(record.source).into(),
    };
    let store = state.history.is_saved(&record.id).then(|| state.history.summary_path(&record.id).ok()).flatten();
    let sem = Arc::new(Semaphore::new(settings.summary.concurrency.clamp(1, 12) as usize));
    Ok(Summarizer::new(state.http.clone(), cfg, info, sem, store, prev, sink(app)))
}

impl SummaryHub {
    /// 会话开始：选了「总结」（实时总结或结束后生成报告）时，边听边整理
    pub fn on_start(&self, app: &AppHandle) {
        let state = app.state::<AppState>();
        let settings = state.settings();
        if !settings.mode.summarizes() || !(settings.summary.live || settings.summary.report) {
            return;
        }
        let Some(record) = state.history.current_record() else { return };
        let summarizer = match make(app, &record, false, None) {
            Ok(s) => s,
            Err(e) => {
                let _ = app.emit("pipeline", PipelineEvent::Error { channel: None, message: format!("总结没有启动：{e}") });
                return;
            }
        };
        let (app2, s2) = (app.clone(), summarizer.clone());
        let ticker = tauri::async_runtime::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(15)).await;
                if let Some(r) = app2.state::<AppState>().history.current_record() {
                    let (lines, labels) = history::summary_input(&r);
                    s2.feed(&lines, &labels);
                }
            }
        });
        *self.live.lock().unwrap() = Some(Live { id: record.id, summarizer, ticker, report: settings.summary.report });
    }

    /// 会话结束（历史记录已经写完）：开着「结束后生成报告」且内容够长时，在后台生成报告
    pub fn on_stop(&self, app: &AppHandle) {
        let Some(live) = self.live.lock().unwrap().take() else { return };
        live.ticker.abort();
        let state = app.state::<AppState>();
        let settings = state.settings();
        let Some(record) = state.history.current_record().filter(|r| r.id == live.id) else { return };
        let (lines, labels) = history::summary_input(&record);
        let chars: usize = lines.iter().map(|l| l.text.chars().count()).sum();
        let minutes = record.ended_at.saturating_sub(record.started_at) / 60_000;
        let enough = minutes >= settings.summary.min_minutes as u64 && chars >= 200;
        let s = live.summarizer.clone();
        let task = if live.report && enough {
            let ended = record.ended_at;
            tauri::async_runtime::spawn(async move {
                let _ = s.finish(lines, labels, ended).await;
            })
        } else {
            // 只做实时总结（或内容太短）：把剩下的内容整理完保存，不生成报告
            tauri::async_runtime::spawn(async move {
                if chars >= 50 {
                    s.flush(&lines, &labels);
                }
                s.wait_notes().await;
            })
        };
        self.jobs.lock().unwrap().insert(live.id, Job { summarizer: live.summarizer, task: Some(task) });
    }

    /// 「立即总结」：把还没整理的内容马上整理
    ///
    /// 同步命令在主线程上执行，主线程没有 Tokio 运行时；flush 内部会 tokio::spawn，
    /// 直接调用会 panic 导致闪退，所以放到 Tauri 的异步运行时里执行
    pub fn summarize_now(&self, app: &AppHandle) -> Result<(), String> {
        let summarizer = match self.live.lock().unwrap().as_ref() {
            Some(live) => live.summarizer.clone(),
            None => return Err("现在没有在记录".into()),
        };
        let Some(record) = app.state::<AppState>().history.current_record() else { return Err("现在没有在记录".into()) };
        let (lines, labels) = history::summary_input(&record);
        tauri::async_runtime::spawn(async move {
            summarizer.flush(&lines, &labels);
        });
        Ok(())
    }

    /// 某条记录的总结（进行中、生成中的取内存里的，否则读文件）
    pub fn get(&self, app: &AppHandle, id: &str) -> Option<SummaryState> {
        if let Some(l) = self.live.lock().unwrap().as_ref().filter(|l| l.id == id) {
            return Some(l.summarizer.state());
        }
        if let Some(j) = self.jobs.lock().unwrap().get(id) {
            return Some(j.summarizer.state());
        }
        let path = app.state::<AppState>().history.summary_path(id).ok()?;
        let mut st: SummaryState = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
        // 文件里是"生成中"，但现在没有任务在跑：上次被中断了
        if matches!(st.phase, Phase::Generating | Phase::Live) {
            st.phase = Phase::Failed;
            st.error = Some("上次生成被中断了，可以继续生成".into());
            st.stage = None;
        }
        Some(st)
    }

    /// 生成 / 重新生成历史记录的报告
    pub fn generate(&self, app: &AppHandle, id: &str, mode: Regenerate) -> Result<(), String> {
        if self.live.lock().unwrap().as_ref().is_some_and(|l| l.id == id) {
            return Err("还在记录中，停止后会自动生成".into());
        }
        if self.jobs.lock().unwrap().get(id).is_some_and(|j| j.task.as_ref().is_some_and(|t| !t.inner().is_finished())) {
            return Err("正在生成，请稍候".into());
        }
        let record = app.state::<AppState>().history.get(id).map_err(|e| e.to_string())?;
        let prev = if mode == Regenerate::Full { None } else { self.get(app, id) };
        let summarizer = make(app, &record, true, prev)?;
        let (lines, labels) = history::summary_input(&record);
        let s = summarizer.clone();
        let task = tauri::async_runtime::spawn(async move {
            let _ = s.generate(lines, labels, mode).await;
        });
        self.jobs.lock().unwrap().insert(id.to_string(), Job { summarizer, task: Some(task) });
        Ok(())
    }

    pub fn cancel(&self, id: &str) {
        if let Some(j) = self.jobs.lock().unwrap().get_mut(id) {
            if let Some(t) = j.task.take() {
                t.abort();
            }
            j.summarizer.abort();
            j.summarizer.fail("已取消");
        }
    }

    /// 进行中的记录 id
    pub fn live_id(&self) -> Option<String> {
        self.live.lock().unwrap().as_ref().map(|l| l.id.clone())
    }
}
