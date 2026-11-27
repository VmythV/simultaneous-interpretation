// 说话人标签：不同的人不同颜色；可改名时点一下弹出输入框（同名的人视为同一个人）
import { useEffect, useRef, useState } from "react";
import { cx } from "./ui";
import type { SpeakerTagInfo } from "../lib/speakers";

export function SpeakerTag({
  info,
  onRename,
  suggestions = [],
  className,
}: {
  info: SpeakerTagInfo;
  /** 传入时可点击改名；name 为空表示恢复默认 */
  onRename?: (key: string, name: string) => void;
  /** 改名时可以直接选的已有名字（选同一个名字 = 合并成一个人） */
  suggestions?: string[];
  className?: string;
}) {
  const [editing, setEditing] = useState(false);
  const style = { background: `var(--spk${info.tone}-bg)`, color: `var(--spk${info.tone}-fg)` };
  const tag = (
    <span
      className={cx("inline-block h-5 max-w-[9em] truncate rounded-md px-1.5 text-[11px] font-medium leading-5", onRename && "cursor-pointer hover:brightness-95", className)}
      style={style}
      title={onRename ? "点击改名" : undefined}
      onClick={onRename ? () => setEditing(true) : undefined}
    >
      {info.label}
    </span>
  );
  if (!onRename) return tag;
  return (
    <span className="relative inline-block shrink-0">
      {tag}
      {editing && (
        <RenamePopover
          info={info}
          suggestions={suggestions.filter((s) => s !== info.label)}
          onClose={() => setEditing(false)}
          onSave={(name) => {
            setEditing(false);
            onRename(info.key, name);
          }}
        />
      )}
    </span>
  );
}

function RenamePopover({
  info,
  suggestions,
  onClose,
  onSave,
}: {
  info: SpeakerTagInfo;
  suggestions: string[];
  onClose: () => void;
  onSave: (name: string) => void;
}) {
  const [value, setValue] = useState(info.custom ? info.label : "");
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const onDown = (e: MouseEvent) => {
      if (ref.current && !ref.current.contains(e.target as Node)) onClose();
    };
    window.addEventListener("mousedown", onDown);
    return () => window.removeEventListener("mousedown", onDown);
  }, [onClose]);

  return (
    <div ref={ref} className="absolute left-0 top-6 z-30 w-56 rounded-xl border border-line bg-bg p-3 shadow-lg">
      <div className="mb-1.5 text-[12px] text-fg-3">给「{info.label}」起个名字</div>
      <input
        autoFocus
        value={value}
        maxLength={20}
        placeholder="比如：张三"
        onChange={(e) => setValue(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") onSave(value.trim());
          if (e.key === "Escape") onClose();
        }}
        className="h-8 w-full rounded-lg border border-line bg-surface px-2.5 text-[13px] text-fg outline-none focus:border-accent"
      />
      {suggestions.length > 0 && (
        <div className="mt-2 flex flex-wrap gap-1">
          <span className="w-full text-[11px] text-fg-3">和他是同一个人？</span>
          {suggestions.slice(0, 8).map((s) => (
            <button key={s} className="rounded-md bg-surface-2 px-1.5 py-0.5 text-[11px] text-fg-2 hover:text-fg" onClick={() => onSave(s)}>
              {s}
            </button>
          ))}
        </div>
      )}
      <div className="mt-2.5 flex items-center justify-between">
        {info.custom ? (
          <button className="text-[12px] text-fg-3 hover:text-fg" onClick={() => onSave("")}>
            恢复默认
          </button>
        ) : (
          <span />
        )}
        <button className="rounded-lg bg-accent px-3 py-1 text-[12px] font-medium text-on-accent hover:bg-accent-hover" onClick={() => onSave(value.trim())}>
          保存
        </button>
      </div>
    </div>
  );
}
