// 通用设置：听什么、译成什么、断句参数
import { useEffect, useState } from "react";
import { api, type InputDevice, type Presets, type Settings } from "../lib/ipc";
import { Button, Collapsible, Field, LangSelect, SOURCE_HINT, Select, Slider, SourcePicker, Switch } from "../components/ui";
import { withTarget } from "../store/settings";
import { AppPicker } from "../components/AppPicker";

/** 听什么 + 译成什么（向导第 3 步、设置页"通用"共用） */
export function BasicsForm({ draft, onChange, presets }: { draft: Settings; onChange: (s: Settings) => void; presets: Presets }) {
  return (
    <div className="flex flex-col gap-6">
      <Field label="默认听" hint={SOURCE_HINT[draft.source]}>
        <div>
          <SourcePicker value={draft.source} onChange={(source) => onChange({ ...draft, source })} />
        </div>
      </Field>
      {draft.source !== "mic" && (
        <Field label="电脑声音来自" hint="只听某个软件（比如腾讯会议、浏览器）时，其他软件的提示音、音乐不会被识别">
          <div>
            <AppPicker />
          </div>
        </Field>
      )}
      <Field label="译成">
        <LangSelect value={draft.targetLang} onChange={(targetLang) => onChange(withTarget(draft, targetLang))} languages={presets.languages} className="w-56" />
      </Field>
      <Field label="原文已经是这个语言时，译成" hint="例如目标是中文：听到英文译成中文，听到中文就译成这里选的语言">
        <LangSelect
          value={draft.fallbackLang}
          onChange={(fallbackLang) => onChange({ ...draft, fallbackLang })}
          languages={presets.languages.filter((l) => l.code !== draft.targetLang)}
          className="w-56"
        />
      </Field>
    </div>
  );
}

export function GeneralForm({ draft, onChange, presets }: { draft: Settings; onChange: (s: Settings) => void; presets: Presets }) {
  const [devices, setDevices] = useState<InputDevice[]>([]);
  useEffect(() => {
    api.listInputDevices().then(setDevices).catch(() => setDevices([]));
  }, []);

  return (
    <div className="flex flex-col gap-6">
      <BasicsForm draft={draft} onChange={onChange} presets={presets} />

      <Field label="麦克风">
        <Select
          className="w-72"
          value={draft.micDevice}
          onChange={(micDevice) => onChange({ ...draft, micDevice })}
          options={[{ value: "", label: "系统默认" }, ...devices.map((d) => ({ value: d.id, label: d.name }))]}
        />
      </Field>

      <Switch checked={draft.autoStart} onChange={(autoStart) => onChange({ ...draft, autoStart })} label="打开软件后自动开始" hint="省去每次点「开始」" />

      <Switch
        checked={draft.echoCancel}
        onChange={(echoCancel) => onChange({ ...draft, echoCancel })}
        label="会议模式回声消除"
        hint="会议模式下用 macOS 自带的回声消除采集麦克风，外放时对方的声音不会被当成你说的。注意：开启后系统会把其他软件的音量压低约 8 分贝（macOS 的固定行为，无法关闭），并且固定使用系统默认麦克风。戴耳机时可以关掉"
      />

      <Switch
        checked={draft.speakers.enabled}
        onChange={(enabled) => onChange({ ...draft, speakers: { enabled } })}
        label="区分不同说话人"
        hint="用本机的声纹模型判断每句话是谁说的，不联网、不额外收费。会议模式下区分「对方」里的不同的人；只听麦克风或电脑声音时区分所有人。点说话人标签可以改名"
      />

      <div className="flex flex-col gap-3">
        <Switch
          checked={draft.history.save}
          onChange={(save) => onChange({ ...draft, history: { save } })}
          label="保存历史记录"
          hint="每次从开始到停止的内容保存在本机，可以随时查看和导出"
        />
        <div className="flex gap-2">
          <Button size="sm" onClick={() => void api.openHistory()}>
            打开历史记录
          </Button>
          <ClearHistoryButton />
        </div>
      </div>

      <Collapsible>
        <Field label="断句停顿时长" hint="停顿超过这个时长就算一句话说完。越短出字越快，但可能把一句话切成两半。">
          <Slider value={draft.silenceMs} onChange={(silenceMs) => onChange({ ...draft, silenceMs })} min={300} max={1000} step={50} format={(v) => `${v} 毫秒`} />
        </Field>
        <Field label="单句最长时长" hint="一直说不停顿时，到这个时长会强制断句">
          <Slider value={draft.maxSegmentSec} onChange={(maxSegmentSec) => onChange({ ...draft, maxSegmentSec })} min={5} max={30} step={1} format={(v) => `${v} 秒`} />
        </Field>
        <Field label="人声检测灵敏度" hint="环境嘈杂、经常误识别时调高；小声说话识别不到时调低">
          <Slider
            value={draft.vadThreshold}
            onChange={(vadThreshold) => onChange({ ...draft, vadThreshold })}
            min={0.3}
            max={0.8}
            step={0.05}
            format={(v) => (v < 0.45 ? "灵敏" : v > 0.6 ? "抗噪" : "标准")}
          />
        </Field>
      </Collapsible>
    </div>
  );
}

function ClearHistoryButton() {
  const [confirm, setConfirm] = useState(false);
  const [done, setDone] = useState(false);
  useEffect(() => {
    if (!confirm) return;
    const t = setTimeout(() => setConfirm(false), 3000);
    return () => clearTimeout(t);
  }, [confirm]);
  const onClick = async () => {
    if (!confirm) return setConfirm(true);
    await api.clearHistory();
    setConfirm(false);
    setDone(true);
    setTimeout(() => setDone(false), 2000);
  };
  return (
    <Button size="sm" variant="ghost" onClick={() => void onClick()} className={confirm ? "text-danger" : undefined}>
      {done ? "已清空" : confirm ? "再点一次，清空全部历史" : "清空全部历史"}
    </Button>
  );
}
