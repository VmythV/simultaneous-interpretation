// ReportDoc → 单文件 HTML。窗口里显示的和导出的是同一份，所见即所得。
// 所有文字都经过转义；样式、脚本、图表、思维导图全部内联，离线可看。
import type { HistoryEntry, SpeakerNames } from "../lib/ipc";
import { speakerLabeler } from "../lib/speakers";
import css from "./theme.css?raw";
import script from "./script.js?raw";
import { activityChart, speakerShare, topicTimeline } from "./charts";
import { parseOutline, renderMindmap } from "./mindmap";
import type { Chapter, PartStatus, Point, Priority, Quote, ReportDoc, ReportInput, Scene, Todo } from "./types";
import { charCount, clock, dateTime, duration, esc, rich } from "./text";

// ───────────── 说话人代号 ─────────────

/** 代号 → 当前名字（按原文记录和改过的名字算，与界面上的标签一致） */
export function speakerNameMap(doc: ReportDoc, entries: HistoryEntry[], names: SpeakerNames = {}): Map<string, string> {
  const label = speakerLabeler(entries, names);
  const map = new Map<string, string>();
  for (const s of doc.speakers ?? []) {
    const [channel, n] = s.key.split(":");
    const t = label({ channel: channel as "mic" | "system", speaker: n === undefined ? null : Number(n) });
    map.set(s.token, names[s.key] || t?.label || s.label || s.token);
  }
  return map;
}

/** 把报告里所有文字中的 {{S2}} 换成名字（深拷贝） */
function resolveTokens<T>(value: T, map: Map<string, string>): T {
  const sub = (s: string) => s.replace(/\{\{\s*(S\d+)\s*\}\}/g, (_, t: string) => map.get(t) ?? t);
  const walk = (v: unknown): unknown => {
    if (typeof v === "string") return sub(v);
    if (Array.isArray(v)) return v.map(walk);
    if (v && typeof v === "object") return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, walk(x)]));
    return v;
  };
  return walk(value) as T;
}

// ───────────── 小部件 ─────────────

const ICONS: Record<string, string> = {
  clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  users: '<circle cx="9" cy="8" r="3.5"/><path d="M2.5 20c.8-3.6 3.4-5.5 6.5-5.5s5.7 1.9 6.5 5.5"/><path d="M16 4.6a3.5 3.5 0 0 1 0 6.8M18 14.8c1.9.7 3.1 2.4 3.5 5.2"/>',
  mic: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21"/>',
  speaker: '<path d="M4 9.5h3.5L12 5.5v13l-4.5-4H4z"/><path d="M15.5 9a4 4 0 0 1 0 6M18 6.5a7.5 7.5 0 0 1 0 11"/>',
  doc: '<path d="M6 3h9l4 4v14H6z"/><path d="M14 3v5h5M9 13h7M9 17h5"/>',
  check: '<circle cx="12" cy="12" r="9"/><path d="M8 12.3l2.7 2.7L16.2 9.5"/>',
  question: '<circle cx="12" cy="12" r="9"/><path d="M9.6 9.6a2.5 2.5 0 0 1 4.9.6c0 1.7-2.5 2.1-2.5 3.8"/><path d="M12 17.2v.01"/>',
  alert: '<path d="M10.3 4.3 2.8 17.5A2 2 0 0 0 4.5 20.5h15a2 2 0 0 0 1.7-3L13.7 4.3a2 2 0 0 0-3.4 0z"/><path d="M12 9.5v4M12 16.8v.01"/>',
  user: '<circle cx="12" cy="8" r="4"/><path d="M4.5 20.5c1-3.8 4-5.8 7.5-5.8s6.5 2 7.5 5.8"/>',
  calendar: '<rect x="3.5" y="5" width="17" height="15.5" rx="2.5"/><path d="M3.5 10h17M8 3v4M16 3v4"/>',
  copy: '<rect x="8.5" y="8.5" width="12" height="12" rx="2.5"/><path d="M15.5 8.5V6a2.5 2.5 0 0 0-2.5-2.5H6A2.5 2.5 0 0 0 3.5 6v7A2.5 2.5 0 0 0 6 15.5h2.5"/>',
  printer: '<path d="M7 9V3.5h10V9"/><rect x="3" y="9" width="18" height="8" rx="2"/><path d="M7 14h10v6.5H7z"/>',
  spark: '<path d="M12 3.5l1.8 5.2 5.2 1.8-5.2 1.8-1.8 5.2-1.8-5.2L5 10.5l5.2-1.8z"/><path d="M18.5 15.5l.7 1.8 1.8.7-1.8.7-.7 1.8-.7-1.8-1.8-.7 1.8-.7z"/>',
  back: '<path d="M15 5l-7 7 7 7"/>',
};

function icon(name: string, size = 16): string {
  return `<svg class="ic" viewBox="0 0 24 24" width="${size}" height="${size}" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name]}</svg>`;
}

const SCENE_LABEL: Record<Scene, string> = { meeting: "会议纪要", lecture: "课程笔记", interview: "访谈纪要", other: "内容总结" };
const SOURCE_LABEL = { mic: "麦克风", system: "电脑声音", both: "会议（我 / 对方）" } as const;
const PRIORITY_LABEL: Record<Priority, string> = { high: "高", medium: "中", low: "低" };
const PRIORITY_ORDER: Record<Priority, number> = { high: 0, medium: 1, low: 2 };
const NUMERALS = ["一", "二", "三", "四", "五", "六", "七", "八", "九", "十"];

/** 出处时间 → 原文里对应的句子（时间点之前最近的一句） */
function makeTimeLink(entries: HistoryEntry[]) {
  const sorted = [...entries].sort((a, b) => a.startMs - b.startMs);
  return (at: number | undefined): string => {
    if (at === undefined || !sorted.length) return "";
    let lo = 0;
    let hi = sorted.length - 1;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (sorted[mid].startMs <= at + 999) lo = mid;
      else hi = mid - 1;
    }
    const e = sorted[lo];
    return `<a class="ts" href="#e-${e.id}" data-jump="${e.id}" title="查看原文">${clock(at)}</a>`;
  };
}
type TimeLink = ReturnType<typeof makeTimeLink>;

/** 某一部分还没生成好或失败时的占位 */
function placeholder(label: string, status: PartStatus | undefined): string | null {
  if (!status || status.state === "done") return null;
  if (status.state === "failed") return `<div class="pending failed">${icon("alert")}${esc(label)}生成失败：${esc(status.error)}</div>`;
  return `<div class="pending"><span class="spinner"></span>正在生成${esc(label)}…</div>`;
}

/** 分类色里的黄色（第 4 个）在浅色主题下要配深色文字 */
const onLight = (slot: number) => (slot === 4 ? " on-light" : "");

// ───────────── 各部分 ─────────────

function cover(doc: ReportDoc): string {
  const m = doc.meta;
  const todos = doc.actions?.todos.length;
  const decisions = doc.actions?.decisions.length;
  const minutes = Math.max(1, Math.round(m.durationMs / 60_000));
  const durationTile = minutes < 120 ? `${minutes}<small>分钟</small>` : `${(minutes / 60).toFixed(1)}<small>小时</small>`;
  const tiles = [
    [durationTile, "时长"],
    [`${doc.chapters.length}<small>个</small>`, "话题"],
    [decisions === undefined ? "—" : `${decisions}<small>项</small>`, "决定"],
    [todos === undefined ? "—" : `${todos}<small>项</small>`, "待办"],
  ];
  return `<header class="cover">
  <div class="eyebrow"><span class="scene">${SCENE_LABEL[m.scene]}</span><span>${esc(dateTime(m.startedAt))}</span></div>
  <h1>${esc(m.title)}</h1>
  <div class="meta">
    <span>${icon("clock", 15)}${esc(duration(m.durationMs))}</span>
    <span>${icon(m.source === "both" ? "users" : m.source === "mic" ? "mic" : "speaker", 15)}${SOURCE_LABEL[m.source]}</span>
    <span>${icon("doc", 15)}原文 ${esc(charCount(doc.stats.chars))} · ${doc.stats.sentences.toLocaleString("en-US")} 句</span>
  </div>
  <div class="stats">${tiles.map(([v, l]) => `<div class="stat"><div class="stat-v">${v}</div><div class="stat-l">${l}</div></div>`).join("")}</div>
</header>`;
}

function overview(doc: ReportDoc, no: string, ts: TimeLink): string {
  const o = doc.overview;
  const head = `<h2><span class="no">${no}、</span>总览</h2>`;
  const ph = placeholder("总览", doc.status?.overview);
  if (ph || !o) return `<section class="sec" id="overview">${head}${ph ?? placeholder("总览", { state: "pending" })}</section>`;
  const highlights = o.highlights.length
    ? `<h3 class="sub">核心结论</h3><ol class="highlights">${o.highlights
        .map((h, i) => `<li><span class="hl-no">${String(i + 1).padStart(2, "0")}</span><div><b>${rich(h.title)}</b><p>${rich(h.detail)}</p></div></li>`)
        .join("")}</ol>`
    : "";
  const numbers = o.numbers.length
    ? `<h3 class="sub">关键数据</h3><div class="numbers">${o.numbers
        .map(
          (n) =>
            `<div class="num"><div class="num-v">${esc(n.value)}</div><div class="num-l">${esc(n.label)}</div>${
              n.note || n.at !== undefined ? `<div class="num-n">${esc(n.note ?? "")} ${ts(n.at)}</div>` : ""
            }</div>`,
        )
        .join("")}</div>`
    : "";
  const keywords = o.keywords.length
    ? `<h3 class="sub">关键词</h3><div class="keywords">${o.keywords
        .map((k) => `<span class="kw w${Math.max(1, Math.min(5, Math.round(k.weight)))}">${esc(k.word)}</span>`)
        .join("")}</div>`
    : "";
  return `<section class="sec" id="overview">${head}
  <div class="callout summary"><div class="callout-label">${icon("spark", 15)}一句话总结</div><p>${rich(o.summary)}</p></div>
  ${highlights}${numbers}${keywords}
</section>`;
}

function mindmapSection(doc: ReportDoc, no: string): string {
  const head = `<h2><span class="no">${no}、</span>思维导图</h2>`;
  const ph = placeholder("思维导图", doc.status?.mindmap);
  if (ph || !doc.mindmap) return `<section class="sec" id="mindmap"><div class="sec-head">${head}</div>${ph ?? placeholder("思维导图", { state: "pending" })}</section>`;
  // 报告里思维导图区域约 790px 宽
  const { svg } = renderMindmap(parseOutline(doc.mindmap, doc.meta.title), { label: `思维导图：${doc.meta.title}`, fitWidth: 790 });
  return `<section class="sec" id="mindmap">
  <div class="sec-head">${head}<div class="seg-ctl no-print no-js-hide" role="group" aria-label="思维导图大小"><button data-mm="fit" aria-pressed="true">适应宽度</button><button data-mm="actual" aria-pressed="false">实际大小</button></div></div>
  <figure class="card mm-wrap wide"><div class="mm-scroll">${svg}</div></figure>
</section>`;
}

function dataSection(doc: ReportDoc, no: string, names: Map<string, string>): string {
  const total = doc.meta.durationMs;
  const timeline = topicTimeline(doc.chapters, total);
  const activity = activityChart(doc.stats.perMinute, doc.chapters, total);
  // 同名的人（改名合并过）合在一起
  const byName = new Map<string, number>();
  for (const s of doc.stats.speaking ?? []) {
    const label = names.get(s.token) ?? s.token;
    byName.set(label, (byName.get(label) ?? 0) + s.ms);
  }
  const share = speakerShare([...byName].map(([label, ms]) => ({ label, ms })));
  const speed = total > 0 ? Math.round(doc.stats.chars / (total / 60_000)) : 0;
  const longest = doc.chapters.reduce<Chapter | null>((a, c) => (!a || c.endMs - c.startMs > a.endMs - a.startMs ? c : a), null);
  const figures: string[] = [];
  if (timeline)
    figures.push(`<figure class="card span-2"><figcaption><b>话题时间轴</b><span>每个话题从什么时候到什么时候、占了多长时间（点话题名跳到详细内容）</span></figcaption>${timeline}</figure>`);
  if (activity)
    figures.push(`<figure class="card span-2"><figcaption><b>讨论热度</b><span>每分钟说了多少字，越高讨论越密集；底部色条对应各个话题</span></figcaption>${activity}</figure>`);
  if (share) figures.push(`<figure class="card"><figcaption><b>发言占比</b><span>按说话时长统计</span></figcaption>${share}</figure>`);
  figures.push(
    `<figure class="card${share ? "" : " span-2"}"><figcaption><b>篇幅与语速</b><span>根据识别出的原文统计</span></figcaption><div class="mini-stats">
      <div><b>${esc(charCount(doc.stats.chars).replace(/ ?字$/, ""))}<small>字</small></b><span>原文字数</span></div>
      <div><b>${speed}<small>字/分</small></b><span>平均语速</span></div>
      <div><b>${longest ? Math.round((longest.endMs - longest.startMs) / 60_000) : 0}<small>分钟</small></b><span>最长话题</span></div>
    </div></figure>`,
  );
  return `<section class="sec" id="data"><h2><span class="no">${no}、</span>数据一览</h2><div class="charts wide">${figures.join("")}</div></section>`;
}

function points(list: Point[], ts: TimeLink): string {
  if (!list.length) return "";
  return `<ul>${list.map((p) => `<li>${rich(p.text)}${ts(p.at)}${p.children?.length ? points(p.children, ts) : ""}</li>`).join("")}</ul>`;
}

function quote(q: Quote, ts: TimeLink, names: Map<string, string>): string {
  const who = q.speaker ? (names.get(q.speaker) ?? q.speaker) : "";
  return `<blockquote class="quote"><p>${esc(q.text)}</p>${q.translation ? `<p class="tr">${esc(q.translation)}</p>` : ""}<footer>${who ? `—— ${esc(who)}` : ""}${ts(q.at)}</footer></blockquote>`;
}

function chapter(c: Chapter, i: number, ts: TimeLink, names: Map<string, string>): string {
  const slot = (i % 8) + 1;
  const table = c.table
    ? `${c.table.caption ? `<div class="tbl-cap">${esc(c.table.caption)}</div>` : ""}<div class="tbl-wrap"><table><thead><tr>${c.table.columns
        .map((h) => `<th>${esc(h)}</th>`)
        .join("")}</tr></thead><tbody>${c.table.rows.map((r) => `<tr>${r.map((d) => `<td>${rich(d)}</td>`).join("")}</tr>`).join("")}</tbody></table></div>`
    : "";
  const callout = c.callout
    ? `<div class="callout ${c.callout.kind}"><div class="callout-label">${icon(c.callout.kind === "warn" ? "alert" : "spark", 15)}${esc(
        c.callout.title ?? (c.callout.kind === "warn" ? "注意" : "小结"),
      )}</div><p>${rich(c.callout.text)}</p></div>`
    : "";
  const pts = points(c.points, ts).replace(/^<ul>/, '<ul class="points">');
  const ph = placeholder("这一部分", c.status);
  return `<article class="chapter" id="ch-${i + 1}" style="--b:var(--c${slot})">
  <header class="ch-head"><span class="ch-no${onLight(slot)}">${String(i + 1).padStart(2, "0")}</span><div><h3>${esc(c.title)}</h3><div class="ch-meta">${icon("clock", 13)}${clock(
    c.startMs,
  )} – ${clock(c.endMs)} · ${duration(c.endMs - c.startMs)}</div></div></header>
  ${ph ?? `${c.paragraphs.map((p) => `<p>${rich(p)}</p>`).join("")}
  ${pts}${table}${c.quotes.map((q) => quote(q, ts, names)).join("")}${callout}`}
</article>`;
}

function chaptersSection(doc: ReportDoc, no: string, ts: TimeLink, names: Map<string, string>): string {
  const head = `<h2><span class="no">${no}、</span>详细内容</h2>`;
  // 章节划分出来之前（思维导图还在生成）显示整体占位；之后每章各自显示状态
  const ph = doc.chapters.length ? null : placeholder("详细内容", doc.status?.chapters ?? { state: "pending" });
  return `<section class="sec" id="chapters">${head}${doc.chapters.map((c, i) => chapter(c, i, ts, names)).join("")}${ph ?? ""}</section>`;
}

function decisionsSection(doc: ReportDoc, no: string, ts: TimeLink): string {
  const a = doc.actions!;
  const decisions = a.decisions.length
    ? `<h3 class="sub">已做出的决定</h3><ul class="items decisions">${a.decisions.map((d) => `<li>${icon("check", 17)}<span>${rich(d.text)}${ts(d.at)}</span></li>`).join("")}</ul>`
    : "";
  const questions = a.questions.length
    ? `<div><h3 class="sub">待解决的问题</h3><ul class="items questions">${a.questions.map((q) => `<li>${icon("question", 17)}<span>${rich(q.text)}${ts(q.at)}</span></li>`).join("")}</ul></div>`
    : "";
  const risks = a.risks.length
    ? `<div><h3 class="sub">风险</h3><ul class="items risks">${[...a.risks]
        .sort((x, y) => PRIORITY_ORDER[x.level] - PRIORITY_ORDER[y.level])
        .map((r) => `<li><span class="lvl ${r.level}">${icon("alert", 12)}${PRIORITY_LABEL[r.level]}</span><span>${rich(r.text)}${ts(r.at)}</span></li>`)
        .join("")}</ul></div>`
    : "";
  if (!decisions && !questions && !risks) return "";
  return `<section class="sec" id="decisions"><h2><span class="no">${no}、</span>决定与待解决问题</h2>${decisions}${questions || risks ? `<div class="two-col">${questions}${risks}</div>` : ""}</section>`;
}

function todoMarkdown(t: Todo): string {
  const meta = [t.owner && `负责人：${t.owner}`, t.due && `截止：${t.due}`, `优先级：${PRIORITY_LABEL[t.priority]}`].filter(Boolean).join("，");
  return `${t.task}（${meta}）`;
}

function todosSection(doc: ReportDoc, no: string, ts: TimeLink): string {
  const head = `<h2><span class="no">${no}、</span>待办清单</h2>`;
  const ph = placeholder("待办清单", doc.status?.actions);
  if (ph || !doc.actions) return `<section class="sec" id="todos">${head}${ph ?? placeholder("待办清单", { state: "pending" })}</section>`;
  const todos = [...doc.actions.todos].sort((a, b) => PRIORITY_ORDER[a.priority] - PRIORITY_ORDER[b.priority]);
  if (!todos.length) return `<section class="sec" id="todos">${head}<p class="sec-desc">这次没有发现需要跟进的事项。</p></section>`;
  const high = todos.filter((t) => t.priority === "high").length;
  const rows = todos
    .map(
      (t, i) => `<li class="todo" data-md="${esc(todoMarkdown(t))}">
    <label class="todo-check"><input type="checkbox" data-todo="${i}" aria-label="完成：${esc(t.task)}"><span class="box"></span></label>
    <div class="todo-main">
      <div class="todo-task">${rich(t.task)}</div>
      ${t.note ? `<div class="todo-note">${rich(t.note)}</div>` : ""}
      <div class="todo-meta"><span class="prio ${t.priority}">${PRIORITY_LABEL[t.priority]}优先级</span>${t.owner ? `<span>${icon("user", 14)}${esc(t.owner)}</span>` : ""}${
        t.due ? `<span>${icon("calendar", 14)}${esc(t.due)}</span>` : ""
      }${ts(t.at)}</div>
    </div>
  </li>`,
    )
    .join("");
  return `<section class="sec" id="todos">
  <div class="sec-head">${head}<button class="btn no-print no-js-hide" data-action="copy-todos">${icon("copy", 14)}<span class="label">复制为 Markdown</span></button></div>
  <p class="sec-desc">共 ${todos.length} 项${high ? `，其中高优先级 ${high} 项` : ""}。勾选状态只保存在这台电脑的浏览器里。</p>
  <ul class="todos">${rows}</ul>
</section>`;
}

function toc(doc: ReportDoc, sections: [string, string][]): string {
  const items = sections
    .map(([id, label]) => {
      const sub =
        id === "chapters" && doc.chapters.length
          ? `<ol>${doc.chapters.map((c, i) => `<li><a href="#ch-${i + 1}">${i + 1}. ${esc(c.title)}</a></li>`).join("")}</ol>`
          : "";
      return `<li><a href="#${id}">${label}</a>${sub}</li>`;
    })
    .join("");
  return `<nav class="toc" aria-label="目录"><div class="toc-title">目录</div><ol>${items}</ol></nav>`;
}

function transcript(doc: ReportDoc, entries: HistoryEntry[], names?: SpeakerNames): string {
  const label = speakerLabeler(entries, names);
  const rows = [...entries]
    .sort((a, b) => a.startMs - b.startMs)
    .map((e) => {
      const t = label(e);
      return `<li class="entry" id="e-${e.id}"><a class="ts" href="#e-${e.id}">${clock(e.startMs)}</a>${
        t ? `<span class="who" style="background:var(--spk${t.tone}-bg);color:var(--spk${t.tone}-fg)">${esc(t.label)}</span>` : ""
      }<div class="et"><p>${esc(e.text)}</p>${e.translation ? `<p class="tr">${esc(e.translation)}</p>` : ""}</div></li>`;
    })
    .join("");
  return `<main class="sheet" id="transcript">
  <div class="tp-head"><div><h2>原文记录</h2><p>${esc(dateTime(doc.meta.startedAt))} · 共 ${entries.length.toLocaleString("en-US")} 句 · 点报告里的时间会跳到对应的句子</p></div>
  <button class="btn no-print" data-action="back" hidden>${icon("back", 14)}回到报告</button></div>
  <ol class="entries">${rows}</ol>
</main>`;
}

// ───────────── 组装 ─────────────

export function renderReportHtml({ doc: raw, entries, speakerNames }: ReportInput): string {
  const names = speakerNameMap(raw, entries, speakerNames);
  const doc = resolveTokens(raw, names);
  const ts = makeTimeLink(entries);
  const sections: [string, string][] = [];
  const parts: string[] = [];
  const add = (id: string, label: string, render: (no: string) => string) => {
    const html = render(NUMERALS[sections.length] ?? String(sections.length + 1));
    if (!html) return;
    sections.push([id, label]);
    parts.push(html);
  };
  add("overview", "总览", (no) => overview(doc, no, ts));
  add("mindmap", "思维导图", (no) => mindmapSection(doc, no));
  if (doc.chapters.length) add("data", "数据一览", (no) => dataSection(doc, no, names));
  add("chapters", "详细内容", (no) => chaptersSection(doc, no, ts, names));
  if (doc.actions) add("decisions", "决定与待解决问题", (no) => decisionsSection(doc, no, ts));
  add("todos", "待办清单", (no) => todosSection(doc, no, ts));

  const m = doc.meta;
  const footer = `<footer class="foot">由「听译」根据语音识别结果自动整理 · 模型 ${esc(m.model)} · 生成于 ${esc(dateTime(m.generatedAt))}<br>识别和归纳都可能有误，重要信息请点击时间核对原文。</footer>`;

  return `<!doctype html>
<html lang="zh-CN" data-report="${esc(doc.id)}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="generator" content="听译 TingYi">
<title>${esc(m.title)}</title>
<style>${css}</style>
</head>
<body>
<header class="topbar">
  <div class="brand"><span class="logo">译</span><span>听译 · 总结报告</span></div>
  <nav class="tabs" role="tablist"><button role="tab" data-tab="report" aria-selected="true">报告</button><button role="tab" data-tab="transcript" aria-selected="false">原文记录</button></nav>
  <div class="spacer"></div>
  <button class="btn no-js-hide" data-action="print">${icon("printer", 14)}打印 / 存为 PDF</button>
</header>
<div class="page">
${toc(doc, sections)}
<main class="sheet" id="report">
${cover(doc)}
${parts.join("\n")}
${footer}
</main>
${transcript(doc, entries, speakerNames)}
</div>
<div class="tip" role="tooltip" hidden></div>
<script>${script}</script>
</body>
</html>`;
}
