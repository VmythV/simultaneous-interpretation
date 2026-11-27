// 总结报告的数据结构：大模型只产出内容（JSON），排版由 render.ts 统一完成。
// 以后 Rust 端（crates/core/src/summary/types.rs）会有一份对应的结构。
import type { HistoryEntry, SpeakerNames, Source } from "../lib/ipc";

/** 场景：决定报告侧重点（会议 → 决定和待办；讲座课程 → 知识点；访谈 → 问答） */
export type Scene = "meeting" | "lecture" | "interview" | "other";

export type Priority = "high" | "medium" | "low";

/** 生成状态：每一部分独立生成，没生成好的部分显示占位 */
export type PartStatus = { state: "pending" } | { state: "running" } | { state: "done" } | { state: "failed"; error: string };

/** 报告里的说话人代号：模型输出里写成 {{S2}}，渲染时换成当前名字（改名后不用重新生成） */
export interface ReportSpeaker {
  token: string;
  /** "mic" / "system:0" */
  key: string;
  /** 生成时的名字（兜底） */
  label: string;
}

/** 模型从内容里推测出的说话人名字 */
export interface NameHint {
  speaker: string;
  name: string;
  reason: string;
}

export interface ReportMeta {
  title: string;
  scene: Scene;
  /** Unix 毫秒 */
  startedAt: number;
  durationMs: number;
  source: Source;
  /** 报告语言，如 "zh" */
  language: string;
  model: string;
  generatedAt: number;
}

/** 本地统计，不调用大模型 */
export interface ReportStats {
  /** 原文总字数 */
  chars: number;
  sentences: number;
  /** 每位说话人的说话时长（毫秒） */
  speaking: { token: string; ms: number }[];
  /** 每分钟的字数（语量），第 i 个值是第 i 分钟 */
  perMinute: number[];
}

export interface Highlight {
  title: string;
  detail: string;
}

export interface KeyNumber {
  value: string;
  label: string;
  note?: string;
  /** 出处：相对开始的毫秒数 */
  at?: number;
}

export interface Keyword {
  word: string;
  /** 1–5，越大越重要 */
  weight: number;
}

export interface Overview {
  /** 一句话总结（可以两三句） */
  summary: string;
  highlights: Highlight[];
  numbers: KeyNumber[];
  keywords: Keyword[];
}

export interface Point {
  text: string;
  at?: number;
  children?: Point[];
}

export interface Quote {
  text: string;
  /** 原文不是报告语言时的译文 */
  translation?: string;
  /** 说话人代号（S2） */
  speaker?: string;
  at?: number;
}

export interface Table {
  caption?: string;
  columns: string[];
  rows: string[][];
}

export interface Callout {
  kind: "note" | "warn";
  title?: string;
  text: string;
}

export interface Chapter {
  title: string;
  startMs: number;
  endMs: number;
  /** 段落 */
  paragraphs: string[];
  points: Point[];
  quotes: Quote[];
  table?: Table;
  callout?: Callout;
  /** 这一章的生成状态；缺省视为已完成 */
  status?: PartStatus;
}

export interface Decision {
  text: string;
  at?: number;
}

export interface Risk {
  text: string;
  level: Priority;
  at?: number;
}

export interface Todo {
  task: string;
  note?: string;
  owner?: string;
  /** 截止时间，原文怎么说就怎么写（"12月2日"、"本周内"） */
  due?: string;
  priority: Priority;
  at?: number;
}

export interface Actions {
  decisions: Decision[];
  questions: Decision[];
  risks: Risk[];
  todos: Todo[];
}

export interface ReportDoc {
  version: 1;
  /** 对应的历史记录 id */
  id: string;
  meta: ReportMeta;
  stats: ReportStats;
  overview?: Overview;
  /** 思维导图：Markdown 大纲（# 根、## 一级分支、- 更深层级，用缩进表示层级） */
  mindmap?: string;
  chapters: Chapter[];
  actions?: Actions;
  speakers?: ReportSpeaker[];
  nameHints?: NameHint[];
  /** 各部分的生成状态；缺省视为已完成 */
  status?: Partial<Record<"overview" | "mindmap" | "chapters" | "actions", PartStatus>>;
}

/** 渲染报告需要的全部输入 */
export interface ReportInput {
  doc: ReportDoc;
  /** 原文记录（「原文记录」页 + 出处跳转） */
  entries: HistoryEntry[];
  /** 说话人名字（改过名时） */
  speakerNames?: SpeakerNames;
}
