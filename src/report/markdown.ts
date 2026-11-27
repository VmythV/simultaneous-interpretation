// 报告导出为 Markdown（标题、总结、思维导图大纲、章节、决定、问题、风险、待办）
import { speakerNameMap } from "./render";
import type { Point, Priority, ReportInput } from "./types";
import { clock, dateTime, duration } from "./text";

const PRIORITY: Record<Priority, string> = { high: "高", medium: "中", low: "低" };

export function renderReportMarkdown({ doc, entries, speakerNames }: ReportInput): string {
  const names = speakerNameMap(doc, entries, speakerNames);
  const sub = (s: string) => s.replace(/\{\{\s*(S\d+)\s*\}\}/g, (_, t: string) => names.get(t) ?? t);
  const at = (ms?: number) => (ms === undefined ? "" : ` \`${clock(ms)}\``);
  const out: string[] = [];
  const m = doc.meta;
  out.push(`# ${sub(m.title)}`, "", `> ${dateTime(m.startedAt)} · ${duration(m.durationMs)}`, "");

  const o = doc.overview;
  if (o) {
    out.push("## 总览", "", sub(o.summary), "");
    if (o.highlights.length) {
      out.push("### 核心结论", "");
      o.highlights.forEach((h, i) => out.push(`${i + 1}. **${sub(h.title)}**：${sub(h.detail)}`));
      out.push("");
    }
    if (o.numbers.length) {
      out.push("### 关键数据", "", "| 数据 | 说明 | 备注 |", "| --- | --- | --- |");
      o.numbers.forEach((n) => out.push(`| ${sub(n.value)} | ${sub(n.label)} | ${sub(n.note ?? "")}${at(n.at)} |`));
      out.push("");
    }
    if (o.keywords.length) out.push(`**关键词**：${o.keywords.map((k) => sub(k.word)).join("、")}`, "");
  }
  if (doc.mindmap) out.push("## 思维导图", "", "```markdown", sub(doc.mindmap), "```", "");

  const pts = (list: Point[], depth = 0) =>
    list.forEach((p) => {
      out.push(`${"  ".repeat(depth)}- ${sub(p.text)}${at(p.at)}`);
      if (p.children?.length) pts(p.children, depth + 1);
    });
  if (doc.chapters.length) {
    out.push("## 详细内容", "");
    doc.chapters.forEach((c, i) => {
      out.push(`### ${i + 1}. ${sub(c.title)}（${clock(c.startMs)}–${clock(c.endMs)}）`, "");
      c.paragraphs.forEach((p) => out.push(sub(p), ""));
      if (c.points.length) {
        pts(c.points);
        out.push("");
      }
      if (c.table?.columns.length) {
        if (c.table.caption) out.push(`**${sub(c.table.caption)}**`, "");
        out.push(`| ${c.table.columns.map(sub).join(" | ")} |`, `| ${c.table.columns.map(() => "---").join(" | ")} |`);
        c.table.rows.forEach((r) => out.push(`| ${r.map(sub).join(" | ")} |`));
        out.push("");
      }
      c.quotes.forEach((q) => {
        out.push(`> ${q.text}`);
        if (q.translation) out.push(`> ${q.translation}`);
        out.push(`> —— ${q.speaker ? (names.get(q.speaker) ?? q.speaker) : ""}${at(q.at)}`, "");
      });
      if (c.callout) out.push(`> **${sub(c.callout.title ?? (c.callout.kind === "warn" ? "注意" : "小结"))}**：${sub(c.callout.text)}`, "");
    });
  }
  const a = doc.actions;
  if (a) {
    if (a.decisions.length) {
      out.push("## 已做出的决定", "");
      a.decisions.forEach((d) => out.push(`- ${sub(d.text)}${at(d.at)}`));
      out.push("");
    }
    if (a.questions.length) {
      out.push("## 待解决的问题", "");
      a.questions.forEach((d) => out.push(`- ${sub(d.text)}${at(d.at)}`));
      out.push("");
    }
    if (a.risks.length) {
      out.push("## 风险", "");
      a.risks.forEach((r) => out.push(`- 【${PRIORITY[r.level]}】${sub(r.text)}${at(r.at)}`));
      out.push("");
    }
    if (a.todos.length) {
      out.push("## 待办清单", "");
      const order: Record<Priority, number> = { high: 0, medium: 1, low: 2 };
      [...a.todos]
        .sort((x, y) => order[x.priority] - order[y.priority])
        .forEach((t) => {
          const meta = [t.owner && `负责人：${sub(t.owner)}`, t.due && `截止：${sub(t.due)}`, `优先级：${PRIORITY[t.priority]}`].filter(Boolean).join("，");
          out.push(`- [ ] ${sub(t.task)}（${meta}）${t.note ? `\n  ${sub(t.note)}` : ""}`);
        });
      out.push("");
    }
  }
  out.push("---", "", `由「听译」根据语音识别结果自动整理 · 模型 ${m.model}`);
  return out.join("\n");
}
