// 主窗口底部的总结报告提示：停止后显示报告的生成进度，完成后点「查看」打开报告窗口
import { useEffect, useState } from "react";
import { api } from "../../lib/ipc";
import { Button, Spinner } from "../../components/ui";
import { useSession } from "../../store/session";
import { initSummaryListener, loadSummary, useSummary } from "../../store/summary";

export function SummaryBar() {
  const sessionState = useSession((s) => s.state);
  const [id, setId] = useState<string | null>(null);
  const [dismissed, setDismissed] = useState<string | null>(null);
  const st = useSummary((s) => (id ? s.states[id] : undefined));

  useEffect(() => {
    void initSummaryListener();
  }, []);
  useEffect(() => {
    if (sessionState !== "idle" && sessionState !== "running") return;
    void api.currentRecordId().then((rid) => {
      setId(rid);
      if (rid) void loadSummary(rid);
    });
  }, [sessionState]);

  if (!id || !st || sessionState !== "idle" || dismissed === id) return null;
  if (st.phase !== "generating" && st.phase !== "done" && st.phase !== "failed") return null;
  const title = st.report?.meta.title;
  return (
    <div className="flex h-10 shrink-0 items-center gap-2 border-t border-line bg-accent-soft/60 px-4 text-[13px]">
      <span className="text-accent">✦</span>
      <span className="font-medium text-fg">总结报告</span>
      {st.phase === "generating" ? (
        <span className="flex min-w-0 flex-1 items-center gap-1.5 truncate text-fg-2">
          <Spinner size={12} />
          {st.report?.mindmap ? `思维导图已生成 · ${st.stage ?? "报告生成中…"}` : (st.stage ?? "准备中…")}
        </span>
      ) : st.phase === "done" ? (
        <span className="min-w-0 flex-1 truncate text-fg-2">已生成{title ? `：${title}` : ""}</span>
      ) : (
        <span className="min-w-0 flex-1 truncate text-danger">没有生成成功{st.error ? `：${st.error}` : ""}</span>
      )}
      <Button size="sm" variant={st.phase === "done" ? "primary" : "secondary"} onClick={() => void api.openReport(id)}>
        查看
      </Button>
      {st.phase !== "generating" && (
        <button className="px-1 text-fg-3 hover:text-fg" onClick={() => setDismissed(id)} aria-label="关闭">
          ×
        </button>
      )}
    </div>
  );
}
