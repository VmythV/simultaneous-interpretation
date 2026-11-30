// 总结设置：实时总结、结束后生成报告、用哪个大模型、报告语言等
import { api, type LlmPreset, type Presets, type Settings, type SummarySettings } from "../lib/ipc";
import { ChoiceCards, Collapsible, ExternalLink, Field, KeyInput, Select, Slider, Switch, TestButton, TextArea, TextInput } from "../components/ui";

/** 按服务商自动选的模型（与 src-tauri/src/settings.rs 的 default_summary_models 一致） */
function autoModels(preset: string, fallback: string): [string, string] {
  if (preset === "aliyun") return ["qwen-plus", "qwen-flash"];
  if (preset === "deepseek") return ["deepseek-chat", "deepseek-chat"];
  if (preset === "openai") return ["gpt-4.1-mini", "gpt-4.1-mini"];
  return [fallback, fallback];
}

export function SummaryForm({ draft, onChange, presets }: { draft: Settings; onChange: (s: Settings) => void; presets: Presets }) {
  const s = draft.summary;
  const set = (patch: Partial<SummarySettings>) => onChange({ ...draft, summary: { ...s, ...patch } });
  const t = draft.translate;
  const preset = s.useTranslateLlm ? t.preset : s.preset;
  const presetInfo = presets.llm.find((p) => p.id === preset) ?? presets.llm[presets.llm.length - 1];
  const [autoReport, autoNote] = autoModels(preset, s.useTranslateLlm ? t.model : "");
  const translateName = presets.llm.find((p) => p.id === t.preset)?.name ?? t.preset;
  const choose = (p: LlmPreset) => set({ preset: p.id, baseUrl: p.baseUrl, model: "", noteModel: "" });
  const hasKey = s.useTranslateLlm ? !!(t.useSttKey && t.preset === draft.stt.preset ? draft.stt.apiKey : t.apiKey) : !!s.apiKey;
  const languages = presets.languages.find((l) => l.code === draft.targetLang)?.name ?? draft.targetLang;

  return (
    <div className="flex flex-col gap-6">
      {/* 两项至少开一项：都不要时在开始页选「翻译」或「只转文字」 */}
      <Switch
        checked={s.live}
        onChange={(live) => set(live || s.report ? { live } : { live, report: true })}
        label="进行中实时总结"
        hint={`每隔约 ${s.intervalMin} 分钟提炼一次，在主窗口右侧显示要点、待办和实时思维导图`}
      />
      <Switch
        checked={s.report}
        onChange={(report) => set(report || s.live ? { report } : { report, live: true })}
        label="结束后生成总结报告"
        hint="停止后先出思维导图，再在后台生成图文报告（最后附待办清单），可以导出 HTML。历史记录里也可以随时生成"
      />

      <div className="flex flex-col gap-6 border-t border-line pt-6">
        <Switch
          checked={s.useTranslateLlm}
          onChange={(useTranslateLlm) => set({ useTranslateLlm, model: "", noteModel: "" })}
          label="和翻译用同一个服务"
          hint={`使用翻译设置里的服务和 API Key（${translateName}），不用再填写`}
        />
        {!s.useTranslateLlm && (
          <>
            <Field label="服务商">
              <ChoiceCards items={presets.llm} value={s.preset} onChange={choose} />
            </Field>
            <Field label="API Key" hint={presetInfo.note || undefined}>
              <KeyInput value={s.apiKey} onChange={(apiKey) => set({ apiKey })} />
              {presetInfo.keyUrl && (
                <div>
                  <ExternalLink href={presetInfo.keyUrl}>去 {presetInfo.name} 获取 API Key</ExternalLink>
                </div>
              )}
            </Field>
            {presetInfo.id === "custom" && (
              <Field label="服务地址（Base URL）" hint="OpenAI 兼容地址，包含 /v1">
                <TextInput value={s.baseUrl} onChange={(v) => set({ baseUrl: v.trim() })} placeholder="https://…/v1" mono />
              </Field>
            )}
          </>
        )}
        <Field label="生成报告用的模型" hint="总结比翻译更看重理解和归纳，建议用能力强一些的模型。留空则自动选择">
          <TextInput value={s.model} onChange={(v) => set({ model: v.trim() })} placeholder={autoReport ? `自动：${autoReport}` : "模型名称"} list={presetInfo.models} mono />
        </Field>
        <TestButton run={() => api.testSummary(draft)} okLabel="连接成功" disabled={!hasKey} />
        <Field label="报告语言">
          <Select
            className="w-56"
            value={s.language}
            onChange={(language) => set({ language })}
            options={[{ value: "", label: `跟随「译成」（${languages}）` }, ...presets.languages.map((l) => ({ value: l.code, label: l.name }))]}
          />
        </Field>
      </div>

      <Collapsible>
        <Field label="实时总结间隔" hint="每攒够这么长的内容整理一次（在说话停顿或换人处切开）">
          <Slider value={s.intervalMin} onChange={(intervalMin) => set({ intervalMin })} min={3} max={10} step={1} format={(v) => `${v} 分钟`} />
        </Field>
        <Field label="报告类型" hint="决定报告的侧重点：会议侧重决定和待办，讲座课程侧重知识点，访谈侧重问答">
          <Select
            className="w-56"
            value={s.scene}
            onChange={(scene) => set({ scene })}
            options={[
              { value: "auto", label: "自动判断" },
              { value: "meeting", label: "会议" },
              { value: "lecture", label: "讲座 / 课程" },
              { value: "interview", label: "访谈" },
              { value: "other", label: "其他" },
            ]}
          />
        </Field>
        <Field label="整理片段用的模型" hint="边听边整理和实时总结用，速度优先。留空则自动选择">
          <TextInput value={s.noteModel} onChange={(v) => set({ noteModel: v.trim() })} placeholder={autoNote ? `自动：${autoNote}` : "模型名称"} list={presetInfo.models} mono />
        </Field>
        <Field label="同时请求数" hint="越多生成越快；服务商限流较严时调低">
          <Slider value={s.concurrency} onChange={(concurrency) => set({ concurrency })} min={1} max={10} step={1} format={(v) => `${v} 个`} />
        </Field>
        <Field label="内容太短时不生成" hint="短于这个时长的记录，结束后不自动生成报告（仍可以手动生成）">
          <Slider value={s.minMinutes} onChange={(minMinutes) => set({ minMinutes })} min={0} max={10} step={1} format={(v) => (v === 0 ? "都生成" : `${v} 分钟`)} />
        </Field>
        <Field label="额外要求" hint="会附加到每次总结的要求里，比如「重点关注技术细节」「人名用英文」">
          <TextArea value={s.extraPrompt} onChange={(extraPrompt) => set({ extraPrompt })} placeholder="可以不填" rows={3} />
        </Field>
      </Collapsible>
    </div>
  );
}
