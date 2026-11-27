// 报告里的图表（静态 SVG + 少量悬停脚本）：话题时间轴、发言占比、讨论热度。
// 配色用 CSS 变量 --c1…--c8（已通过色盲可辨性校验，见 theme.css），文字一律用正文颜色。
import type { Chapter } from "./types";
import { clock, duration, esc, textWidth } from "./text";

const f = (n: number) => Math.round(n * 10) / 10;

/** 时间刻度间隔（毫秒）：让刻度不超过 8 个 */
function tickStep(totalMs: number): number {
  const min = totalMs / 60_000;
  for (const m of [1, 2, 5, 10, 15, 20, 30, 60, 90, 120, 180, 240]) if (min / m <= 8) return m * 60_000;
  return 360 * 60_000;
}

/** 0:00 / 0:15 / 1:30 形式的刻度文字 */
function tickLabel(ms: number): string {
  const m = Math.round(ms / 60_000);
  return `${Math.floor(m / 60)}:${String(m % 60).padStart(2, "0")}`;
}

function timeAxis(totalMs: number, x0: number, width: number, y: number): string {
  const step = tickStep(totalMs);
  const out: string[] = [];
  for (let t = 0; t <= totalMs + 1; t += step) {
    const x = x0 + (t / totalMs) * width;
    const anchor = t === 0 ? "start" : x > x0 + width - 20 ? "end" : "middle";
    out.push(`<line class="axis" x1="${f(x)}" x2="${f(x)}" y1="${y}" y2="${y + 4}"/>`);
    out.push(`<text class="tick" x="${f(x)}" y="${y + 16}" text-anchor="${anchor}">${tickLabel(t)}</text>`);
  }
  return out.join("");
}

/** 色块里的文字颜色：浅色主题下黄色块用近黑，其余用白色（见 theme.css .seg-label） */
const segLabelClass = (slot: number) => `seg-label${slot === 4 ? " on-light" : ""}`;

export interface Segment {
  label: string;
  startMs: number;
  endMs: number;
  slot: number;
}

/** 分段条：一个整体分成几段（话题时间轴、发言占比都用它）。只在放得下时才在块内写字 */
function segmentedBar(segs: Segment[], totalMs: number, width: number, inner: (s: Segment, i: number) => string[], tip: (s: Segment, i: number) => string): string {
  const h = 28;
  const fs = 12;
  const out: string[] = [];
  out.push(`<rect class="track" x="0" y="0" width="${width}" height="${h}" rx="4"/>`);
  segs.forEach((s, i) => {
    // 相邻块之间留 2px 背景色的缝
    const x0 = (s.startMs / totalMs) * width + (s.startMs > 0 ? 1 : 0);
    const x1 = (s.endMs / totalMs) * width - (s.endMs < totalMs ? 1 : 0);
    const w = x1 - x0;
    if (w <= 0) return;
    out.push(
      `<g class="seg" data-tip="${esc(tip(s, i))}"><rect x="${f(x0)}" y="0" width="${f(w)}" height="${h}" rx="4" style="fill:var(--c${s.slot})"/>`,
    );
    const label = inner(s, i).find((l) => textWidth(l, fs) + 14 <= w);
    if (label) out.push(`<text class="${segLabelClass(s.slot)}" x="${f(x0 + 7)}" y="${h / 2 + fs * 0.36}" font-size="${fs}">${esc(label)}</text>`);
    out.push(`</g>`);
  });
  return out.join("");
}

/** 话题时间轴：一条分段条 + 时间刻度 + 图例（图例同时是文字版明细） */
export function topicTimeline(chapters: Chapter[], totalMs: number): string {
  if (!chapters.length || totalMs <= 0) return "";
  const W = 800;
  const segs: Segment[] = chapters.map((c, i) => ({ label: c.title, startMs: c.startMs, endMs: Math.min(c.endMs, totalMs), slot: (i % 8) + 1 }));
  const bar = segmentedBar(
    segs,
    totalMs,
    W,
    (s, i) => [`${i + 1} · ${duration(s.endMs - s.startMs)}`, `${i + 1}`],
    (s, i) => `${i + 1}. ${s.label}\n${clock(s.startMs)} – ${clock(s.endMs)} · ${duration(s.endMs - s.startMs)}`,
  );
  const svg = `<svg class="chart" viewBox="0 0 ${W} 56" role="img" aria-label="话题时间轴">${bar}${timeAxis(totalMs, 0, W, 32)}</svg>`;
  const legend = chapters
    .map(
      (c, i) =>
        `<li><span class="sw" style="background:var(--c${(i % 8) + 1})"></span><span class="lg-no">${i + 1}</span><a class="lg-name" href="#ch-${i + 1}">${esc(c.title)}</a><span class="lg-meta">${clock(c.startMs)} – ${clock(c.endMs)} · ${duration(c.endMs - c.startMs)}</span></li>`,
    )
    .join("");
  return `${svg}<ol class="legend">${legend}</ol>`;
}

/** 发言占比：每人一段的分段条（按时长从多到少，最多 7 人，其余合并为"其他"），块内写百分比 */
export function speakerShare(shares: { label: string; ms: number }[]): string {
  const list = shares.filter((s) => s.ms > 0).sort((a, b) => b.ms - a.ms);
  if (list.length < 2) return "";
  const parts = list.length > 8 ? [...list.slice(0, 7), { label: "其他", ms: list.slice(7).reduce((s, x) => s + x.ms, 0) }] : list;
  const total = parts.reduce((s, p) => s + p.ms, 0);
  const W = 400;
  let acc = 0;
  const segs: Segment[] = parts.map((p, i) => {
    const s = { label: p.label, startMs: acc, endMs: acc + p.ms, slot: i + 1 };
    acc = s.endMs;
    return s;
  });
  const pct = (s: Segment) => `${Math.round(((s.endMs - s.startMs) / total) * 100)}%`;
  const bar = segmentedBar(
    segs,
    total,
    W,
    (s) => [pct(s)],
    (s) => `${s.label}：${pct(s)} · ${duration(s.endMs - s.startMs)}`,
  );
  const svg = `<svg class="chart" viewBox="0 0 ${W} 28" role="img" aria-label="发言占比">${bar}</svg>`;
  const legend = segs
    .map((s) => `<li><span class="sw" style="background:var(--c${s.slot})"></span><span class="lg-name">${esc(s.label)}</span><span class="lg-meta">${pct(s)} · ${duration(s.endMs - s.startMs)}</span></li>`)
    .join("");
  return `${svg}<ul class="legend legend-inline">${legend}</ul>`;
}

function niceMax(v: number): number {
  if (v <= 0) return 10;
  const p = Math.pow(10, Math.floor(Math.log10(v)));
  for (const m of [1, 1.5, 2, 2.5, 3, 4, 5, 6, 8, 10]) if (m * p >= v) return m * p;
  return 10 * p;
}

/**
 * 讨论热度：每分钟字数的面积图（单一序列，不需要图例），底部一条细分段条标出各话题。
 * 悬停显示十字线和当时的话题（见 script.js 的 data-series 处理）。
 */
export function activityChart(perMinute: number[], chapters: Chapter[], totalMs: number): string {
  const n = perMinute.length;
  if (n < 3 || totalMs <= 0) return "";
  const W = 800;
  const H = 190;
  const L = 34;
  const R = 6;
  const T = 10;
  const plotH = 128;
  const plotW = W - L - R;
  const max = niceMax(Math.max(...perMinute));
  const x = (i: number) => L + ((i + 0.5) / n) * plotW;
  const y = (v: number) => T + plotH - (v / max) * plotH;
  const out: string[] = [];
  for (const v of [0, max / 2, max]) {
    out.push(`<line class="${v === 0 ? "axis" : "grid"}" x1="${L}" x2="${W - R}" y1="${f(y(v))}" y2="${f(y(v))}"/>`);
    out.push(`<text class="tick" x="${L - 6}" y="${f(y(v) + 4)}" text-anchor="end">${Math.round(v)}</text>`);
  }
  const pts = perMinute.map((v, i) => `${f(x(i))},${f(y(v))}`);
  out.push(`<path class="area" d="M${f(x(0))},${f(y(0))} L${pts.join(" L")} L${f(x(n - 1))},${f(y(0))} Z"/>`);
  out.push(`<path class="line" d="M${pts.join(" L")}"/>`);
  // 底部细条：各话题的时间范围（4px，圆头，不写字）
  const bandY = T + plotH + 8;
  chapters.forEach((c, i) => {
    const x0 = L + (c.startMs / totalMs) * plotW + 1;
    const x1 = L + (Math.min(c.endMs, totalMs) / totalMs) * plotW - 1;
    if (x1 > x0) out.push(`<rect x="${f(x0)}" y="${bandY}" width="${f(x1 - x0)}" height="4" rx="2" style="fill:var(--c${(i % 8) + 1})"/>`);
  });
  out.push(timeAxis(totalMs, L, plotW, bandY + 10));
  // 悬停层：十字线、圆点、透明的命中区
  out.push(`<line class="cross" x1="0" x2="0" y1="${T}" y2="${T + plotH}" visibility="hidden"/>`);
  out.push(`<circle class="dot" r="4" cx="0" cy="0" visibility="hidden"/>`);
  out.push(`<rect class="hit" x="${L}" y="${T}" width="${plotW}" height="${plotH}"/>`);
  const tips = perMinute.map((v, i) => {
    const ms = i * 60_000;
    const ch = chapters.findIndex((c) => ms >= c.startMs && ms < c.endMs);
    return `${clock(ms)} · ${v} 字/分钟${ch >= 0 ? `\n${ch + 1}. ${chapters[ch].title}` : ""}`;
  });
  const data = { L, plotW, n, ys: perMinute.map((v) => f(y(v))), tips };
  return `<svg class="chart activity" viewBox="0 0 ${W} ${H}" role="img" aria-label="讨论热度：每分钟字数" data-series="${esc(JSON.stringify(data))}">${out.join("")}</svg>`;
}
