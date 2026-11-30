// 设置：加载、修改（自动保存）、跨窗口同步
import { create } from "zustand";
import { api, errorText, events, type Mode, type Presets, type Settings } from "../lib/ipc";

interface SettingsStore {
  settings: Settings | null;
  presets: Presets | null;
  saving: boolean;
  savedAt: number | null;
  saveError: string | null;
  /** 保存时的非致命问题（如快捷键注册失败） */
  warnings: string[];
  load: () => Promise<void>;
  /** 修改设置并在 400ms 后自动保存 */
  update: (fn: (s: Settings) => Settings) => void;
  /** 立即保存（如向导完成时） */
  saveNow: (s: Settings) => Promise<void>;
  /** 有未保存的修改时立即保存（开始识别前调用，保证后端用的是最新设置） */
  flush: () => Promise<void>;
}

let timer: ReturnType<typeof setTimeout> | undefined;
let lastLocalEdit = 0;

export const useSettings = create<SettingsStore>((set, get) => ({
  settings: null,
  presets: null,
  saving: false,
  savedAt: null,
  saveError: null,
  warnings: [],

  load: async () => {
    const [settings, presets] = await Promise.all([api.getSettings(), api.getPresets()]);
    set({ settings, presets });
  },

  update: (fn) => {
    const cur = get().settings;
    if (!cur) return;
    const next = fn(cur);
    lastLocalEdit = Date.now();
    set({ settings: next });
    clearTimeout(timer);
    timer = setTimeout(() => void get().saveNow(get().settings!), 400);
  },

  flush: async () => {
    const s = get().settings;
    if (timer !== undefined && s) await get().saveNow(s);
  },

  saveNow: async (s) => {
    clearTimeout(timer);
    timer = undefined;
    lastLocalEdit = Date.now();
    set({ settings: s, saving: true });
    try {
      const r = await api.saveSettings(s);
      set({ saving: false, savedAt: Date.now(), saveError: null, warnings: r.warnings });
    } catch (e) {
      set({ saving: false, saveError: errorText(e) });
    }
  },
}));

/** 订阅其他窗口保存的设置。本窗口刚编辑过（1.5 秒内）时忽略回声，避免覆盖正在输入的内容。 */
export function syncSettingsAcrossWindows() {
  return events.settingsChanged((s) => {
    if (Date.now() - lastLocalEdit < 1500) return;
    useSettings.setState({ settings: s });
  });
}

/** 修改目标语言；备用语言不能和目标语言相同 */
export function withTarget(s: Settings, targetLang: string): Settings {
  const fallbackLang = s.fallbackLang === targetLang ? (targetLang === "zh" ? "en" : "zh") : s.fallbackLang;
  return { ...s, targetLang, fallbackLang };
}

/** 这个模式要不要翻译 */
export function translates(mode: Mode): boolean {
  return mode === "translate" || mode === "both";
}

/** 这个模式要不要总结 */
export function summarizes(mode: Mode): boolean {
  return mode === "summary" || mode === "both";
}

/** 这次会话有没有实时总结面板 */
export function liveSummary(s: Settings): boolean {
  return summarizes(s.mode) && s.summary.live;
}

/** 开始页 / 顶栏上语言这一行的名字：翻译时是译成什么，只总结时是报告用什么语言写；只转文字时不显示 */
export function langLabel(mode: Mode): string | null {
  if (mode === "transcribe") return null;
  return mode === "summary" ? "总结语言" : "译成";
}

/** 语言这一行显示的语言：只总结且设置里单独指定了报告语言时是报告语言，否则是「译成」 */
export function shownLang(s: Settings): string {
  return s.mode === "summary" && s.summary.language ? s.summary.language : s.targetLang;
}

export function withShownLang(s: Settings, lang: string): Settings {
  return s.mode === "summary" && s.summary.language ? { ...s, summary: { ...s.summary, language: lang } } : withTarget(s, lang);
}
