// 主窗口右侧的实时总结：当前话题、要点时间线、已发现的待办；可以立即总结、查看实时思维导图
import { useEffect, useMemo, useRef, useState } from "react";
import { api, errorText } from "../../lib/ipc";
import { Button, Spinner, cx } from "../../components/ui";
import { IconSpark, IconX } from "../../components/icons";
import { useSettings } from "../../store/settings";
import { useSession } from "../../store/session";
import { initSummaryListener, loadSummary, useSummary } from "../../store/summary";
import { speakerLabeler } from "../../lib/speakers";
import { clock } from "../../report/text";

export function SummaryPanel({ onClose }: { onClose: () => void }) {
  const sessionState = useSession((s) => s.state);
  const items = useSession((s) => s.items);
  const names = useSession((s) => s.speakerNames);
  const interval = useSettings((s) => s.settings?.summary.intervalMin ?? 5);
  const [id, setId] = useState<string | null>(null);
  const st = useSummary((s) => (id ? s.states[id] : undefined));
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());
  const bottom = useRef<HTMLDivElement>(null);

  useEffect(() => {
    void initSummaryListener();
    const t = setInterval(() => setNow(Date.now()), 30_000);
    return () => clearInterval(t);
  }, []);
  useEffect(() => {
    if (sessionState !== "running" && sessionState !== "idle") return;
    void api.currentRecordId().then((rid) => {
      setId(rid);
      if (rid) void loadSummary(rid);
    });
  }, [sessionState]);

  const notes = st?.notes ?? [];
  useEffect(() => {
    setPending(false);
    bottom.current?.scrollIntoView({ block: "end" });
  }, [notes.length]);

  // 说话人代号 → 名字
  const sub = useMemo(() => {
    const label = speakerLabeler(items, names);
    const map = new Map<string, string>();
    for (const s of st?.speakers ?? []) {
      const [channel, n] = s.key.split(":");
      map.set(s.token, label({ channel: channel as "mic" | "system", speaker: n === undefined ? null : Number(n) })?.label ?? s.label);
    }
    return (text: string) => text.replace(/\{\{\s*(S\d+)\s*\}\}/g, (_, t: string) => map.get(t) ?? t);
  }, [items, names, st?.speakers]);

  const summarizeNow = async () => {
    setError(null);
    setPending(true);
    try {
      await api.summarizeNow();
      setTimeout(() => setPending(false), 90_000);
    } catch (e) {
      setPending(false);
      setError(errorText(e));
    }
  };

  const todos = notes.flatMap((n) => n.todos.map((t) => ({ ...t, from: n.index })));
  const latest = notes[notes.length - 1];
  const updated = st?.updatedAt && notes.length ? Math.max(0, Math.round((now - st.updatedAt) / 60_000)) : null;
  const running = sessionState === "running";

  return (
    <aside className="flex w-[320px] shrink-0 flex-col border-l border-line bg-surface">
      <div className="flex h-11 shrink-0 items-center gap-2 border-b border-line px-4">
        <IconSpark size={15} className="text-accent" />
        <span className="text-[13px] font-semibold text-fg">实时总结</span>
        <span className="flex-1 truncate text-[11px] text-fg-3">{updated === null ? "" : updated < 1 ? "刚刚更新" : `${updated} 分钟前更新`}</span>
        <button className="-mr-1 rounded-md p-1 text-fg-3 hover:bg-surface-2 hover:text-fg" onClick={onClose} aria-label="收起">
          <IconX size={14} />
        </button>
      </div>

      <div className="selectable min-h-0 flex-1 overflow-y-auto px-4 py-3">
        {!notes.length ? (
          <div className="mt-10 px-2 text-center text-[13px] leading-relaxed text-fg-3">
            {running ? `每攒够约 ${interval} 分钟的内容整理一次要点，也可以点下面的「立即总结」` : "开始后，这里会实时显示要点和待办"}
          </div>
        ) : (
          <>
            {latest && (
              <div className="mb-3 rounded-lg bg-bg px-3 py-2">
                <div className="text-[11px] text-fg-3">{running ? "最近在聊" : "最后的话题"}</div>
                <div className="text-[13px] font-medium text-fg">{sub(latest.title)}</div>
              </div>
            )}
            <ol className="flex flex-col gap-3">
              {notes.map((n) => (
                <li key={n.index} className="relative pl-4">
                  <span className="absolute left-0 top-[7px] h-1.5 w-1.5 rounded-full bg-accent" />
                  <div className="flex items-baseline gap-2">
                    <span className="text-[11px] tabular-nums text-fg-3">{clock(n.startMs)}</span>
                    <span className="text-[13px] font-medium leading-snug text-fg">{sub(n.title)}</span>
                  </div>
                  <ul className="mt-1 flex flex-col gap-0.5">
                    {n.points.slice(0, 3).map((p, i) => (
                      <li key={i} className="text-[12.5px] leading-relaxed text-fg-2">
                        · {sub(p.text)}
                      </li>
                    ))}
                  </ul>
                </li>
              ))}
            </ol>
            {todos.length > 0 && (
              <div className="mt-5 border-t border-line pt-3">
                <div className="mb-2 text-[12px] font-semibold text-fg">待办（{todos.length}）</div>
                <ul className="flex flex-col gap-1.5">
                  {todos.map((t, i) => (
                    <li key={i} className="flex gap-2 text-[12.5px] leading-relaxed text-fg-2">
                      <span className="mt-1 h-3 w-3 shrink-0 rounded-[4px] border border-fg-3" />
                      <span>
                        {sub(t.task)}
                        {(t.owner || t.due) && <span className="text-fg-3"> · {[t.owner && sub(t.owner), t.due && sub(t.due)].filter(Boolean).join(" · ")}</span>}
                      </span>
                    </li>
                  ))}
                </ul>
              </div>
            )}
            <div ref={bottom} />
          </>
        )}
        {error && <div className="mt-3 text-[12px] text-danger">{error}</div>}
      </div>

      <div className="flex shrink-0 items-center gap-2 border-t border-line px-3 py-2">
        <Button size="sm" variant="ghost" disabled={!id || (!st?.outline && !notes.length)} onClick={() => id && void api.openReport(id)}>
          思维导图
        </Button>
        <div className="flex-1" />
        <Button size="sm" disabled={!running || pending} onClick={() => void summarizeNow()} className={cx(pending && "opacity-70")}>
          {pending && <Spinner size={12} />}
          {pending ? "整理中…" : "立即总结"}
        </Button>
      </div>
    </aside>
  );
}
