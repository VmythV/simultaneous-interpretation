// 说话人显示名与颜色（规则与 src-tauri/src/history.rs 的 SpeakerNamer 一致）：
// - 会议模式（两路都有）：麦克风是「我」；电脑声音分出多人时是「对方 1 / 2…」，只有一人时是「对方」
// - 单一音源：分出多人时是「说话人 1 / 2…」，只有一人时不显示
// - 起过名字的用名字；几个人起了同一个名字，视为同一个人（同一种颜色）
import type { Channel, SpeakerNames } from "./ipc";

export interface SpeakerLike {
  channel: Channel;
  speaker?: number | null;
}

export interface SpeakerTagInfo {
  /** 改名用的键："mic" / "system" / "system:0" */
  key: string;
  label: string;
  /** 颜色编号：0 是「我」，其余 1–6 循环 */
  tone: number;
  /** 是否用了自定义名字 */
  custom: boolean;
}

export const TONES = 6;

export function speakerKey(channel: Channel, speaker?: number | null): string {
  return speaker == null ? channel : `${channel}:${speaker}`;
}

/** 按一组句子建立"句子 → 标签"的函数 */
export function speakerLabeler(entries: SpeakerLike[], names: SpeakerNames = {}): (e: SpeakerLike) => SpeakerTagInfo | null {
  const meeting = entries.some((e) => e.channel === "mic") && entries.some((e) => e.channel === "system");
  const seen: Record<string, Set<number>> = {};
  for (const e of entries) if (e.speaker != null) (seen[e.channel] ??= new Set()).add(e.speaker);
  const multi = (c: Channel) => (seen[c]?.size ?? 0) > 1;
  const chLabel = (c: Channel) => (c === "mic" ? "我" : "对方");

  const raw = (e: SpeakerLike): { key: string; label: string; custom: boolean } | null => {
    const key = speakerKey(e.channel, e.speaker);
    if (names[key]) return { key, label: names[key], custom: true };
    if (e.speaker == null) return meeting ? { key, label: chLabel(e.channel), custom: false } : null;
    if (meeting) return { key, label: multi(e.channel) ? `${chLabel(e.channel)} ${e.speaker + 1}` : chLabel(e.channel), custom: false };
    return multi(e.channel) ? { key, label: `说话人 ${e.speaker + 1}`, custom: false } : null;
  };

  // 颜色按名字首次出现的顺序分配，「我」固定用 0
  const tones = new Map<string, number>();
  let next = 1;
  for (const e of entries) {
    const r = raw(e);
    if (!r || tones.has(r.label)) continue;
    if (r.key === "mic") tones.set(r.label, 0);
    else tones.set(r.label, ((next++ - 1) % TONES) + 1);
  }
  return (e) => {
    const r = raw(e);
    if (!r) return null;
    return { ...r, tone: tones.get(r.label) ?? 1 };
  };
}

/** 一组句子里出现的所有说话人（去重，按首次出现排序） */
export function listSpeakers(entries: SpeakerLike[], names: SpeakerNames = {}): SpeakerTagInfo[] {
  const label = speakerLabeler(entries, names);
  const out = new Map<string, SpeakerTagInfo>();
  for (const e of entries) {
    const t = label(e);
    if (t && !out.has(t.key)) out.set(t.key, t);
  }
  return [...out.values()];
}
