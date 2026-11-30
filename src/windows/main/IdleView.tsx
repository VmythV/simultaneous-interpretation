// 未开始时的主界面：一眼看懂用途 + 三步用法 + 这次做什么、听什么 + 开始按钮
import { Fragment } from "react";
import { Button, LangSelect, MODE_HINT, ModePicker, SOURCE_HINT, SourcePicker } from "../../components/ui";
import { IconChevron, Logo } from "../../components/icons";
import { formatHotkey, type Mode } from "../../lib/ipc";
import { AppPicker } from "../../components/AppPicker";
import { langLabel, shownLang, useSettings, withShownLang } from "../../store/settings";
import { startListening } from "../../store/session";

const RESULT: Record<Mode, string> = {
  translate: "实时看原文和译文",
  summary: "边听边看要点，结束后看报告",
  both: "看译文和要点，结束后看报告",
  transcribe: "实时看文字",
};

export function IdleView() {
  const settings = useSettings((s) => s.settings)!;
  const presets = useSettings((s) => s.presets)!;
  const update = useSettings((s) => s.update);
  const mode = settings.mode;
  const steps = ["选好做什么、听什么", "点「开始」", RESULT[mode]];
  const lang = langLabel(mode);

  return (
    <div className="flex min-h-0 flex-1 flex-col items-center justify-center overflow-y-auto px-8 pb-14">
      <Logo size={60} />
      <h1 className="mt-5 text-[23px] font-semibold tracking-tight text-fg">实时语音转文字 · 翻译 · 总结</h1>
      <p className="mt-2 text-[14px] text-fg-2">{MODE_HINT[mode]}</p>

      <ol className="mt-7 flex items-center gap-2.5 text-[13px] text-fg-2">
        {steps.map((s, i) => (
          <Fragment key={i}>
            {i > 0 && <IconChevron size={13} className="text-fg-3" />}
            <li className="flex items-center gap-1.5">
              <span className="inline-flex h-5 w-5 items-center justify-center rounded-full bg-surface-2 text-[11px] font-semibold text-fg-2">{i + 1}</span>
              {s}
            </li>
          </Fragment>
        ))}
      </ol>

      {/* 三列：标签 | 控件 | 空白。两侧等宽，控件列正好在窗口中线上，和上下居中的内容对齐 */}
      <div className="mt-9 grid w-full grid-cols-[1fr_auto_1fr] items-center gap-x-4 gap-y-3.5">
        <span className="col-start-1 text-right text-[14px] text-fg-2">做什么</span>
        <div className="col-start-2 flex">
          <ModePicker size="lg" value={mode} onChange={(m) => update((s) => ({ ...s, mode: m }))} />
        </div>
        <span className="col-start-1 text-right text-[14px] text-fg-2">听</span>
        <div className="col-start-2 flex">
          <SourcePicker size="lg" value={settings.source} onChange={(source) => update((s) => ({ ...s, source }))} />
        </div>
        {settings.source !== "mic" && (
          <>
            <span className="col-start-1 text-right text-[14px] text-fg-2">来自</span>
            <div className="col-start-2 flex">
              <AppPicker />
            </div>
          </>
        )}
        {lang && (
          <>
            <span className="col-start-1 text-right text-[14px] text-fg-2">{lang}</span>
            <LangSelect value={shownLang(settings)} onChange={(v) => update((s) => withShownLang(s, v))} languages={presets.languages} className="col-start-2 w-full" />
          </>
        )}
      </div>
      <p className="mt-3 max-w-[420px] text-center text-xs leading-relaxed text-fg-3">{SOURCE_HINT[settings.source]}</p>

      <Button variant="primary" size="lg" className="mt-8 w-52" onClick={() => void startListening()}>
        <span className="h-2.5 w-2.5 rounded-full bg-white" />
        开始
      </Button>
      <p className="mt-3 text-xs text-fg-3">
        快捷键 ⌘ + Enter 开始 / 停止
        {settings.hotkeys.toggle && `；在其他软件里按 ${formatHotkey(settings.hotkeys.toggle)}`}
      </p>
    </div>
  );
}
