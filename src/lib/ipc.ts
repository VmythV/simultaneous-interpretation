// 与 Rust 后端通信：类型定义与命令封装（字段与 src-tauri/src 中的结构一一对应）
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { ReportDoc } from "../report/types";

export type Source = "mic" | "system" | "both";
/** 这次做什么：翻译 / 总结 / 翻译+总结 / 只转文字 */
export type Mode = "translate" | "summary" | "both" | "transcribe";
/** 单个音源（权限、通道） */
export type SingleSource = "mic" | "system";
export type Channel = "mic" | "system";
export type SttMode = "aliyun-realtime" | "openai-compatible";

export interface SttSettings {
  preset: string;
  mode: SttMode;
  baseUrl: string;
  model: string;
  apiKey: string;
  language: string;
}

export interface LlmSettings {
  preset: string;
  useSttKey: boolean;
  baseUrl: string;
  model: string;
  apiKey: string;
  temperature: number;
  contextSize: number;
  prompt: string;
}

export type SubtitleShow = "both" | "translation" | "original";

export interface SubtitleSettings {
  fontSize: number;
  opacity: number;
  show: SubtitleShow;
  lines: number;
  alwaysOnTop: boolean;
}

export interface HotkeySettings {
  toggle: string;
  subtitle: string;
  clickThrough: string;
}

export interface SummarySettings {
  /** 选了「总结」时：进行中实时总结（主窗口右侧面板） */
  live: boolean;
  /** 选了「总结」时：结束后自动生成报告 */
  report: boolean;
  /** 和翻译用同一个服务和 Key */
  useTranslateLlm: boolean;
  preset: string;
  baseUrl: string;
  apiKey: string;
  /** 空字符串为按服务商自动选 */
  model: string;
  noteModel: string;
  /** 空字符串为跟随"译成" */
  language: string;
  scene: "auto" | "meeting" | "lecture" | "interview" | "other";
  intervalMin: number;
  concurrency: number;
  extraPrompt: string;
  minMinutes: number;
}

export interface Settings {
  onboarded: boolean;
  /** 这次做什么（开始页选择，记住上次的） */
  mode: Mode;
  source: Source;
  micDevice: string;
  /** 电脑声音只听这个 App（bundle ID），空字符串为全部 */
  systemApp: string;
  systemAppName: string;
  /** 会议模式下用系统回声消除采集麦克风 */
  echoCancel: boolean;
  targetLang: string;
  fallbackLang: string;
  autoStart: boolean;
  silenceMs: number;
  maxSegmentSec: number;
  vadThreshold: number;
  stt: SttSettings;
  translate: LlmSettings;
  subtitle: SubtitleSettings;
  hotkeys: HotkeySettings;
  history: { save: boolean };
  /** 用本机声纹模型区分不同说话人 */
  speakers: { enabled: boolean };
  summary: SummarySettings;
}

export interface UiState {
  subtitleVisible: boolean;
  clickThrough: boolean;
}

export interface SaveResult {
  warnings: string[];
}

export interface HistoryEntry {
  id: number;
  channel: Channel;
  text: string;
  translation: string;
  startMs: number;
  endMs: number;
  /** 说话人编号（这一路里从 0 开始）；不区分说话人时没有 */
  speaker?: number | null;
}

/** 说话人名字：键是 "system:0" 这样的"通道:编号"，会议模式的"我"是 "mic" */
export type SpeakerNames = Record<string, string>;

export interface HistorySummary {
  id: string;
  startedAt: number;
  endedAt: number;
  source: Source;
  count: number;
  preview: string;
  /** 总结报告的标题（生成过报告才有） */
  title?: string;
}

export interface HistoryRecord {
  id: string;
  startedAt: number;
  endedAt: number;
  source: Source;
  targetLang: string;
  entries: HistoryEntry[];
  speakerNames?: SpeakerNames;
  /** 保存了声纹，可以指定人数重新区分 */
  hasVoices?: boolean;
}

export type ExportFormat = "txt" | "md" | "srt";

export interface SttPreset {
  id: string;
  name: string;
  description: string;
  mode: SttMode;
  baseUrl: string;
  model: string;
  models: string[];
  keyUrl: string;
  note: string;
}

export interface LlmPreset {
  id: string;
  name: string;
  description: string;
  baseUrl: string;
  model: string;
  models: string[];
  keyUrl: string;
  note: string;
}

export interface Language {
  code: string;
  name: string;
}

export interface Presets {
  stt: SttPreset[];
  llm: LlmPreset[];
  languages: Language[];
  defaultPrompt: string;
}

export interface AudioApp {
  bundleId: string;
  name: string;
  playing: boolean;
  /** PNG base64 */
  icon: string;
}

export interface InputDevice {
  id: string;
  name: string;
  is_default: boolean;
}

export type SessionState = "idle" | "starting" | "running" | "stopping";

export interface SessionEvent {
  state: SessionState;
  source: Source | null;
  error: string | null;
}

export type PipelineEvent =
  | { type: "info"; channel: Channel | null; message: string }
  | { type: "error"; channel: Channel | null; message: string }
  | { type: "level"; channel: Channel; rms: number; speaking: boolean }
  | { type: "speechStart"; channel: Channel }
  | { type: "speechEnd"; channel: Channel; speechMs: number }
  | { type: "sttPartial"; channel: Channel; uttId: number; text: string }
  | { type: "sttFinal"; channel: Channel; uttId: number; text: string; lang: string | null; latencyMs: number }
  | { type: "sttDiscard"; channel: Channel; uttId: number }
  | { type: "trStart"; uttId: number; targetLang: string }
  | { type: "trDelta"; uttId: number; delta: string }
  | { type: "trDone"; uttId: number; text: string; ttftMs: number; speechToFirstMs: number; speechToDoneMs: number }
  | { type: "trError"; uttId: number; message: string }
  | { type: "speaker"; channel: Channel; uttId: number; speaker: number }
  /** 进行中统一重新归类后，一批句子的说话人改了 */
  | { type: "speakers"; labels: { channel: Channel; uttId: number; speaker: number }[] }
  | { type: "speakersFinal"; labels: { channel: Channel; uttId: number; speaker: number }[] };

export type Permission = "granted" | "denied" | "undetermined" | "unknown";

// ───────────── 总结 ─────────────

export type SummaryPhase = "idle" | "live" | "generating" | "done" | "failed";

/** 片段笔记（进行中的要点时间线） */
export interface ChunkNote {
  index: number;
  startMs: number;
  endMs: number;
  title: string;
  points: { text: string; at?: number; children?: { text: string; at?: number }[] }[];
  decisions: { text: string; at?: number }[];
  todos: { task: string; owner?: string; due?: string; at?: number }[];
  questions: { text: string; at?: number }[];
}

export interface SummaryState {
  phase: SummaryPhase;
  error?: string;
  notes: ChunkNote[];
  /** 实时思维导图 */
  outline?: string;
  report?: ReportDoc;
  speakers: { token: string; key: string; label: string }[];
  /** 进度说明 */
  stage?: string;
  updatedAt: number;
}

export type SummaryEvent = { type: "state"; id: string; state: SummaryState } | { type: "mindmapDelta"; id: string; text: string };

/** 重新生成的范围：只补没完成的 / 复用片段笔记 / 全部重来 */
export type Regenerate = "missing" | "report" | "full";

export interface TestResult {
  text: string;
  ms: number;
}

export type SettingsTab = "general" | "stt" | "translate" | "summary" | "subtitle" | "hotkeys";

export const api = {
  getSettings: () => invoke<Settings>("get_settings"),
  saveSettings: (settings: Settings) => invoke<SaveResult>("save_settings", { settings }),
  getHotkeyErrors: () => invoke<string[]>("get_hotkey_errors"),
  suspendHotkeys: (suspend: boolean) => invoke<string[]>("suspend_hotkeys", { suspend }),
  getPresets: () => invoke<Presets>("get_presets"),
  listInputDevices: () => invoke<InputDevice[]>("list_input_devices"),
  listAudioApps: () => invoke<AudioApp[]>("list_audio_apps"),
  getSessionState: () => invoke<SessionState>("get_session_state"),
  start: () => invoke<void>("start_session"),
  stop: () => invoke<void>("stop_session"),
  checkPermission: (kind: SingleSource) => invoke<Permission>("check_permission", { kind }),
  requestPermission: (kind: SingleSource) => invoke<Permission>("request_permission", { kind }),
  openPrivacySettings: (kind: SingleSource) => invoke<void>("open_privacy_settings", { kind }),
  openUrl: (url: string) => invoke<void>("open_url", { url }),
  testStt: (settings: Settings) => invoke<TestResult>("test_stt", { settings }),
  testTranslate: (settings: Settings) => invoke<TestResult>("test_translate", { settings }),
  testSummary: (settings: Settings) => invoke<TestResult>("test_summary", { settings }),
  retranslate: (uttId: number, text: string) => invoke<void>("retranslate", { uttId, text }),
  openSettings: (tab?: SettingsTab) => invoke<void>("open_settings", { tab: tab ?? null }),
  getUiState: () => invoke<UiState>("get_ui_state"),
  setSubtitleVisible: (visible: boolean) => invoke<void>("set_subtitle_visible", { visible }),
  setClickThrough: (on: boolean) => invoke<void>("set_click_through", { on }),
  showMain: () => invoke<void>("show_main"),
  openHistory: () => invoke<void>("open_history"),
  listHistory: () => invoke<HistorySummary[]>("list_history"),
  getHistory: (id: string) => invoke<HistoryRecord>("get_history", { id }),
  deleteHistory: (id: string) => invoke<void>("delete_history", { id }),
  clearHistory: () => invoke<void>("clear_history"),
  exportHistory: (id: string, format: ExportFormat, title: string) => invoke<string | null>("export_history", { id, format, title }),
  exportEntries: (entries: HistoryEntry[], speakerNames: SpeakerNames, format: ExportFormat, title: string) =>
    invoke<string | null>("export_entries", { entries, speakerNames, format, title }),
  getSpeakerNames: () => invoke<SpeakerNames>("get_speaker_names"),
  setSpeakerName: (key: string, name: string) => invoke<SpeakerNames>("set_speaker_name", { key, name }),
  renameHistorySpeaker: (id: string, key: string, name: string) => invoke<HistoryRecord>("rename_history_speaker", { id, key, name }),
  rediarizeHistory: (id: string, speakers: number | null) => invoke<HistoryRecord>("rediarize_history", { id, speakers }),
  getSummary: (id: string) => invoke<SummaryState | null>("get_summary", { id }),
  generateSummary: (id: string, mode: Regenerate) => invoke<void>("generate_summary", { id, mode }),
  cancelSummary: (id: string) => invoke<void>("cancel_summary", { id }),
  summarizeNow: () => invoke<void>("summarize_now"),
  currentRecordId: () => invoke<string | null>("current_record_id"),
  openReport: (id: string) => invoke<void>("open_report", { id }),
  saveTextFile: (name: string, ext: "html" | "md" | "svg", filter: string, content: string) =>
    invoke<string | null>("save_text_file", { name, ext, filter, content }),
  openInBrowser: (id: string, content: string) => invoke<void>("open_in_browser", { id, content }),
  revealFile: (path: string) => invoke<void>("reveal_file", { path }),
};

export const events = {
  pipeline: (cb: (ev: PipelineEvent) => void): Promise<UnlistenFn> => listen<PipelineEvent>("pipeline", (e) => cb(e.payload)),
  session: (cb: (ev: SessionEvent) => void): Promise<UnlistenFn> => listen<SessionEvent>("session", (e) => cb(e.payload)),
  settingsChanged: (cb: (s: Settings) => void): Promise<UnlistenFn> => listen<Settings>("settings-changed", (e) => cb(e.payload)),
  settingsTab: (cb: (tab: SettingsTab) => void): Promise<UnlistenFn> => listen<SettingsTab>("settings-tab", (e) => cb(e.payload)),
  uiState: (cb: (s: UiState) => void): Promise<UnlistenFn> => listen<UiState>("ui-state", (e) => cb(e.payload)),
  requestToggle: (cb: () => void): Promise<UnlistenFn> => listen("request-toggle", () => cb()),
  requestSource: (cb: (s: Source) => void): Promise<UnlistenFn> => listen<Source>("request-source", (e) => cb(e.payload)),
  historyChanged: (cb: () => void): Promise<UnlistenFn> => listen("history-changed", () => cb()),
  speakerNames: (cb: (names: SpeakerNames) => void): Promise<UnlistenFn> => listen<SpeakerNames>("speaker-names", (e) => cb(e.payload)),
  summary: (cb: (ev: SummaryEvent) => void): Promise<UnlistenFn> => listen<SummaryEvent>("summary", (e) => cb(e.payload)),
  reportOpen: (cb: (id: string) => void): Promise<UnlistenFn> => listen<string>("report-open", (e) => cb(e.payload)),
};

/** 本地时间格式化：2026-11-26 10:30 */
export function formatDateTime(ms: number): string {
  const d = new Date(ms);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())} ${p(d.getHours())}:${p(d.getMinutes())}`;
}

/** 快捷键显示：Ctrl+Alt+S → ⌃⌥S */
export function formatHotkey(accel: string): string {
  if (!accel) return "";
  const sym: Record<string, string> = { CTRL: "⌃", CONTROL: "⌃", ALT: "⌥", OPTION: "⌥", SHIFT: "⇧", CMD: "⌘", COMMAND: "⌘", SUPER: "⌘" };
  return accel
    .split("+")
    .map((t) => sym[t.toUpperCase()] ?? t.replace(/^Key/, "").replace(/^Digit/, ""))
    .join("");
}

/** invoke 失败时 reject 的是字符串 */
export function errorText(e: unknown): string {
  if (typeof e === "string") return e;
  if (e instanceof Error) return e.message;
  return String(e);
}
