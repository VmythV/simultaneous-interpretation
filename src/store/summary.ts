// 总结状态：按记录 id 缓存，监听后端的 summary 事件（进度、思维导图流式输出）
import { create } from "zustand";
import { api, events, type SummaryState } from "../lib/ipc";

interface SummaryStore {
  states: Record<string, SummaryState | null>;
  /** 思维导图生成中的草稿 */
  drafts: Record<string, string>;
}

export const useSummary = create<SummaryStore>(() => ({ states: {}, drafts: {} }));

const set = useSummary.setState;
const get = useSummary.getState;

let listening: Promise<() => void> | null = null;

/** 订阅 summary 事件（每个窗口调用一次即可，重复调用返回同一个） */
export function initSummaryListener(): Promise<() => void> {
  listening ??= events.summary((ev) => {
    if (ev.type === "state") {
      const drafts = { ...get().drafts };
      if (ev.state.report?.mindmap) delete drafts[ev.id];
      set({ states: { ...get().states, [ev.id]: ev.state }, drafts });
    } else {
      set({ drafts: { ...get().drafts, [ev.id]: ev.text } });
    }
  });
  return listening;
}

export async function loadSummary(id: string) {
  const st = await api.getSummary(id).catch(() => null);
  set({ states: { ...get().states, [id]: st } });
  return st;
}
