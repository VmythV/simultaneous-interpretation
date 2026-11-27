// 报告渲染用的文本工具：转义、时间格式、文字宽度估算与折行（SVG 里没有自动换行，只能自己算）

const ESC: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };

/** HTML / SVG 转义：报告里所有来自模型或原文的文字都要经过这里 */
export function esc(s: string | number | undefined | null): string {
  return String(s ?? "").replace(/[&<>"']/g, (c) => ESC[c]);
}

const pad = (n: number) => String(n).padStart(2, "0");

/** 相对时间：不到 1 小时 "12:03"，否则 "1:02:03" */
export function clock(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  return s >= 3600 ? `${Math.floor(s / 3600)}:${pad(Math.floor(s / 60) % 60)}:${pad(s % 60)}` : `${pad(Math.floor(s / 60))}:${pad(s % 60)}`;
}

/** 时长："不到 1 分钟" / "18 分钟" / "1 小时 12 分钟" */
export function duration(ms: number): string {
  const min = Math.round(ms / 60_000);
  if (min < 1) return "不到 1 分钟";
  if (min < 60) return `${min} 分钟`;
  return min % 60 ? `${Math.floor(min / 60)} 小时 ${min % 60} 分钟` : `${min / 60} 小时`;
}

/** 字数："860 字" / "1.6 万字" */
export function charCount(n: number): string {
  return n >= 10_000 ? `${(n / 10_000).toFixed(1).replace(/\.0$/, "")} 万字` : `${n.toLocaleString("en-US")} 字`;
}

const WEEK = ["日", "一", "二", "三", "四", "五", "六"];

/** 绝对时间："2026年11月27日 周五 14:00" */
export function dateTime(ms: number): string {
  const d = new Date(ms);
  return `${d.getFullYear()}年${d.getMonth() + 1}月${d.getDate()}日 周${WEEK[d.getDay()]} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

// ───────────── 宽度估算 ─────────────

/** 单个字符的宽度（以字号为单位，按苹方 / 系统字体估算） */
function charEm(ch: string): number {
  const c = ch.codePointAt(0) ?? 0;
  if (c >= 0x2e80) return 1; // 中日韩文字、全角标点
  if (c >= 0x2190 && c <= 0x22ff) return 1; // 箭头、数学符号（→ ≥ ≈）
  if (ch === " ") return 0.3;
  if (/[0-9]/.test(ch)) return 0.6;
  if (/[A-Z]/.test(ch)) return 0.68;
  if (/[il.,:;!|'`]/.test(ch)) return 0.3;
  if (/[a-z]/.test(ch)) return 0.55;
  return 0.6;
}

export function textWidth(s: string, fontSize: number): number {
  let w = 0;
  for (const ch of s) w += charEm(ch);
  return w * fontSize;
}

/** 行首不能出现的标点 */
const NO_LINE_START = "，。、；：！？）》」』】”’,.;:!?)%";

/**
 * 按最大宽度折行：英文单词、数字不拆开，中文逐字可断；标点不放到行首。
 * 超过 maxLines 时最后一行加省略号。
 */
export function wrap(s: string, maxWidth: number, fontSize: number, maxLines = 4): string[] {
  const tokens = s.trim().match(/[A-Za-z0-9][A-Za-z0-9.%+\-_/']*|\s+|./gu) ?? [];
  const lines: string[] = [];
  let line = "";
  let width = 0;
  for (const tok of tokens) {
    const isSpace = /^\s+$/.test(tok);
    const w = textWidth(isSpace ? " " : tok, fontSize);
    if (width + w > maxWidth && line && !isSpace && !NO_LINE_START.includes(tok)) {
      lines.push(line.trimEnd());
      line = "";
      width = 0;
    }
    if (isSpace && !line) continue;
    // 单个英文词比整行还长：硬拆
    if (w > maxWidth && !isSpace) {
      for (const ch of tok) {
        const cw = textWidth(ch, fontSize);
        if (width + cw > maxWidth && line) {
          lines.push(line);
          line = "";
          width = 0;
        }
        line += ch;
        width += cw;
      }
      continue;
    }
    line += isSpace ? " " : tok;
    width += w;
  }
  if (line.trim()) lines.push(line.trimEnd());
  if (lines.length > maxLines) {
    const kept = lines.slice(0, maxLines);
    let last = kept[maxLines - 1];
    while (last && textWidth(last + "…", fontSize) > maxWidth) last = [...last].slice(0, -1).join("");
    kept[maxLines - 1] = last + "…";
    return kept;
  }
  return lines;
}

/** 去掉模型可能带上的 Markdown 强调符号 */
export function plain(s: string): string {
  return s
    .replace(/\*\*(.+?)\*\*/g, "$1")
    .replace(/__(.+?)__/g, "$1")
    .replace(/`([^`]+)`/g, "$1")
    .trim();
}

/** 正文里允许 **加粗**：先转义，再把成对的 ** 换成 <strong> */
export function rich(s: string): string {
  return esc(s.trim()).replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>");
}
