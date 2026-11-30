// 应用内的思维导图：左右分布，可缩放（⌘ + 滚轮 / 触控板捏合 / 按钮）、拖动，点分支折叠或展开
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { parseOutline, renderMindmap } from "../../report/mindmap";
import { Button, cx } from "../../components/ui";

export function MindmapView({ markdown, title, streaming }: { markdown: string; title: string; streaming?: boolean }) {
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  const [view, setView] = useState({ x: 0, y: 0, k: 1 });
  const [fitted, setFitted] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  const drag = useRef<{ x: number; y: number; vx: number; vy: number; moved: boolean } | null>(null);

  const { svg, width, height } = useMemo(() => renderMindmap(parseOutline(markdown, title), { layout: "balanced", collapsed }), [markdown, title, collapsed]);

  const fit = () => {
    const el = box.current;
    if (!el || !width) return;
    const k = Math.min(1.4, Math.max(0.2, Math.min((el.clientWidth - 48) / width, (el.clientHeight - 48) / height)));
    setView({ k, x: (el.clientWidth - width * k) / 2, y: (el.clientHeight - height * k) / 2 });
  };
  // 第一次显示、生成过程中：自动适应窗口
  useLayoutEffect(() => {
    if (!fitted || streaming) {
      fit();
      if (!streaming) setFitted(true);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [width, height, streaming]);
  useEffect(() => {
    const onResize = () => fit();
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  });

  const zoomAt = (factor: number, cx: number, cy: number) =>
    setView((v) => {
      const k = Math.min(3, Math.max(0.15, v.k * factor));
      const r = k / v.k;
      return { k, x: cx - (cx - v.x) * r, y: cy - (cy - v.y) * r };
    });

  const onWheel = (e: React.WheelEvent) => {
    const rect = box.current!.getBoundingClientRect();
    if (e.ctrlKey || e.metaKey) zoomAt(Math.exp(-e.deltaY * 0.01), e.clientX - rect.left, e.clientY - rect.top);
    else setView((v) => ({ ...v, x: v.x - e.deltaX, y: v.y - e.deltaY }));
  };

  const onClick = (e: React.MouseEvent) => {
    if (drag.current?.moved) return;
    const node = (e.target as Element).closest?.("[data-path]");
    const path = node?.getAttribute("data-path");
    if (!path || path === "0") return;
    setCollapsed((c) => {
      const n = new Set(c);
      if (n.has(path)) n.delete(path);
      else n.add(path);
      return n;
    });
  };

  const center = () => {
    const el = box.current!;
    return [el.clientWidth / 2, el.clientHeight / 2] as const;
  };

  return (
    <div className="relative h-full w-full overflow-hidden bg-surface">
      <div
        ref={box}
        className={cx("h-full w-full select-none", drag.current ? "cursor-grabbing" : "cursor-grab")}
        onWheel={onWheel}
        onMouseDown={(e) => {
          drag.current = { x: e.clientX, y: e.clientY, vx: view.x, vy: view.y, moved: false };
        }}
        onMouseMove={(e) => {
          const d = drag.current;
          if (!d) return;
          if (Math.abs(e.clientX - d.x) + Math.abs(e.clientY - d.y) > 3) d.moved = true;
          setView((v) => ({ ...v, x: d.vx + e.clientX - d.x, y: d.vy + e.clientY - d.y }));
        }}
        onMouseUp={() => setTimeout(() => (drag.current = null))}
        onMouseLeave={() => (drag.current = null)}
        onClick={onClick}
      >
        <div
          className="mindmap-host origin-top-left"
          style={{ transform: `translate(${view.x}px, ${view.y}px) scale(${view.k})`, width, height }}
          dangerouslySetInnerHTML={{ __html: svg }}
        />
      </div>
      <div className="absolute bottom-4 right-4 flex items-center gap-1 rounded-xl border border-line bg-bg p-1 shadow-sm">
        <Button size="sm" variant="ghost" onClick={() => zoomAt(1 / 1.25, ...center())} aria-label="缩小">
          −
        </Button>
        <span className="w-12 text-center text-xs tabular-nums text-fg-2">{Math.round(view.k * 100)}%</span>
        <Button size="sm" variant="ghost" onClick={() => zoomAt(1.25, ...center())} aria-label="放大">
          +
        </Button>
        <div className="mx-1 h-4 w-px bg-line" />
        <Button size="sm" variant="ghost" onClick={fit}>
          适应窗口
        </Button>
        <Button size="sm" variant="ghost" onClick={() => setCollapsed(new Set())} disabled={!collapsed.size}>
          全部展开
        </Button>
      </div>
      {/* 和右下角工具条（38px 高）垂直居中对齐 */}
      <p className="pointer-events-none absolute bottom-4 left-4 flex h-[38px] items-center text-[11px] text-fg-3">拖动移动 · ⌘ + 滚轮或双指缩放 · 点分支折叠 / 展开</p>
    </div>
  );
}
