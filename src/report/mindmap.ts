// 思维导图：Markdown 大纲 → 左右分布的树 → 静态 SVG（不依赖任何库，导出的 HTML 离线、打印、访达预览都能正常显示）
//
// 颜色全部用 CSS 变量（--accent、--c1…--c8、--fg…），跟随报告的浅色 / 深色主题。
import { esc, plain, textWidth, wrap } from "./text";

export interface MindNode {
  text: string;
  children: MindNode[];
}

/**
 * 解析大纲：`#` 是中心主题，`##`/`###` 是分支，`-`/`*`/`1.` 列表按缩进再往下分层。
 * 没有 `#` 时用 fallbackTitle 当中心主题。
 */
export function parseOutline(md: string, fallbackTitle: string): MindNode {
  const root: MindNode = { text: fallbackTitle, children: [] };
  let hasRoot = false;
  const headings: MindNode[] = [root];
  let bulletBase: MindNode = root;
  let bullets: { indent: number; node: MindNode }[] = [];

  for (const raw of md.split(/\r?\n/)) {
    if (!raw.trim() || raw.trim().startsWith("```")) continue;
    const h = /^\s*(#{1,6})\s+(.+?)\s*#*\s*$/.exec(raw);
    if (h) {
      const text = plain(h[2]);
      let depth = h[1].length - 1;
      if (depth === 0) {
        if (!hasRoot && root.children.length === 0) {
          root.text = text;
          hasRoot = true;
          continue;
        }
        depth = 1;
      }
      depth = Math.min(depth, headings.length);
      const node: MindNode = { text, children: [] };
      headings[depth - 1].children.push(node);
      headings.length = depth;
      headings.push(node);
      bulletBase = node;
      bullets = [];
      continue;
    }
    const b = /^(\s*)(?:[-*+•]|\d+[.)、])\s+(.+)$/.exec(raw);
    if (b) {
      const indent = b[1].replace(/\t/g, "  ").length;
      while (bullets.length && bullets[bullets.length - 1].indent >= indent) bullets.pop();
      const parent = bullets.length ? bullets[bullets.length - 1].node : bulletBase;
      const node: MindNode = { text: plain(b[2]), children: [] };
      parent.children.push(node);
      bullets.push({ indent, node });
    }
  }
  return root;
}

// ───────────── 布局 ─────────────

interface Style {
  fs: number;
  px: number;
  py: number;
  maxW: number;
  lh: number;
  /** 到子节点的水平间距 */
  hgap: number;
  /** 子节点之间的垂直间距 */
  vgap: number;
}

/** 按层级：中心主题 / 一级分支 / 二级 / 三级及以下 */
const STYLES: Style[] = [
  { fs: 17, px: 18, py: 10, maxW: 180, lh: 1.35, hgap: 40, vgap: 18 },
  { fs: 14.5, px: 12, py: 7, maxW: 128, lh: 1.4, hgap: 26, vgap: 6 },
  { fs: 13.5, px: 3, py: 5, maxW: 168, lh: 1.45, hgap: 20, vgap: 3 },
  { fs: 12.5, px: 3, py: 4, maxW: 150, lh: 1.45, hgap: 18, vgap: 2 },
];
const MAX_DEPTH = 4;

interface Laid {
  /** 节点路径，如 "0.2.1"（折叠用） */
  path: string;
  /** 被折叠时藏起来的子节点数 */
  hidden: number;
  depth: number;
  branch: number;
  side: 1 | -1;
  lines: string[];
  w: number;
  h: number;
  /** 子树总高度 */
  sub: number;
  x: number;
  y: number;
  children: Laid[];
}

function measure(node: MindNode, depth: number, branch: number, side: 1 | -1, path: string, collapsed?: Set<string>): Laid {
  const st = STYLES[Math.min(depth, STYLES.length - 1)];
  const lines = wrap(node.text, st.maxW, st.fs, 3);
  const all = depth + 1 < MAX_DEPTH ? node.children : [];
  const folded = !!collapsed?.has(path) && all.length > 0;
  // 估算有误差，留 4% 余量，避免文字顶到边框；折叠的节点后面留出数字徽标的位置
  const textW = Math.max(...lines.map((l) => textWidth(l, st.fs)), st.fs) * 1.04 + (folded ? 26 : 0);
  const w = textW + st.px * 2;
  const h = lines.length * st.fs * st.lh + st.py * 2;
  const children = folded ? [] : all.map((c, i) => measure(c, depth + 1, branch, side, `${path}.${i}`, collapsed));
  const kidsH = children.reduce((s, c) => s + c.sub, 0) + Math.max(0, children.length - 1) * st.vgap;
  return { path, hidden: folded ? all.length : 0, depth, branch, side, lines, w, h, sub: Math.max(h, kidsH), x: 0, y: 0, children };
}

/** 把节点放进 [top, top + sub] 这条带里；nearX 是靠近父节点那一侧的 x */
function place(n: Laid, nearX: number, top: number) {
  const st = STYLES[Math.min(n.depth, STYLES.length - 1)];
  const cy = top + n.sub / 2;
  n.y = cy - n.h / 2;
  n.x = n.side === 1 ? nearX : nearX - n.w;
  if (!n.children.length) return;
  const total = n.children.reduce((s, c) => s + c.sub, 0) + (n.children.length - 1) * st.vgap;
  const childNear = n.side === 1 ? n.x + n.w + st.hgap : n.x - st.hgap;
  let t = cy - total / 2;
  for (const c of n.children) {
    place(c, childNear, t);
    t += c.sub + st.vgap;
  }
}

function setSide(n: Laid, side: 1 | -1) {
  n.side = side;
  n.children.forEach((c) => setSide(c, side));
}

/** 一级分支分到左右两边，使两边高度尽量接近；顺序按顺时针（右边从上到下，左边从下到上） */
function split(kids: Laid[]): { right: Laid[]; left: Laid[] } {
  if (kids.length <= 1) return { right: kids, left: [] };
  const total = kids.reduce((s, c) => s + c.sub, 0);
  let best = 1;
  let bestDiff = Infinity;
  let acc = 0;
  for (let k = 1; k < kids.length; k++) {
    acc += kids[k - 1].sub;
    const diff = Math.abs(acc - (total - acc));
    if (diff <= bestDiff) {
      best = k;
      bestDiff = diff;
    }
    if (acc > total / 2) break;
  }
  return { right: kids.slice(0, best), left: kids.slice(best).reverse() };
}

// ───────────── 绘制 ─────────────

const f = (n: number) => Math.round(n * 10) / 10;

function curve(x0: number, y0: number, x1: number, y1: number): string {
  const mx = (x0 + x1) / 2;
  return `M${f(x0)},${f(y0)} C${f(mx)},${f(y0)} ${f(mx)},${f(y1)} ${f(x1)},${f(y1)}`;
}

/** 节点连线的起点（父节点远离中心的一侧）与终点（子节点靠近中心的一侧） */
function anchorOut(n: Laid): [number, number] {
  const x = n.side === 1 ? n.x + n.w : n.x;
  return [x, n.depth <= 1 ? n.y + n.h / 2 : n.y + n.h];
}
function anchorIn(n: Laid): [number, number] {
  const x = n.side === 1 ? n.x : n.x + n.w;
  return [x, n.depth <= 1 ? n.y + n.h / 2 : n.y + n.h];
}

function textSvg(n: Laid, cls: string): string {
  const st = STYLES[Math.min(n.depth, STYLES.length - 1)];
  const lineH = st.fs * st.lh;
  const x = n.depth === 0 ? n.x + n.w / 2 : n.x + st.px;
  const anchor = n.depth === 0 ? ' text-anchor="middle"' : "";
  const tspans = n.lines
    .map((l, i) => `<tspan x="${f(x)}" y="${f(n.y + st.py + lineH * i + lineH / 2 + st.fs * 0.36)}">${esc(l)}</tspan>`)
    .join("");
  return `<text class="${cls}" font-size="${st.fs}"${anchor}>${tspans}</text>`;
}

/** 折叠徽标：被藏起来的子节点数 */
function badge(n: Laid): string {
  if (!n.hidden) return "";
  const cx = n.x + n.w - 14;
  const cy = n.depth <= 1 ? n.y + n.h / 2 : n.y + n.h / 2 - 1;
  return `<g class="mm-fold"><circle cx="${f(cx)}" cy="${f(cy)}" r="9"/><text x="${f(cx)}" y="${f(cy + 3.6)}" text-anchor="middle" font-size="10">${n.hidden}</text></g>`;
}

function drawBranch(n: Laid, links: string[], nodes: string[]) {
  const [ox, oy] = anchorOut(n);
  const width = n.depth === 1 ? 1.8 : 1.3;
  for (const c of n.children) {
    const [ix, iy] = anchorIn(c);
    links.push(`<path class="mm-link" stroke-width="${width}" d="${curve(ox, oy, ix, iy)}"/>`);
  }
  const open = `<g class="mm-node" data-path="${n.path}">`;
  if (n.depth === 1) {
    nodes.push(`${open}<rect class="mm-box" x="${f(n.x)}" y="${f(n.y)}" width="${f(n.w)}" height="${f(n.h)}" rx="8"/>${textSvg(n, "mm-t1")}${badge(n)}</g>`);
  } else {
    const y = n.y + n.h;
    nodes.push(
      `${open}<rect class="mm-hit" x="${f(n.x)}" y="${f(n.y)}" width="${f(n.w)}" height="${f(n.h)}"/><path class="mm-link" stroke-width="${n.depth === 2 ? 1.6 : 1.2}" d="M${f(n.x)},${f(y)} H${f(n.x + n.w)}"/>${textSvg(n, n.depth === 2 ? "mm-t2" : "mm-t3")}${badge(n)}</g>`,
    );
  }
  n.children.forEach((c) => drawBranch(c, links, nodes));
}

function walk(n: Laid, fn: (n: Laid) => void) {
  fn(n);
  n.children.forEach((c) => walk(c, fn));
}

export interface MindmapSvg {
  svg: string;
  width: number;
  height: number;
}

/** 布局：balanced 左右分布；right 全部向右展开（更窄更高） */
export type MindmapLayout = "balanced" | "right";

interface Placed {
  root: Laid;
  minX: number;
  minY: number;
  width: number;
  height: number;
}

const PAD = 16;

function layout(tree: MindNode, mode: MindmapLayout, collapsed?: Set<string>): Placed {
  const root = measure(tree, 0, -1, 1, "0", collapsed);
  root.x = -root.w / 2;
  root.y = -root.h / 2;
  root.children.forEach((c, i) => walk(c, (n) => (n.branch = i)));
  const { right, left } = mode === "balanced" ? split(root.children) : { right: root.children, left: [] };
  left.forEach((c) => setSide(c, -1));
  const st = STYLES[0];
  for (const [group, near] of [
    [right, root.x + root.w + st.hgap],
    [left, root.x - st.hgap],
  ] as const) {
    const total = group.reduce((s, c) => s + c.sub, 0) + Math.max(0, group.length - 1) * st.vgap;
    let t = -total / 2;
    for (const c of group) {
      place(c, near, t);
      t += c.sub + st.vgap;
    }
  }
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  walk(root, (n) => {
    minX = Math.min(minX, n.x);
    minY = Math.min(minY, n.y);
    maxX = Math.max(maxX, n.x + n.w);
    maxY = Math.max(maxY, n.y + n.h);
  });
  return { root, minX: minX - PAD, minY: minY - PAD, width: Math.ceil(maxX - minX + PAD * 2), height: Math.ceil(maxY - minY + PAD * 2) };
}

/** 选布局：左右分布放得下（不用明显缩小）就用它，否则改成向右展开，仍放不下就取较窄的那个 */
function chooseLayout(tree: MindNode, fitWidth: number): Placed {
  const balanced = layout(tree, "balanced");
  if (balanced.width <= fitWidth * 1.12) return balanced;
  const right = layout(tree, "right");
  if (right.width <= fitWidth * 1.12) return right;
  return right.width < balanced.width ? right : balanced;
}

export interface MindmapOptions {
  label?: string;
  /** 固定布局；不传则按 fitWidth 自动选择 */
  layout?: MindmapLayout;
  /** 显示区域的宽度（自动选布局用） */
  fitWidth?: number;
  /** 折叠起来的节点路径 */
  collapsed?: Set<string>;
}

/** 生成思维导图 SVG。宽高是自然尺寸，页面里可以按宽度缩放 */
export function renderMindmap(tree: MindNode, opts: MindmapOptions = {}): MindmapSvg {
  const { root, minX, minY, width, height } = opts.layout ? layout(tree, opts.layout, opts.collapsed) : chooseLayout(tree, opts.fitWidth ?? 800);
  const groups: string[] = [];
  root.children.forEach((c) => {
    const links: string[] = [];
    const nodes: string[] = [];
    const [ox, oy] = c.side === 1 ? [root.x + root.w, 0] : [root.x, 0];
    const [ix, iy] = anchorIn(c);
    links.push(`<path class="mm-link" stroke-width="2.4" d="${curve(ox, oy, ix, iy)}"/>`);
    drawBranch(c, links, nodes);
    groups.push(`<g style="--b:var(--c${(c.branch % 8) + 1})">${links.join("")}${nodes.join("")}</g>`);
  });
  const rootSvg =
    `<rect class="mm-root" x="${f(root.x)}" y="${f(root.y)}" width="${f(root.w)}" height="${f(root.h)}" rx="${root.lines.length > 1 ? 14 : f(root.h / 2)}"/>` +
    textSvg(root, "mm-t0");
  const svg =
    `<svg class="mindmap" xmlns="http://www.w3.org/2000/svg" viewBox="${f(minX)} ${f(minY)} ${width} ${height}" width="${width}" height="${height}" role="img" aria-label="${esc(opts.label ?? "思维导图")}">` +
    groups.join("") +
    rootSvg +
    `</svg>`;
  return { svg, width, height };
}

/** 单独导出的 SVG：颜色直接写进去（脱离报告样式也能正常显示，浅色） */
export function standaloneMindmapSvg(tree: MindNode): string {
  const { svg } = renderMindmap(tree, { layout: "balanced" });
  const palette = ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"];
  const style = `<style>
svg{background:#fff;font-family:-apple-system,BlinkMacSystemFont,"PingFang SC","Hiragino Sans GB","Microsoft YaHei",sans-serif}
${palette.map((c, i) => `g[style*="--c${i + 1})"]{--b:${c}}`).join("\n")}
.mm-link{fill:none;stroke:var(--b);stroke-linecap:round}
.mm-box{fill:var(--b);fill-opacity:.13;stroke:var(--b);stroke-width:1.5}
.mm-root{fill:#3d63f5}.mm-t0{fill:#fff;font-weight:700}.mm-t1{fill:#16181d;font-weight:600}.mm-t2{fill:#16181d}.mm-t3{fill:#4f5560}
.mm-hit{fill:transparent}.mm-fold circle{fill:var(--b)}.mm-fold text{fill:#fff;font-weight:600}
</style>`;
  return `<?xml version="1.0" encoding="UTF-8"?>\n` + svg.replace(/^<svg([^>]*)>/, `<svg$1>${style}`);
}
