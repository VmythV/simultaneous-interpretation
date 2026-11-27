//! 智能总结：进行中按片整理笔记，结束后先出思维导图、再并行生成报告（见 docs/SUMMARY.md）。

pub mod engine;
pub mod prompts;
pub mod transcript;
pub mod types;

pub use engine::{Phase, Regenerate, SessionInfo, Summarizer, SummaryConfig, SummaryEvent, SummaryState};
pub use transcript::{ChunkRule, Line};
