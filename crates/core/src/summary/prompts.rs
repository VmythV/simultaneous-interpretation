//! 提示词。所有任务共用同一个系统提示词，共享的内容（基本信息、片段笔记）放在用户消息最前面，
//! 任务要求放在最后——并行的几个请求前缀相同，服务端的上下文缓存可以命中。

use super::transcript::clock;
use super::types::{ChunkNote, Point, Scene};

pub const SYSTEM: &str = "你是一名资深的会议记录与内容分析专家，擅长把语音识别得到的口语原文整理成准确、结构清晰的纪要。\
原文来自实时语音识别，可能有同音错字、断句不准，请结合上下文理解，纠正明显的识别错误；不确定的人名、专有名词保持原样。\
原文里的语气词（嗯、啊、呃、哦）、口头禅（就是、那个、然后、对吧、的话、你知道吗）、重复、口误、说了一半的话和寒暄都不是内容：\
整理时直接略过，不要写进要点、关键词、待办或引用，也不要总结某人的说话习惯。\
只依据原文内容，不编造原文没有的信息、数字和结论。";

/// 报告语言的名称
pub fn language_name(code: &str) -> &'static str {
    match code {
        "en" => "英文",
        "ja" => "日文",
        "ko" => "韩文",
        "fr" => "法文",
        "de" => "德文",
        "es" => "西班牙文",
        "ru" => "俄文",
        _ => "中文",
    }
}

/// 所有任务共用的基本信息
pub struct Context<'a> {
    pub scene: Option<Scene>,
    pub date: &'a str,
    pub duration_ms: u64,
    pub legend: &'a str,
    pub has_speakers: bool,
    pub language: &'a str,
    pub extra: &'a str,
}

impl Context<'_> {
    pub fn header(&self) -> String {
        let scene = self.scene.map(|s| s.label().to_string()).unwrap_or_else(|| "未指定（请根据内容判断）".into());
        let mut s = format!(
            "## 基本信息\n- 类型：{scene}\n- 开始时间：{}\n- 时长：约 {} 分钟\n- 说话人：{}\n",
            self.date,
            (self.duration_ms / 60_000).max(1),
            self.legend
        );
        if !self.extra.trim().is_empty() {
            s.push_str(&format!("- 用户的额外要求：{}\n", self.extra.trim()));
        }
        s
    }

    /// 写作规则（放在每个任务要求的末尾）
    pub fn rules(&self) -> String {
        let mut r = format!("\n输出规则：\n- 除原话引用外，所有内容用{}书写。\n- 时间一律写成原文里的格式，如 \"12:03\"。\n", language_name(self.language));
        if self.has_speakers {
            r.push_str("- 提到说话人时一律写成 {{S2}} 这样的代号（两层花括号），不要写成「对方」「说话人 2」或自己猜的名字。\n");
        }
        r.push_str("- 只输出要求的内容，不要解释。\n");
        r
    }
}

fn points_text(points: &[Point], depth: usize, out: &mut String) {
    for p in points {
        let at = p.at.map(|a| format!("（{}）", clock(a))).unwrap_or_default();
        out.push_str(&format!("{}- {}{at}\n", "  ".repeat(depth), p.text));
        points_text(&p.children, depth + 1, out);
    }
}

/// 片段笔记排成紧凑的文字（比 JSON 省 token）
pub fn notes_text(notes: &[ChunkNote]) -> String {
    let mut s = String::from("## 片段笔记（按时间顺序）\n");
    for n in notes {
        s.push_str(&format!("\n### 片段 {}（{}–{}）：{}\n", n.index + 1, clock(n.start_ms), clock(n.end_ms), n.title));
        points_text(&n.points, 0, &mut s);
        let at = |a: Option<u64>| a.map(|a| format!("（{}）", clock(a))).unwrap_or_default();
        for d in &n.decisions {
            s.push_str(&format!("- 决定：{}{}\n", d.text, at(d.at)));
        }
        for t in &n.todos {
            let mut extra = Vec::new();
            if let Some(o) = &t.owner {
                extra.push(format!("负责人 {o}"));
            }
            if let Some(d) = &t.due {
                extra.push(format!("截止 {d}"));
            }
            let extra = if extra.is_empty() { String::new() } else { format!("［{}］", extra.join("，")) };
            s.push_str(&format!("- 待办：{}{extra}{}\n", t.task, at(t.at)));
        }
        for x in &n.numbers {
            s.push_str(&format!("- 数据：{} = {}{}{}\n", x.label, x.value, x.note.as_ref().map(|n| format!("（{n}）")).unwrap_or_default(), at(x.at)));
        }
        for q in &n.questions {
            s.push_str(&format!("- 未解决：{}{}\n", q.text, at(q.at)));
        }
        for r in &n.risks {
            s.push_str(&format!("- 风险（{:?}）：{}{}\n", r.level, r.text, at(r.at)));
        }
        for q in &n.quotes {
            s.push_str(&format!("- 原话：{}「{}」{}\n", q.speaker.as_deref().map(|t| format!("{t} ")).unwrap_or_default(), q.text, at(q.at)));
        }
    }
    s
}

pub fn note_task(ctx: &Context, range: (u64, u64), transcript: &str) -> String {
    format!(
        "{}\n## 原文（{}–{}）\n{transcript}\n\n## 任务\n整理上面这一段原文，输出 JSON：\n\
{{\n  \"title\": \"这一段在讨论什么（10–20 字）\",\n  \"points\": [{{\"text\": \"要点，完整的一句话，保留关键数字、人名和结论\", \"at\": \"12:03\", \"children\": [{{\"text\": \"细节\", \"at\": \"12:30\"}}]}}],\n  \"decisions\": [{{\"text\": \"已经明确做出的决定\", \"at\": \"12:03\"}}],\n  \"todos\": [{{\"task\": \"谁要做什么\", \"owner\": \"负责人，没有就省略\", \"due\": \"原文提到的截止时间，没有就省略\", \"at\": \"12:03\"}}],\n  \"numbers\": [{{\"value\": \"1.9 秒\", \"label\": \"冷启动时间\", \"note\": \"补充说明，可省略\", \"at\": \"12:03\"}}],\n  \"quotes\": [{{\"text\": \"值得引用的原话，保留原意，但整理成通顺的书面句子（去掉嗯、呃、那个、就是、然后之类的语气词和口头禅，以及重复和口误）\", \"speaker\": \"S2\", \"at\": \"12:03\"}}],\n  \"questions\": [{{\"text\": \"提出了但没有解决的问题\", \"at\": \"12:03\"}}],\n  \"risks\": [{{\"text\": \"提到的风险或隐患\", \"level\": \"high/medium/low\", \"at\": \"12:03\"}}],\n  \"names\": [{{\"speaker\": \"S2\", \"name\": \"Tom\", \"reason\": \"有人称呼他 Tom\"}}]\n}}\n\
要求：points 3–8 条，最多两级，每条不超过 60 字；todos、numbers 各不超过 6 条；quotes 0–2 条，只选有信息量的完整表态（观点、判断、决定），不选零碎的半句话，没有就给空数组；names 只在原文明确能看出某位说话人的名字时填写；没有的内容给空数组。{}",
        ctx.header(),
        clock(range.0),
        clock(range.1),
        ctx.rules()
    )
}

pub fn mindmap_task(ctx: &Context, notes: &str, count: usize) -> String {
    format!(
        "{}\n{notes}\n## 任务\n根据上面的片段笔记生成思维导图大纲（Markdown）：\n\
- 第一行 `# 中心主题`：概括整场内容的标题（不超过 20 字）。\n\
- 按时间顺序把整场分成 {} 个连续的部分，每部分是一个二级标题，标题后用方括号标出它覆盖的片段编号，例如 `## 性能与稳定性 [2-4]`。全部 {count} 个片段都要被覆盖，各部分不重叠。\n\
- 每个部分下用 `-` 列出 2–6 个要点，可以再缩进两个空格列出细节；每个节点不超过 18 个字，保留关键数字。\n\
- 只输出大纲本身。{}",
        ctx.header(),
        if count <= 2 { "1–2".to_string() } else { format!("3–{}", count.clamp(3, 8)) },
        ctx.rules()
    )
}

pub fn overview_task(ctx: &Context, notes: &str) -> String {
    format!(
        "{}\n{notes}\n## 任务\n写出整场内容的总览，输出 JSON：\n\
{{\n  \"title\": \"报告标题，具体、能看出主题（不超过 24 字）\",\n  \"scene\": \"meeting / lecture / interview / other（会议 / 讲座或课程 / 访谈 / 其他）\",\n  \"summary\": \"一段话总结：2–4 句，先说最重要的结论，可以用 **加粗** 标出关键结论\",\n  \"highlights\": [{{\"title\": \"核心结论（不超过 16 字）\", \"detail\": \"一两句说明，带上关键数字\"}}],\n  \"numbers\": [{{\"value\": \"1.9 秒\", \"label\": \"指标名称\", \"note\": \"对比或说明，可省略\", \"at\": \"12:03\"}}],\n  \"keywords\": [{{\"word\": \"关键词\", \"weight\": 5}}],\n  \"names\": [{{\"speaker\": \"S2\", \"name\": \"Tom\", \"reason\": \"判断依据\"}}]\n}}\n\
要求：highlights 3–6 条；numbers 只挑最关键的 0–8 个；keywords 6–12 个，是内容的主题词，不要语气词、口头禅或泛泛的词，weight 为 1–5 的重要程度；names 只在能明确看出某位说话人的名字时填写。{}",
        ctx.header(),
        ctx.rules()
    )
}

pub fn actions_task(ctx: &Context, notes: &str) -> String {
    format!(
        "{}\n{notes}\n## 任务\n汇总整场的决定、待解决的问题、风险和待办事项，输出 JSON：\n\
{{\n  \"decisions\": [{{\"text\": \"已经做出的决定\", \"at\": \"12:03\"}}],\n  \"questions\": [{{\"text\": \"还没有解决的问题\", \"at\": \"12:03\"}}],\n  \"risks\": [{{\"text\": \"风险\", \"level\": \"high/medium/low\", \"at\": \"12:03\"}}],\n  \"todos\": [{{\"task\": \"要做的事（动词开头，具体）\", \"note\": \"补充说明，可省略\", \"owner\": \"负责人\", \"due\": \"截止时间\", \"priority\": \"high/medium/low\", \"at\": \"12:03\"}}]\n}}\n\
要求：\n- 合并各片段里重复或相近的条目，保留最完整的说法和最早的时间。\n- 只保留重要的：decisions 不超过 12 条，questions、risks 各不超过 8 条，todos 不超过 15 条；每条一句话，不超过 50 字。\n- 负责人用说话人代号或原文提到的名字，不知道就省略。\n- 截止时间按开始时间换算成具体日期并保留原说法，例如「12月1日（周二）」；原文没提就省略。\n- 优先级按紧迫程度和影响判断。\n- 没有的内容给空数组。{}",
        ctx.header(),
        ctx.rules()
    )
}

pub fn chapter_task(ctx: &Context, outline: &str, title: &str, range: (u64, u64), material: &str, is_notes: bool) -> String {
    let kind = if is_notes { "这一部分的片段笔记（原文太长，用笔记代替）" } else { "这一部分的原文" };
    format!(
        "{}\n## 全场大纲（供参考，保持一致）\n{outline}\n\n## 本部分：{title}（{}–{}）\n### {kind}\n{material}\n\n## 任务\n详细整理「{title}」这一部分，输出 JSON：\n\
{{\n  \"paragraphs\": [\"2–3 段叙述：讨论了什么、各方观点、结论和原因；可以用 **加粗** 标出关键结论\"],\n  \"points\": [{{\"text\": \"要点\", \"at\": \"12:03\", \"children\": [{{\"text\": \"细节\", \"at\": \"12:30\"}}]}}],\n  \"quotes\": [{{\"text\": \"有代表性的原话，保留原意，但整理成通顺的书面句子（去掉嗯、呃、那个、就是、然后之类的语气词和口头禅，以及重复和口误）\", \"translation\": \"原话不是报告语言时的译文，否则省略\", \"speaker\": \"S2\", \"at\": \"12:03\"}}],\n  \"table\": {{\"caption\": \"表格标题\", \"columns\": [\"列 1\", \"列 2\"], \"rows\": [[\"…\", \"…\"]]}},\n  \"callout\": {{\"kind\": \"note 或 warn\", \"title\": \"小结 / 注意\", \"text\": \"一两句话\"}}\n}}\n\
要求：paragraphs 每段不超过 160 字；points 3–8 条，最多两级，每条不超过 60 字；quotes 0–2 条，只选有信息量的完整表态，不选零碎的半句话；只有内容里有对比、清单、计划、多项指标等适合表格的信息时才给 table，否则省略；callout 用来点出这一部分最值得注意的一点，没有就省略。{}",
        ctx.header(),
        clock(range.0),
        clock(range.1),
        ctx.rules()
    )
}

pub fn live_outline_task(ctx: &Context, notes: &str, previous: &str) -> String {
    let prev = if previous.trim().is_empty() { "（还没有）".to_string() } else { previous.to_string() };
    format!(
        "{}\n{notes}\n## 目前的大纲\n{prev}\n\n## 任务\n这场内容还在进行中。根据片段笔记更新思维导图大纲（Markdown：第一行 `# 中心主题`，`##` 是分支，`-` 是要点，缩进两个空格表示下一级）：\n\
- 尽量保持已有结构，只增补或微调；分支 2–8 个；每个节点不超过 16 个字。\n- 只输出大纲本身。{}",
        ctx.header(),
        ctx.rules()
    )
}

/// 解析思维导图里的章节划分：`## 标题 [2-4]` → (标题, 片段编号从 0 开始)。去掉方括号后的大纲一并返回
pub fn parse_outline_chapters(md: &str) -> (String, Vec<(String, Vec<u32>)>) {
    let mut clean = String::new();
    let mut chapters = Vec::new();
    for line in md.lines() {
        let t = line.trim_start();
        if let Some(rest) = t.strip_prefix("## ") {
            let (title, ranges) = match rest.rfind('[') {
                Some(i) if rest.trim_end().ends_with(']') => (rest[..i].trim(), &rest[i + 1..rest.trim_end().len() - 1]),
                _ => (rest.trim(), ""),
            };
            let mut idx = Vec::new();
            for part in ranges.split([',', '，', '、']) {
                let nums: Vec<u32> = part.split(['-', '–', '~', '至']).filter_map(|x| x.trim().trim_start_matches("片段").trim().parse().ok()).collect();
                match nums.as_slice() {
                    [a] if *a > 0 => idx.push(a - 1),
                    [a, b] if *a > 0 && b >= a => idx.extend((a - 1)..*b),
                    _ => {}
                }
            }
            clean.push_str(&format!("## {title}\n"));
            chapters.push((title.to_string(), idx));
        } else {
            clean.push_str(line);
            clean.push('\n');
        }
    }
    (clean.trim().to_string(), chapters)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outline_ranges() {
        let md = "# 评审会\n## 开场 [1]\n- 目标\n## 性能 [2-4]\n- 冷启动\n## 收尾 [5, 6]\n## 没标";
        let (clean, ch) = parse_outline_chapters(md);
        assert!(clean.contains("## 性能\n- 冷启动"));
        assert!(!clean.contains('['));
        assert_eq!(ch[0], ("开场".to_string(), vec![0]));
        assert_eq!(ch[1].1, vec![1, 2, 3]);
        assert_eq!(ch[2].1, vec![4, 5]);
        assert!(ch[3].1.is_empty());
    }
}
