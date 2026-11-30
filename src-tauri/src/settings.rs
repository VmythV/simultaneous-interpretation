//! 用户设置：保存在 ~/Library/Application Support/app.tingyi.desktop/settings.json（权限 600，含 API Key）

use std::path::Path;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tingyi_core::audio::Channel;
use tingyi_core::pipeline::PipelineConfig;
use tingyi_core::speaker::hub::SpeakerSettings;
use tingyi_core::summary::types::Scene;
use tingyi_core::summary::{ChunkRule, SummaryConfig};
use tingyi_core::stt::{SttConfig, SttProviderKind};
use tingyi_core::translate::{LlmConfig, TranslateSettings};
use tingyi_core::vad::VadConfig;

use crate::presets;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    #[default]
    Mic,
    System,
    /// 会议：麦克风（我）+ 电脑声音（对方）同时听
    Both,
}

/// 这次做什么：开始前在开始页 / 顶栏选，记住上次的选择
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// 转文字 + 翻译
    Translate,
    /// 转文字 + 实时总结 / 结束后报告（不翻译）
    Summary,
    /// 翻译 + 总结
    #[default]
    Both,
    /// 只转文字
    Transcribe,
}

impl Mode {
    pub fn translates(self) -> bool {
        matches!(self, Mode::Translate | Mode::Both)
    }
    pub fn summarizes(self) -> bool {
        matches!(self, Mode::Summary | Mode::Both)
    }

    /// 旧版本没有 mode：由「翻译」开关和「总结」的两个开关推算
    fn from_legacy(v: &serde_json::Value) -> Self {
        let flag = |p: &str| v.pointer(p).and_then(|x| x.as_bool()).unwrap_or(true);
        match (flag("/translate/enabled"), flag("/summary/live") || flag("/summary/report")) {
            (true, true) => Mode::Both,
            (true, false) => Mode::Translate,
            (false, true) => Mode::Summary,
            (false, false) => Mode::Transcribe,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubtitleShow {
    #[default]
    Both,
    Translation,
    Original,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SubtitleSettings {
    /// 译文字号（原文按比例缩小）
    pub font_size: u32,
    /// 背景不透明度 0~1
    pub opacity: f32,
    pub show: SubtitleShow,
    /// 显示最近几句
    pub lines: u32,
    /// 始终显示在所有窗口上面（包括全屏应用）
    pub always_on_top: bool,
}

impl Default for SubtitleSettings {
    fn default() -> Self {
        Self { font_size: 26, opacity: 0.72, show: SubtitleShow::Both, lines: 2, always_on_top: true }
    }
}

/// 全局快捷键（Tauri 加速键格式，如 "Ctrl+Alt+S"；空字符串表示不设置）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HotkeySettings {
    pub toggle: String,
    pub subtitle: String,
    pub click_through: String,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self { toggle: "Ctrl+Alt+S".into(), subtitle: "Ctrl+Alt+Z".into(), click_through: "Ctrl+Alt+X".into() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistorySettings {
    /// 是否把每次的记录保存到本地
    pub save: bool,
}

impl Default for HistorySettings {
    fn default() -> Self {
        Self { save: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SummarySettings {
    /// 选了「总结」时：进行中实时总结（主窗口右侧面板）
    pub live: bool,
    /// 选了「总结」时：结束后自动生成报告
    pub report: bool,
    /// 和翻译用同一个服务和 Key
    pub use_translate_llm: bool,
    pub preset: String,
    pub base_url: String,
    pub api_key: String,
    /// 报告用的模型；空字符串为按服务商自动选
    pub model: String,
    /// 整理片段笔记、实时总结用的模型；空字符串为按服务商自动选
    pub note_model: String,
    /// 报告语言；空字符串为跟随"译成"
    pub language: String,
    /// auto / meeting / lecture / interview / other
    pub scene: String,
    /// 实时总结间隔（分钟）
    pub interval_min: u32,
    /// 同时请求数
    pub concurrency: u32,
    /// 额外要求
    pub extra_prompt: String,
    /// 内容少于这么多分钟不自动生成报告
    pub min_minutes: u32,
}

impl Default for SummarySettings {
    fn default() -> Self {
        let p = &presets::llm_presets()[0];
        Self {
            live: true,
            report: true,
            use_translate_llm: true,
            preset: p.id.into(),
            base_url: p.base_url.into(),
            api_key: String::new(),
            model: String::new(),
            note_model: String::new(),
            language: String::new(),
            scene: "auto".into(),
            interval_min: 5,
            concurrency: 6,
            extra_prompt: String::new(),
            min_minutes: 2,
        }
    }
}

/// 按服务商自动选的总结模型：(报告, 片段笔记)
pub fn default_summary_models(preset: &str, fallback: &str) -> (String, String) {
    match preset {
        "aliyun" => ("qwen-plus".into(), "qwen-flash".into()),
        "deepseek" => ("deepseek-chat".into(), "deepseek-chat".into()),
        "openai" => ("gpt-4.1-mini".into(), "gpt-4.1-mini".into()),
        _ => (fallback.into(), fallback.into()),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpeakerPrefs {
    /// 用本机声纹模型区分不同说话人
    pub enabled: bool,
}

impl Default for SpeakerPrefs {
    fn default() -> Self {
        Self { enabled: true }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// 是否已完成首次启动向导
    pub onboarded: bool,
    /// 这次做什么（翻译 / 总结 / 翻译+总结 / 只转文字）
    pub mode: Mode,
    pub source: Source,
    /// 麦克风设备 ID，空字符串为系统默认
    pub mic_device: String,
    /// 电脑声音只听这个 App（bundle ID）；空字符串为全部电脑声音
    pub system_app: String,
    /// 上面 App 的显示名称
    pub system_app_name: String,
    /// 会议模式下用系统回声消除采集麦克风（外放时避免把对方的声音录成"我"说的）
    pub echo_cancel: bool,
    pub target_lang: String,
    /// 原文已经是目标语言时，译成这个语言
    pub fallback_lang: String,
    pub auto_start: bool,
    /// 断句停顿时长（毫秒）
    pub silence_ms: u32,
    /// 单句最长时长（秒）
    pub max_segment_sec: u32,
    /// VAD 灵敏度阈值（越低越灵敏）
    pub vad_threshold: f32,
    pub stt: SttSettings,
    pub translate: LlmSettings,
    pub subtitle: SubtitleSettings,
    pub hotkeys: HotkeySettings,
    pub history: HistorySettings,
    pub speakers: SpeakerPrefs,
    pub summary: SummarySettings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SttSettings {
    pub preset: String,
    pub mode: SttProviderKind,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    /// "auto" 或语言代码
    pub language: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LlmSettings {
    pub preset: String,
    /// 与语音识别共用 Key（两边都是阿里云百炼时）
    pub use_stt_key: bool,
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub temperature: f32,
    pub context_size: usize,
    /// 自定义提示词，空字符串用默认
    pub prompt: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            onboarded: false,
            mode: Mode::default(),
            source: Source::Mic,
            mic_device: String::new(),
            system_app: String::new(),
            system_app_name: String::new(),
            echo_cancel: true,
            target_lang: "zh".into(),
            fallback_lang: "en".into(),
            auto_start: false,
            silence_ms: 500,
            max_segment_sec: 15,
            vad_threshold: 0.5,
            stt: SttSettings::default(),
            translate: LlmSettings::default(),
            subtitle: SubtitleSettings::default(),
            hotkeys: HotkeySettings::default(),
            history: HistorySettings::default(),
            speakers: SpeakerPrefs::default(),
            summary: SummarySettings::default(),
        }
    }
}

impl Default for SttSettings {
    fn default() -> Self {
        let p = &presets::stt_presets()[0];
        Self {
            preset: p.id.into(),
            mode: p.mode,
            base_url: p.base_url.into(),
            model: p.model.into(),
            api_key: String::new(),
            language: "auto".into(),
        }
    }
}

impl Default for LlmSettings {
    fn default() -> Self {
        let p = &presets::llm_presets()[0];
        Self {
            preset: p.id.into(),
            use_stt_key: true,
            base_url: p.base_url.into(),
            model: p.model.into(),
            api_key: String::new(),
            temperature: 0.3,
            context_size: 3,
            prompt: String::new(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text).unwrap_or_else(|e| {
                // 文件损坏：备份后用默认值，避免丢失用户的 Key
                let backup = path.with_extension("json.bak");
                let _ = std::fs::copy(path, &backup);
                eprintln!("设置文件解析失败（已备份到 {}）：{e}", backup.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    fn parse(text: &str) -> serde_json::Result<Self> {
        let v: serde_json::Value = serde_json::from_str(text)?;
        let legacy = v.get("mode").is_none().then(|| Mode::from_legacy(&v));
        let mut s: Self = serde_json::from_value(v)?;
        if let Some(mode) = legacy {
            s.mode = mode;
        }
        // 选了总结却把两种总结都关了：等于没选，都打开
        if s.mode.summarizes() && !s.summary.live && !s.summary.report {
            s.summary.live = true;
            s.summary.report = true;
        }
        Ok(s)
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(self)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn stt_config(&self) -> Result<SttConfig, String> {
        let s = &self.stt;
        if s.api_key.trim().is_empty() {
            return Err("还没有填写语音识别的 API Key".into());
        }
        if s.base_url.trim().is_empty() || s.model.trim().is_empty() {
            return Err("语音识别的服务地址或模型为空".into());
        }
        Ok(SttConfig {
            provider: s.mode,
            base_url: s.base_url.trim().into(),
            api_key: s.api_key.trim().into(),
            model: s.model.trim().into(),
            language: Some(s.language.clone()).filter(|l| !l.is_empty() && l != "auto"),
            extra_params: None,
        })
    }

    /// 翻译实际使用的 API Key
    pub fn llm_key(&self) -> String {
        let t = &self.translate;
        if t.use_stt_key && t.preset == self.stt.preset { self.stt.api_key.clone() } else { t.api_key.clone() }
    }

    pub fn llm_config(&self) -> Result<LlmConfig, String> {
        let t = &self.translate;
        let key = self.llm_key();
        if key.trim().is_empty() {
            return Err("还没有填写翻译的 API Key".into());
        }
        if t.base_url.trim().is_empty() || t.model.trim().is_empty() {
            return Err("翻译的服务地址或模型为空".into());
        }
        Ok(LlmConfig {
            base_url: t.base_url.trim().into(),
            api_key: key.trim().into(),
            model: t.model.trim().into(),
            temperature: t.temperature,
            prompt: Some(t.prompt.clone()).filter(|p| !p.trim().is_empty()),
            extra_body: None,
        })
    }

    pub fn translate_settings(&self) -> Result<Option<TranslateSettings>, String> {
        if !self.mode.translates() {
            return Ok(None);
        }
        Ok(Some(TranslateSettings {
            llm: self.llm_config()?,
            target_lang: self.target_lang.clone(),
            fallback_lang: self.fallback_lang.clone(),
            context_size: self.translate.context_size,
        }))
    }

    /// 总结用的大模型配置（不管开关是否打开；手动生成报告也用它）
    pub fn summary_config(&self) -> Result<SummaryConfig, String> {
        let s = &self.summary;
        let (preset, base_url, key, fallback_model) = if s.use_translate_llm {
            let t = &self.translate;
            (t.preset.clone(), t.base_url.clone(), self.llm_key(), t.model.clone())
        } else {
            (s.preset.clone(), s.base_url.clone(), s.api_key.clone(), String::new())
        };
        if key.trim().is_empty() {
            return Err("还没有填写总结用的 API Key（设置 → 总结）".into());
        }
        if base_url.trim().is_empty() {
            return Err("总结用的服务地址为空（设置 → 总结）".into());
        }
        let (auto_report, auto_note) = default_summary_models(&preset, &fallback_model);
        let model = Some(s.model.trim().to_string()).filter(|m| !m.is_empty()).unwrap_or(auto_report);
        let note_model = Some(s.note_model.trim().to_string()).filter(|m| !m.is_empty()).unwrap_or(auto_note);
        if model.is_empty() {
            return Err("还没有选择总结用的模型（设置 → 总结）".into());
        }
        let llm = |model: String| LlmConfig {
            base_url: base_url.trim().into(),
            api_key: key.trim().into(),
            model,
            temperature: 0.3,
            prompt: None,
            extra_body: None,
        };
        Ok(SummaryConfig {
            llm: llm(model),
            note_llm: llm(note_model),
            language: Some(s.language.clone()).filter(|l| !l.is_empty()).unwrap_or_else(|| self.target_lang.clone()),
            scene: Scene::parse(&s.scene),
            extra: s.extra_prompt.clone(),
            chunk: ChunkRule { target_ms: s.interval_min.clamp(2, 20) as u64 * 60_000, ..Default::default() },
            live_outline: s.live,
        })
    }

    /// speaker_model：声纹模型路径（找不到模型时为 None，不区分说话人）
    pub fn pipeline_config(&self, speaker_model: Option<PathBuf>) -> Result<PipelineConfig, String> {
        // 会议模式下麦克风就是「我」，只区分电脑声音那一路
        let speakers = speaker_model.filter(|_| self.speakers.enabled).map(|model| SpeakerSettings {
            model,
            channels: match self.source {
                Source::Mic => vec![Channel::Mic],
                Source::System | Source::Both => vec![Channel::System],
            },
            diarizer: Default::default(),
        });
        Ok(PipelineConfig {
            vad: VadConfig {
                threshold: self.vad_threshold.clamp(0.2, 0.9),
                neg_threshold: (self.vad_threshold - 0.15).clamp(0.05, 0.8),
                min_silence_ms: self.silence_ms.clamp(200, 2000),
                max_segment_ms: self.max_segment_sec.clamp(5, 60) * 1000,
                ..Default::default()
            },
            stt: self.stt_config()?,
            translate: self.translate_settings()?,
            speculative: false,
            speakers,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_roundtrip_and_partial_json() {
        let s: Settings = serde_json::from_str(r#"{"targetLang":"ja","stt":{"apiKey":"k"}}"#).unwrap();
        assert_eq!(s.target_lang, "ja");
        assert_eq!(s.stt.api_key, "k");
        assert_eq!(s.stt.preset, "aliyun");
        assert_eq!(s.silence_ms, 500);
        // 共用 Key
        assert_eq!(s.llm_key(), "k");
        let cfg = s.pipeline_config(None).unwrap();
        assert_eq!(cfg.vad.min_silence_ms, 500);
        assert_eq!(cfg.translate.unwrap().llm.api_key, "k");
    }

    #[test]
    fn mode_from_legacy_switches() {
        let s = Settings::parse(r#"{"translate":{"enabled":false},"summary":{"live":true,"report":false}}"#).unwrap();
        assert_eq!(s.mode, Mode::Summary);
        let s = Settings::parse(r#"{"translate":{"enabled":true},"summary":{"live":false,"report":false}}"#).unwrap();
        assert_eq!(s.mode, Mode::Translate);
        let s = Settings::parse(r#"{"translate":{"enabled":false},"summary":{"live":false,"report":false}}"#).unwrap();
        assert_eq!(s.mode, Mode::Transcribe);
        assert_eq!(Settings::parse("{}").unwrap().mode, Mode::Both);
        // 有 mode 时以它为准
        let s = Settings::parse(r#"{"mode":"translate","translate":{"enabled":false}}"#).unwrap();
        assert_eq!(s.mode, Mode::Translate);
        // 只转文字不需要翻译的 Key
        let s = Settings::parse(r#"{"mode":"transcribe","stt":{"apiKey":"k"},"translate":{"useSttKey":false}}"#).unwrap();
        assert!(s.pipeline_config(None).unwrap().translate.is_none());
    }

    #[test]
    fn missing_key_is_reported() {
        let s = Settings::default();
        assert!(s.pipeline_config(None).unwrap_err().contains("API Key"));
    }
}
