// 总结报告窗口：「思维导图 | 报告」两页。生成中显示进度，思维导图边生成边显示，报告每完成一部分刷新一次
import { useEffect, useMemo, useRef, useState } from "react";
import { api, errorText, events, type HistoryRecord, type Regenerate, type SummaryState } from "../../lib/ipc";
import { Button, Menu, Spinner, cx } from "../../components/ui";
import { IconExport } from "../../components/icons";
import { useSettings } from "../../store/settings";
import { initSummaryListener, loadSummary, useSummary } from "../../store/summary";
import { renderReportHtml, speakerNameMap } from "../../report/render";
import { renderReportMarkdown } from "../../report/markdown";
import { parseOutline, standaloneMindmapSvg } from "../../report/mindmap";
import { dateTime, duration } from "../../report/text";
import type { ReportDoc } from "../../report/types";
import { MindmapView } from "./MindmapView";

type Tab = "mindmap" | "report";

export function ReportWindow({ initialId }: { initialId: string }) {
  const [id, setId] = useState(initialId);
  const [record, setRecord] = useState<HistoryRecord | null>(null);
  const [recordError, setRecordError] = useState<string | null>(null);
  const [tab, setTab] = useState<Tab | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const state = useSummary((s) => s.states[id]);
  const draft = useSummary((s) => s.drafts[id]);

  const reloadRecord = (rid = id) =>
    api
      .getHistory(rid)
      .then((r) => {
        setRecord(r);
        setRecordError(null);
      })
      .catch((e) => setRecordError(errorText(e)));

  useEffect(() => {
    let cancelled = false;
    const cleanups: (() => void)[] = [];
    (async () => {
      await useSettings.getState().load();
      const un = [
        await initSummaryListener(),
        await events.reportOpen((rid) => {
          setTab(null);
          setId(rid);
        }),
        await events.historyChanged(() => void reloadRecord()),
        await events.speakerNames(() => void reloadRecord()),
      ];
      if (cancelled) return un.forEach((f) => f());
      cleanups.push(...un);
    })();
    return () => {
      cancelled = true;
      cleanups.forEach((f) => f());
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    setRecord(null);
    void reloadRecord(id);
    void loadSummary(id);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  const report = state?.report;
  const generating = state?.phase === "generating";
  // 默认页：打开时报告已经生成完就看报告，否则先看思维导图；之后不自动切换
  const current: Tab = tab ?? (state?.phase === "done" ? "report" : "mindmap");
  useEffect(() => {
    if (tab === null && state !== undefined) setTab(state?.phase === "done" ? "report" : "mindmap");
  }, [tab, state]);
  const title = report?.meta.title || (record ? `${dateTime(record.startedAt)} 的记录` : "总结报告");
  useEffect(() => {
    document.title = `${title} · 总结报告`;
  }, [title]);

  const names = useMemo(() => (report && record ? speakerNameMap(report, record.entries, record.speakerNames) : new Map<string, string>()), [report, record]);
  const resolve = (s: string) => s.replace(/\{\{\s*(S\d+)\s*\}\}/g, (_, t: string) => names.get(t) ?? t);
  const mindmapMd = report?.mindmap ?? draft ?? state?.outline;

  const generate = async (mode: Regenerate) => {
    setNotice(null);
    try {
      await api.generateSummary(id, mode);
      void loadSummary(id);
    } catch (e) {
      setNotice(errorText(e));
    }
  };

  const html = () => renderReportHtml({ doc: report!, entries: record!.entries, speakerNames: record!.speakerNames });
  const exportAs = async (kind: "html" | "md" | "svg") => {
    if (!report || !record) return;
    try {
      const content =
        kind === "html"
          ? html()
          : kind === "md"
            ? renderReportMarkdown({ doc: report, entries: record.entries, speakerNames: record.speakerNames })
            : standaloneMindmapSvg(parseOutline(resolve(report.mindmap ?? ""), resolve(title)));
      const filter = kind === "html" ? "HTML 报告" : kind === "md" ? "Markdown" : "SVG 图片";
      const path = await api.saveTextFile(kind === "svg" ? `${title} 思维导图` : title, kind, filter, content);
      if (path) setNotice(`已导出到 ${path}`);
    } catch (e) {
      setNotice(`导出失败：${errorText(e)}`);
    }
  };

  return (
    <div className="flex h-full flex-col bg-bg">
      {/* 红绿灯浮在这条顶栏上（见 commands.rs 的 open_report），左边留出位置 */}
      <header data-tauri-drag-region className="flex h-[60px] shrink-0 items-center gap-3 border-b border-line pl-[94px] pr-4">
        <div data-tauri-drag-region className="min-w-0 flex-1">
          <div data-tauri-drag-region className="truncate text-[14px] font-semibold text-fg">
            {resolve(title)}
          </div>
          <div data-tauri-drag-region className="flex items-center gap-1.5 truncate text-xs text-fg-3">
            {record && `${dateTime(record.startedAt)} · ${duration(Math.max(0, record.endedAt - record.startedAt))}`}
            {state?.stage && (
              <>
                <span>·</span>
                <Spinner size={11} />
                <span className="text-accent">{state.stage}</span>
              </>
            )}
          </div>
        </div>
        {state && (
          <div className="flex rounded-[10px] bg-surface-2 p-[3px]">
            {(["mindmap", "report"] as Tab[]).map((t) => (
              <button
                key={t}
                onClick={() => setTab(t)}
                className={cx("rounded-[7px] px-3.5 py-1 text-[13px]", current === t ? "bg-bg font-semibold text-fg shadow-sm" : "text-fg-2 hover:text-fg")}
              >
                {t === "mindmap" ? "思维导图" : "报告"}
              </button>
            ))}
          </div>
        )}
        <div className="flex flex-1 justify-end gap-1">
          {generating ? (
            <Button size="sm" variant="ghost" onClick={() => void api.cancelSummary(id)}>
              取消生成
            </Button>
          ) : (
            report &&
            record && (
              <>
                <Menu
                  placement="down"
                  align="right"
                  trigger={(toggle) => (
                    <Button size="sm" variant="ghost" onClick={toggle}>
                      <IconExport size={14} />
                      导出
                    </Button>
                  )}
                  items={[
                    { label: "HTML 报告 (.html)", hint: "单个文件，离线可看，可以直接发给别人", onSelect: () => void exportAs("html") },
                    { label: "Markdown (.md)", hint: "适合放进笔记软件", onSelect: () => void exportAs("md") },
                    ...(report.mindmap ? [{ label: "思维导图图片 (.svg)", hint: "矢量图，放大不模糊", onSelect: () => void exportAs("svg") }] : []),
                  ]}
                />
                <Button size="sm" variant="ghost" onClick={() => void api.openInBrowser(id, html())}>
                  在浏览器中打开
                </Button>
                <Menu
                  placement="down"
                  align="right"
                  trigger={(toggle) => (
                    <Button size="sm" variant="ghost" onClick={toggle}>
                      重新生成
                    </Button>
                  )}
                  items={[
                    { label: "重新生成报告", hint: "复用已整理的内容，较快", onSelect: () => void generate("report") },
                    { label: "从头重新整理", hint: "改过说话人或设置后用这个", onSelect: () => void generate("full") },
                  ]}
                />
              </>
            )
          )}
        </div>
      </header>

      {notice && (
        <div className="flex items-center gap-2 border-b border-line bg-surface px-5 py-2 text-[12.5px] text-fg-2">
          <span className="min-w-0 flex-1 truncate">{notice}</span>
          <button className="text-fg-3 hover:text-fg" onClick={() => setNotice(null)}>
            关闭
          </button>
        </div>
      )}
      {report && record && <NameHints report={report} record={record} names={names} onChanged={setRecord} />}

      <main className="min-h-0 flex-1">
        {recordError ? (
          <Empty text={recordError} />
        ) : state === undefined || !record ? (
          <Empty text={<Spinner />} />
        ) : !state || (state.phase !== "generating" && !report && !state.notes.length) ? (
          <Empty
            text="这条记录还没有总结报告"
            action={
              <Button variant="primary" onClick={() => void generate("missing")}>
                生成总结报告
              </Button>
            }
          />
        ) : state.phase === "failed" && !report?.chapters.length ? (
          <Failed state={state} onRetry={() => void generate("missing")} />
        ) : current === "mindmap" ? (
          mindmapMd ? (
            <MindmapView markdown={resolve(mindmapMd)} title={resolve(title)} streaming={!report?.mindmap && generating} />
          ) : (
            <Progress state={state} />
          )
        ) : report ? (
          <ReportFrame doc={report} record={record} />
        ) : (
          <Progress state={state} />
        )}
      </main>
      {state?.phase === "failed" && report?.chapters.length ? (
        <footer className="flex items-center gap-3 border-t border-line px-5 py-2 text-[12.5px]">
          <span className="text-danger">{state.error ?? "有部分内容没有生成成功"}</span>
          <Button size="sm" onClick={() => void generate("missing")}>
            继续生成
          </Button>
        </footer>
      ) : null}
    </div>
  );
}

function Empty({ text, action }: { text: React.ReactNode; action?: React.ReactNode }) {
  return (
    <div className="flex h-full flex-col items-center justify-center gap-4 px-8 text-center text-[14px] text-fg-2">
      {text}
      {action}
    </div>
  );
}

function Failed({ state, onRetry }: { state: SummaryState; onRetry: () => void }) {
  return (
    <Empty
      text={
        <div className="max-w-[460px]">
          <div className="text-[15px] font-medium text-fg">总结报告没有生成成功</div>
          <div className="mt-1.5 text-[13px] leading-relaxed text-fg-3">{state.error}</div>
        </div>
      }
      action={
        <div className="flex gap-2">
          <Button variant="primary" onClick={onRetry}>
            继续生成
          </Button>
          <Button onClick={() => void api.openSettings("summary")}>检查设置</Button>
        </div>
      }
    />
  );
}

function Progress({ state }: { state: SummaryState }) {
  if (state.phase === "live")
    return (
      <Empty
        text={
          <div className="max-w-[420px]">
            <div className="text-[15px] font-medium text-fg">正在记录中</div>
            <div className="mt-1.5 text-[13px] leading-relaxed text-fg-3">整理出要点后这里会显示实时思维导图；停止后会生成完整的思维导图和报告。</div>
          </div>
        }
      />
    );
  return (
    <div className="flex h-full flex-col items-center justify-center gap-3 text-center">
      <Spinner size={22} />
      <div className="text-[14px] text-fg-2">{state.stage ?? "准备中…"}</div>
      <div className="max-w-[380px] text-xs leading-relaxed text-fg-3">思维导图会先出来，报告在后台生成。关掉这个窗口也会继续生成，完成后可以在历史记录里打开。</div>
    </div>
  );
}

/** 报告页：iframe 里显示与导出完全相同的 HTML。内容变化时刷新并保持滚动位置 */
function ReportFrame({ doc, record }: { doc: ReportDoc; record: HistoryRecord }) {
  const ref = useRef<HTMLIFrameElement>(null);
  const scroll = useRef(0);
  const [html, setHtml] = useState(() => renderReportHtml({ doc, entries: record.entries, speakerNames: record.speakerNames }));
  useEffect(() => {
    const t = setTimeout(() => {
      try {
        scroll.current = ref.current?.contentWindow?.scrollY ?? 0;
      } catch {
        scroll.current = 0;
      }
      setHtml(renderReportHtml({ doc, entries: record.entries, speakerNames: record.speakerNames }));
    }, 300);
    return () => clearTimeout(t);
  }, [doc, record]);
  return (
    <iframe
      ref={ref}
      title="报告"
      className="h-full w-full border-0"
      srcDoc={html}
      onLoad={() => {
        try {
          ref.current?.contentWindow?.scrollTo(0, scroll.current);
        } catch {
          /* 忽略 */
        }
      }}
    />
  );
}

/** 模型从内容里推测出的说话人名字：确认后改名（报告、原文里一起生效） */
function NameHints({ report, record, names, onChanged }: { report: ReportDoc; record: HistoryRecord; names: Map<string, string>; onChanged: (r: HistoryRecord) => void }) {
  const [dismissed, setDismissed] = useState<string[]>([]);
  const hints = (report.nameHints ?? []).filter((h) => {
    const sp = report.speakers?.find((s) => s.token === h.speaker);
    return sp && !dismissed.includes(h.speaker) && !record.speakerNames?.[sp.key] && names.get(h.speaker) !== h.name;
  });
  if (!hints.length) return null;
  const h = hints[0];
  const sp = report.speakers!.find((s) => s.token === h.speaker)!;
  const accept = async () => {
    const r = await api.renameHistorySpeaker(record.id, sp.key, h.name).catch(() => null);
    if (r) onChanged(r);
  };
  return (
    <div className="flex items-center gap-3 border-b border-line bg-accent-soft px-5 py-2 text-[13px]">
      <span className="min-w-0 flex-1 truncate text-fg">
        「{names.get(h.speaker) ?? h.speaker}」可能是 <b>{h.name}</b>
        <span className="ml-2 text-fg-3">{h.reason.replace(/\{\{\s*(S\d+)\s*\}\}/g, (_, t: string) => names.get(t) ?? t)}</span>
      </span>
      <Button size="sm" variant="primary" onClick={() => void accept()}>
        是，改名
      </Button>
      <Button size="sm" variant="ghost" onClick={() => setDismissed([...dismissed, h.speaker])}>
        不是
      </Button>
    </div>
  );
}
