// 样例报告数据（虚构的会议），用于确认报告样式和开发调试：npm run report:sample
import type { HistoryEntry } from "../lib/ipc";
import type { ReportDoc, ReportInput } from "./types";

const t = (m: number, s = 0) => (m * 60 + s) * 1000;

/** [分, 秒, 通道, 原文, 译文] */
const LINES: [number, number, "mic" | "system", string, string?][] = [
  [0, 5, "mic", "好，人都到齐了，我们开始。今天主要评审海外版 3.2 能不能按计划发布。"],
  [0, 31, "mic", "议程有三块：性能和稳定性、印尼市场的反馈、发布节奏和灰度方案，最后留十分钟过一下风险。"],
  [1, 12, "system", "好的，研发这边准备了压测和崩溃数据。"],
  [1, 40, "system", "Hi everyone, I'll share the feedback from Indonesia after the performance part.", "大家好，性能部分之后我来分享印尼那边的反馈。"],
  [3, 5, "mic", "先对齐一下目标：3.2 的核心是登录转化和稳定性，功能上不再加东西了。"],
  [4, 48, "system", "同意，功能已经冻结，现在只修 bug。"],
  [6, 20, "system", "先说启动速度，冷启动从 2.8 秒降到了 1.9 秒，主要是把首页的三个 SDK 改成了延迟加载。"],
  [7, 45, "mic", "1.9 秒是哪个机型上测的？"],
  [8, 2, "system", "中端机，Redmi Note 12，海外用户里占比最高的一档。"],
  [9, 30, "system", "崩溃率现在是 0.09%，比 3.1 的 0.18% 降了一半，但离我们定的 0.05% 还有距离。"],
  [11, 15, "system", "Top 5 的崩溃里有三个是 WebView 相关的，集中在 Android 9 以下。"],
  [12, 40, "mic", "这三个能在发布前修掉吗？"],
  [13, 2, "system", "两个有把握，另一个要等厂商的补丁，可能来不及。"],
  [15, 20, "mic", "那我们先定一个门槛：崩溃率不降到 0.1% 以下，就不进入 20% 灰度。"],
  [15, 48, "system", "可以，这个门槛合理。"],
  [17, 30, "system", "ANR 率是 0.21%，主要是冷启动时的磁盘读写，已经在优化。"],
  [19, 5, "mic", "压测数据呢？上次说峰值 QPS 要能扛到 3 倍。"],
  [19, 22, "system", "压测还没做完，我们周二之前把完整报告发出来，包括峰值 QPS 和内存曲线。"],
  [21, 40, "mic", "好，压测环境和生产的差异也要写清楚，不然数据没法参考。"],
  [23, 10, "system", "明白。"],
  [24, 40, "system", "The biggest complaint is the OTP SMS. On average it takes about 40 seconds to arrive.", "用户抱怨最多的是短信验证码，平均要 40 秒左右才能收到。"],
  [26, 5, "system", "Some users just give up. Our login conversion is only 3.1 percent on the OTP step.", "有些用户直接就放弃了，验证码这一步的登录转化率只有 3.1%。"],
  [27, 30, "mic", "3.1% 太低了，国内同一步大概是多少？"],
  [27, 52, "system", "国内这一步在 12% 左右。"],
  [29, 15, "system", "In Indonesia, almost everyone uses WhatsApp. We could send the OTP through WhatsApp as a backup.", "在印尼几乎人人都用 WhatsApp，我们可以把 WhatsApp 验证码作为备选通道。"],
  [31, 0, "mic", "这个方向我同意，先在印尼上 WhatsApp 验证码作为短信的备选，成本我来调研。"],
  [32, 40, "system", "技术上接入大概要一周，可以放在 3.2 里。"],
  [34, 50, "system", "Payment is the second issue. Users keep asking for GoPay and OVO.", "第二个问题是支付，用户一直在问能不能用 GoPay 和 OVO。"],
  [36, 10, "mic", "GoPay 这次还来不及，放 3.2 还是 3.3 我们会后再定。"],
  [38, 20, "system", "I'll put together the top 10 user feedback items and share them in the group.", "我会整理一份用户反馈 Top 10 发到群里。"],
  [39, 45, "mic", "好，最好带上每条的反馈量。"],
  [41, 30, "mic", "接下来定发布节奏。我的建议是 12 月 8 日开始灰度。"],
  [42, 50, "system", "灰度分四档：5%、20%、50%、100%，每档至少观察 48 小时。"],
  [44, 30, "mic", "每一档往下走的条件要写清楚，崩溃率、ANR、登录转化三个指标。"],
  [46, 10, "system", "回滚标准也要定，比如崩溃率超过 0.2% 立刻回滚。"],
  [47, 55, "mic", "对，回滚标准和进入下一档的条件放在同一份文档里。"],
  [50, 20, "system", "测试这边来写这份文档，周四之前给出来。"],
  [52, 5, "system", "有个问题，压测环境和生产差得比较多，灰度数据会不会更可信？"],
  [53, 30, "mic", "灰度数据当然更真实，但压测还是要做，这两个不冲突。"],
  [55, 40, "system", "如果一切顺利，12 月 15 日左右可以全量。"],
  [57, 10, "mic", "全量时间先不对外承诺，看灰度数据再定。"],
  [58, 50, "mic", "最后过一下风险。第一个是测试人力。"],
  [59, 40, "system", "回归测试至少要五个人天，现在只有两个人，可能会拖期。"],
  [61, 15, "mic", "我去协调，从国内项目借两个测试过来支援，下周一之前落实。"],
  [63, 5, "system", "Another thing: Indonesia's new data protection law. Our privacy policy needs a legal review.", "还有一点：印尼新的个人数据保护法生效了，我们的隐私政策需要法务审核。"],
  [64, 30, "mic", "这个必须在上线前搞定，我周三之前找法务确认。"],
  [66, 20, "system", "WhatsApp 验证码的供应商成本也还没评估，会不会超预算？"],
  [67, 40, "mic", "这个在我调研的范围里，周三一起给结论。"],
  [69, 30, "mic", "好，今天就到这里。会议纪要和待办我会发到群里。"],
  [70, 10, "system", "Thanks, talk to you next week.", "谢谢，下周见。"],
];

function entries(): HistoryEntry[] {
  return LINES.map(([m, s, channel, text, translation], i) => {
    const startMs = t(m, s);
    return { id: i + 1, channel, text, translation: translation ?? "", startMs, endMs: startMs + Math.max(1500, [...text].length * 220) };
  });
}

/** 每分钟字数：按话题给一个基准，再加一点确定性的起伏 */
function perMinute(): number[] {
  let seed = 7;
  const rand = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const base = (m: number) => (m < 6 ? 175 : m < 24 ? 240 : m < 41 ? 262 : m < 58 ? 228 : 196);
  return Array.from({ length: 72 }, (_, m) => {
    let v = base(m) + (rand() - 0.5) * 90;
    if (m === 26 || m === 27 || m === 29) v += 75; // 讨论登录转化时最热烈
    if (m === 23 || m === 40 || m === 58) v -= 85; // 话题切换处
    if (m === 0) v = 95;
    if (m === 71) v = 55;
    return Math.max(20, Math.round(v));
  });
}

export function sampleReport(): ReportInput {
  const startedAt = new Date(2026, 10, 27, 14, 0, 0).getTime();
  const durationMs = t(72);
  const pm = perMinute();
  const doc: ReportDoc = {
    version: 1,
    id: String(startedAt),
    meta: {
      title: "海外版 App 3.2 发布评审会",
      scene: "meeting",
      startedAt,
      durationMs,
      source: "both",
      language: "zh",
      model: "qwen-plus",
      generatedAt: startedAt + durationMs + 52_000,
    },
    stats: {
      chars: pm.reduce((a, b) => a + b, 0),
      sentences: 1036,
      speaking: [
        { token: "S1", ms: t(29) },
        { token: "S2", ms: t(38, 30) },
      ],
      perMinute: pm,
    },
    overview: {
      summary:
        "本次评审确认海外版 3.2 **按计划于 12 月 8 日开始灰度**，同时设了硬门槛：崩溃率降到 0.1% 以下才放量到 20%。印尼市场最大的问题是短信验证码到达慢（平均约 40 秒），验证码这一步的登录转化只有 3.1%，会上决定接入 WhatsApp 验证码作为备选。上线前还需要补齐压测报告、隐私政策法务审核和测试人力三件事。",
      highlights: [
        { title: "性能明显改善，稳定性仍差一步", detail: "冷启动 2.8 秒 → 1.9 秒，崩溃率 0.18% → 0.09%，但离 0.05% 的目标还有差距，剩余问题集中在 Android 9 以下的 WebView。" },
        { title: "灰度设硬门槛", detail: "崩溃率低于 0.1% 才进入 20% 灰度；每一档的放量条件和回滚标准写进同一份文档。" },
        { title: "登录转化是印尼最大痛点", detail: "验证码步骤转化率 3.1%，国内同一步约 12%，主要原因是短信平均 40 秒才能收到。" },
        { title: "WhatsApp 验证码进入 3.2", detail: "作为短信的备选通道，技术接入约一周；GoPay / OVO 支付放在哪个版本会后再定。" },
        { title: "12 月 8 日开始灰度", detail: "5% → 20% → 50% → 100%，每档至少观察 48 小时；全量时间暂不对外承诺。" },
        { title: "三项上线前置条件", detail: "压测报告（12 月 1 日）、隐私政策法务审核（12 月 2 日）、借调 2 名测试（11 月 30 日）。" },
      ],
      numbers: [
        { value: "1.9 秒", label: "冷启动时间", note: "3.1 为 2.8 秒，缩短 32%", at: t(6, 20) },
        { value: "0.09%", label: "崩溃率", note: "3.1 为 0.18%，目标 0.05%", at: t(9, 30) },
        { value: "3.1%", label: "印尼验证码步骤登录转化", note: "国内同一步约 12%", at: t(26, 5) },
        { value: "40 秒", label: "短信验证码平均到达时间", at: t(24, 40) },
        { value: "48 小时", label: "每档灰度最短观察时间", at: t(42, 50) },
        { value: "5 人天", label: "回归测试工作量", note: "目前只有 2 人", at: t(59, 40) },
      ],
      keywords: [
        { word: "灰度发布", weight: 5 },
        { word: "崩溃率", weight: 5 },
        { word: "WhatsApp 验证码", weight: 4 },
        { word: "登录转化", weight: 4 },
        { word: "回滚标准", weight: 3 },
        { word: "压测", weight: 3 },
        { word: "隐私政策", weight: 3 },
        { word: "测试人力", weight: 3 },
        { word: "冷启动", weight: 2 },
        { word: "WebView", weight: 2 },
        { word: "ANR", weight: 2 },
        { word: "GoPay / OVO", weight: 2 },
      ],
    },
    mindmap: `# 海外版 3.2 发布评审会
## 开场与目标
- 核心：登录转化 + 稳定性
- 功能冻结，只修 bug
## 性能与稳定性
- 冷启动 2.8s → 1.9s
  - 首页 3 个 SDK 延迟加载
- 崩溃率 0.18% → 0.09%
  - 目标 0.05%
  - 3 个 WebView 崩溃（Android 9 以下）
- ANR 0.21%，优化磁盘读写
- 压测报告 12/1 前发出
## 印尼市场反馈
- 短信验证码平均 40 秒
- 验证码步骤转化 3.1%
  - 国内约 12%
- WhatsApp 验证码作备选
  - 接入约一周
- GoPay / OVO 版本待定
## 发布节奏与灰度
- 12 月 8 日开始灰度
- 5% → 20% → 50% → 100%
  - 每档至少 48 小时
- 崩溃率 < 0.1% 才进 20%
- 崩溃率 > 0.2% 立即回滚
- 全量时间暂不承诺
## 风险与资源
- 测试人力不足
  - 借调 2 名测试
- 印尼数据保护法
  - 隐私政策需法务审核
- WhatsApp 供应商成本未评估`,
    speakers: [
      { token: "S1", key: "mic", label: "我" },
      { token: "S2", key: "system", label: "对方" },
    ],
    chapters: [
      {
        title: "开场与本次目标",
        startMs: 0,
        endMs: t(6, 10),
        paragraphs: [
          "本次会议评审海外版 3.2 能否按计划发布，议程分为性能与稳定性、印尼市场反馈、发布节奏与灰度方案三部分，最后留出时间讨论风险。双方先对齐了目标：3.2 的核心是**提升登录转化和稳定性**，功能已经冻结，发布前只修 bug。",
        ],
        points: [
          { text: "3.2 的核心目标是登录转化和稳定性，不再新增功能", at: t(3, 5) },
          { text: "研发准备了压测与崩溃数据；海外运营 Tom 负责分享印尼的用户反馈", at: t(1, 12) },
        ],
        quotes: [],
      },
      {
        title: "性能与稳定性",
        startMs: t(6, 10),
        endMs: t(24, 30),
        paragraphs: [
          "研发汇报了 3.2 的性能数据：冷启动和崩溃率都有明显改善，但崩溃率离 0.05% 的目标还有差距，剩下的问题集中在 Android 9 以下的 WebView。讨论后定下灰度门槛：**崩溃率降到 0.1% 以下才进入 20% 灰度**。",
          "压测还没有完成。双方约定，压测报告除了峰值 QPS 和内存曲线，还要写清楚压测环境与生产环境的差异，否则数据没法参考。",
        ],
        points: [
          { text: "冷启动 2.8 秒 → 1.9 秒（中端机 Redmi Note 12）", at: t(6, 20), children: [{ text: "主要手段：首页 3 个 SDK 改为延迟加载" }] },
          {
            text: "崩溃率 0.18% → 0.09%，目标 0.05%",
            at: t(9, 30),
            children: [
              { text: "Top 5 崩溃中有 3 个与 WebView 相关，集中在 Android 9 以下", at: t(11, 15) },
              { text: "其中 2 个有把握在发布前修复，1 个要等厂商补丁，可能来不及", at: t(13, 2) },
            ],
          },
          { text: "ANR 率 0.21%，主要来自冷启动时的磁盘读写，正在优化", at: t(17, 30) },
          { text: "压测要求峰值 QPS 能扛到 3 倍，完整报告 12 月 1 日（周二）前发出", at: t(19, 22) },
        ],
        table: {
          caption: "3.1 与 3.2 关键指标对比",
          columns: ["指标", "3.1", "3.2", "目标 / 门槛"],
          rows: [
            ["冷启动（中端机）", "2.8 秒", "1.9 秒", "—"],
            ["崩溃率", "0.18%", "0.09%", "目标 0.05%；低于 0.1% 才进 20% 灰度"],
            ["ANR 率", "—", "0.21%", "持续优化"],
          ],
        },
        quotes: [{ text: "那我们先定一个门槛：崩溃率不降到 0.1% 以下，就不进入 20% 灰度。", speaker: "S1", at: t(15, 20) }],
      },
      {
        title: "印尼市场反馈",
        startMs: t(24, 30),
        endMs: t(41, 20),
        paragraphs: [
          "Tom 分享了印尼用户的反馈。最突出的问题是**短信验证码到达太慢**（平均约 40 秒），不少用户在登录时直接放弃，验证码这一步的转化率只有 3.1%，远低于国内同一步的约 12%。",
          "考虑到 WhatsApp 在印尼几乎人人都在用，会上决定在 3.2 接入 WhatsApp 验证码，作为短信的备选通道，技术接入大约一周。用户呼声第二高的 GoPay / OVO 支付这次来不及，放在哪个版本会后再定。",
        ],
        points: [
          { text: "短信验证码平均约 40 秒才到达，部分用户直接放弃登录", at: t(24, 40) },
          { text: "验证码步骤登录转化 3.1%，国内同一步约 12%", at: t(26, 5) },
          {
            text: "WhatsApp 验证码作为备选通道进入 3.2",
            at: t(31, 0),
            children: [{ text: "技术接入约一周", at: t(32, 40) }, { text: "供应商和成本由我方调研" }],
          },
          { text: "用户希望支持 GoPay、OVO 支付，进入哪个版本待定", at: t(34, 50) },
        ],
        quotes: [
          {
            text: "In Indonesia, almost everyone uses WhatsApp. We could send the OTP through WhatsApp as a backup.",
            translation: "在印尼几乎人人都用 WhatsApp，我们可以把 WhatsApp 验证码作为备选通道。",
            speaker: "S2",
            at: t(29, 15),
          },
        ],
        callout: {
          kind: "note",
          title: "为什么优先做 WhatsApp 验证码",
          text: "登录是后续所有转化的入口。验证码这一步比国内低了约 9 个百分点，而 WhatsApp 通道接入只要一周左右，是投入最小、见效最快的改进。",
        },
      },
      {
        title: "发布节奏与灰度方案",
        startMs: t(41, 20),
        endMs: t(58, 40),
        paragraphs: [
          "会议确定 **12 月 8 日开始灰度**，分四档逐步放量，每档至少观察 48 小时。每一档放量的条件和回滚标准由测试写成文档，指标统一看崩溃率、ANR 和登录转化。",
          "研发提出压测环境和生产差别较大，灰度数据可能更可信；结论是两者不冲突，压测照做。顺利的话 12 月 15 日前后可以全量，但全量时间暂不对外承诺。",
        ],
        points: [
          {
            text: "灰度分四档：5% → 20% → 50% → 100%",
            at: t(42, 50),
            children: [{ text: "每档至少观察 48 小时" }, { text: "放量看三项指标：崩溃率、ANR、登录转化", at: t(44, 30) }],
          },
          { text: "回滚标准：崩溃率超过 0.2% 立即回滚", at: t(46, 10) },
          { text: "放量条件和回滚标准写进同一份文档，测试 12 月 3 日（周四）前给出", at: t(50, 20) },
          { text: "预计 12 月 15 日前后全量，暂不对外承诺", at: t(55, 40) },
        ],
        table: {
          caption: "灰度计划",
          columns: ["阶段", "放量比例", "最短观察", "进入下一档的条件"],
          rows: [
            ["第一档", "5%", "48 小时", "崩溃率低于 0.1%"],
            ["第二档", "20%", "48 小时", "崩溃率、ANR、登录转化稳定"],
            ["第三档", "50%", "48 小时", "三项指标稳定"],
            ["全量", "100%", "—", "预计 12 月 15 日前后"],
          ],
        },
        quotes: [{ text: "全量时间先不对外承诺，看灰度数据再定。", speaker: "S1", at: t(57, 10) }],
      },
      {
        title: "风险与资源安排",
        startMs: t(58, 40),
        endMs: t(72),
        paragraphs: [
          "最后梳理了上线前的三项风险：测试人力不足、印尼个人数据保护法带来的合规要求，以及 WhatsApp 验证码供应商成本尚未评估。前两项会直接影响发布时间，都已明确负责人和完成时间。",
        ],
        points: [
          { text: "回归测试至少 5 人天，目前只有 2 人", at: t(59, 40), children: [{ text: "从国内项目借调 2 名测试支援，11 月 30 日（周一）前落实", at: t(61, 15) }] },
          { text: "印尼个人数据保护法已生效，隐私政策需法务审核后才能上线", at: t(63, 5), children: [{ text: "12 月 2 日（周三）前与法务确认", at: t(64, 30) }] },
          { text: "WhatsApp 验证码供应商成本与方案调研一起，12 月 2 日给结论", at: t(67, 40) },
        ],
        quotes: [],
        callout: {
          kind: "warn",
          title: "上线前置条件",
          text: "压测报告（12 月 1 日）、隐私政策法务审核（12 月 2 日）、测试人力到位（11 月 30 日），任何一项延误，12 月 8 日的灰度都可能顺延。",
        },
      },
    ],
    actions: {
      decisions: [
        { text: "3.2 功能冻结，发布前只修 bug", at: t(3, 5) },
        { text: "崩溃率降到 0.1% 以下才进入 20% 灰度", at: t(15, 20) },
        { text: "在印尼接入 WhatsApp 验证码，作为短信验证码的备选通道，随 3.2 发布", at: t(31, 0) },
        { text: "12 月 8 日开始灰度：5% → 20% → 50% → 100%，每档至少观察 48 小时", at: t(41, 30) },
        { text: "全量时间暂不对外承诺，以灰度数据为准", at: t(57, 10) },
      ],
      questions: [
        { text: "GoPay / OVO 支付放进 3.2 还是 3.3？会后再定", at: t(36, 10) },
        { text: "有一个 WebView 崩溃依赖厂商补丁，发布前修不掉的话是否接受？", at: t(13, 2) },
        { text: "压测环境和生产差异较大，压测结论能参考到什么程度？", at: t(52, 5) },
      ],
      risks: [
        { text: "测试人力不足：回归至少 5 人天，目前只有 2 人，可能拖期", level: "high", at: t(59, 40) },
        { text: "印尼个人数据保护法生效，隐私政策未经法务审核不能上线", level: "high", at: t(63, 5) },
        { text: "崩溃率离 0.05% 的目标仍有差距，Android 9 以下的 WebView 问题集中", level: "medium", at: t(11, 15) },
        { text: "WhatsApp 验证码供应商成本未评估，可能超预算", level: "low", at: t(66, 20) },
      ],
      todos: [
        { task: "输出完整压测报告", note: "包含峰值 QPS、内存曲线，并写清压测环境与生产环境的差异", owner: "对方 · 研发", due: "12月1日（周二）", priority: "high", at: t(19, 22) },
        { task: "修复 WebView 相关崩溃，崩溃率降到 0.1% 以下", note: "3 个问题中有 1 个依赖厂商补丁", owner: "对方 · 研发", due: "12月8日灰度前", priority: "high", at: t(13, 2) },
        { task: "协调借调 2 名测试支援回归测试", owner: "我", due: "11月30日（周一）", priority: "high", at: t(61, 15) },
        { task: "与法务确认印尼隐私政策", note: "依据印尼个人数据保护法", owner: "我", due: "12月2日（周三）", priority: "high", at: t(64, 30) },
        { task: "调研 WhatsApp 验证码方案和供应商成本", owner: "我", due: "12月2日（周三）", priority: "medium", at: t(31, 0) },
        { task: "编写灰度放量条件与回滚标准文档", note: "指标：崩溃率、ANR、登录转化；崩溃率超过 0.2% 立即回滚", owner: "对方 · 测试", due: "12月3日（周四）", priority: "medium", at: t(50, 20) },
        { task: "整理印尼用户反馈 Top 10 发到群里", note: "附上每条的反馈量", owner: "对方 · Tom", priority: "low", at: t(38, 20) },
      ],
    },
  };
  return { doc, entries: entries() };
}
