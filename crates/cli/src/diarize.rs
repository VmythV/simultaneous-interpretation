//! 说话人区分的技术验证：声纹相似度、整段录音模拟实时归类并与 RTTM 标准答案对比

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use tingyi_core::speaker::SpeakerEmbedder;
use tingyi_core::speaker::cluster::dot;
use tingyi_core::speaker::Window;
use tingyi_core::speaker::diarizer::{ChannelDiarizer, DiarizerConfig};
use tingyi_core::speaker::hub::SpeakerData;
use tingyi_core::speaker::fbank::Fbank;
use tingyi_core::vad::{Segmenter, VadConfig, VadEvent};
use tingyi_core::wav;

pub fn embed_files(model: &Path, files: &[PathBuf]) -> Result<()> {
    let mut emb = SpeakerEmbedder::load(model)?;
    let mut list = Vec::new();
    for f in files {
        let samples = wav::read(f)?;
        let t = Instant::now();
        let e = emb.embed(&samples)?.context("音频太短")?;
        println!("{}：{:.1} 秒，声纹耗时 {:.1}ms", f.display(), samples.len() as f32 / 16000.0, t.elapsed().as_secs_f64() * 1000.0);
        list.push(e);
    }
    if let Some(first) = files.first() {
        let (n, feats) = Fbank::new().compute(&wav::read(first)?);
        println!("fbank：{n} 帧；第 0 帧前 6 维 {:?}；第 10 帧 40..44 维 {:?}", &feats[..6], &feats[10 * 80 + 40..10 * 80 + 44]);
    }
    for i in 0..list.len() {
        for j in i + 1..list.len() {
            println!("相似度 {} ↔ {}：{:.4}", i + 1, j + 1, dot(&list[i], &list[j]));
        }
    }
    Ok(())
}

/// RTTM：每行 SPEAKER <文件> <通道> <开始> <时长> <NA> <NA> <说话人> ...
fn read_rttm(path: &Path) -> Result<Vec<(f64, f64, String)>> {
    let text = std::fs::read_to_string(path)?;
    Ok(text
        .lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split_whitespace().collect();
            (p.len() >= 8 && p[0] == "SPEAKER").then(|| {
                let start: f64 = p[3].parse().unwrap_or(0.0);
                let dur: f64 = p[4].parse().unwrap_or(0.0);
                (start, start + dur, p[7].to_string())
            })
        })
        .collect())
}

/// 一段时间里重叠最多的标准答案说话人
fn truth_of(rttm: &[(f64, f64, String)], s: f64, e: f64) -> Option<String> {
    let mut acc: HashMap<&str, f64> = HashMap::new();
    for (a, b, spk) in rttm {
        let o = e.min(*b) - s.max(*a);
        if o > 0.0 {
            *acc.entry(spk).or_default() += o;
        }
    }
    acc.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|(k, _)| k.to_string())
}

/// 预测标签到标准答案的最佳对应（按重叠时长贪心），返回按时长加权的准确率
fn accuracy(segs: &[(f64, f64)], pred: &[usize], truth: &[Option<String>]) -> f64 {
    let mut overlap: HashMap<(usize, String), f64> = HashMap::new();
    let mut total = 0.0;
    for ((s, e), (p, t)) in segs.iter().zip(pred.iter().zip(truth)) {
        if let Some(t) = t {
            *overlap.entry((*p, t.clone())).or_default() += e - s;
            total += e - s;
        }
    }
    let mut pairs: Vec<((usize, String), f64)> = overlap.into_iter().collect();
    pairs.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (mut used_p, mut used_t) = (Vec::new(), Vec::new());
    let mut correct = 0.0;
    for ((p, t), d) in pairs {
        if used_p.contains(&p) || used_t.contains(&t) {
            continue;
        }
        used_p.push(p);
        used_t.push(t);
        correct += d;
    }
    if total > 0.0 { correct / total } else { 0.0 }
}

pub fn diarize_file(model: &Path, file: &Path, rttm: Option<&Path>, join: f32, threshold: f32, speakers: Option<usize>, silence_ms: u32) -> Result<()> {
    let samples = wav::read(file)?;
    let mut seg = Segmenter::new(VadConfig { min_silence_ms: silence_ms, ..Default::default() })?;
    let mut events = Vec::new();
    for chunk in samples.chunks(1600) {
        events.extend(seg.push(chunk)?);
    }
    events.extend(seg.flush());

    let mut emb = SpeakerEmbedder::load(model)?;
    let mut diar = ChannelDiarizer::new(DiarizerConfig { join, threshold });
    let mut segs: Vec<(u64, u64)> = Vec::new();
    let mut embed_ms = 0.0;
    let mut n_windows = 0;
    for ev in events {
        if let VadEvent::SpeechEnd { at_ms, segment, speech_ms, .. } = ev {
            let start = at_ms.saturating_sub(segment.len() as u64 * 1000 / 16000);
            let t = Instant::now();
            let windows = emb.embed_windows(&segment, start)?;
            embed_ms += t.elapsed().as_secs_f64() * 1000.0;
            n_windows += windows.len();
            segs.push((start, at_ms));
            diar.push_segment(segs.len() as u64, windows, speech_ms);
        }
    }
    // 每段话的窗口标签（实时）
    let show = |d: &ChannelDiarizer, s: u64, e: u64| -> String {
        (s..e).step_by(750).map(|t| d.label(t, t + 750).map_or('·', |l| char::from_digit((l + 1) as u32 % 36, 36).unwrap())).collect()
    };
    let online_rows: Vec<String> = segs.iter().map(|(s, e)| show(&diar, *s, *e)).collect();
    let n_on = diar.speaker_count();
    let t = Instant::now();
    let mut fin = ChannelDiarizer::new(DiarizerConfig { join, threshold });
    std::mem::swap(&mut fin, &mut diar);
    fin.finalize(speakers, false);
    let cluster_ms = t.elapsed().as_secs_f64() * 1000.0;
    let rttm = rttm.map(read_rttm).transpose()?;
    println!("  时间段             实时（每格 0.75 秒）  /  会后");
    for (i, (s, e)) in segs.iter().enumerate() {
        let truth: String = match &rttm {
            Some(r) => (*s..*e).step_by(750).map(|t| truth_of(r, t as f64 / 1000.0, (t + 750) as f64 / 1000.0).and_then(|x| x.chars().last()).unwrap_or('·')).collect(),
            None => String::new(),
        };
        println!("  {:>6.1}s–{:>6.1}s  {}  /  {}   答案 {}", *s as f64 / 1000.0, *e as f64 / 1000.0, online_rows[i], show(&fin, *s, *e), truth);
    }
    let speech_s: f64 = segs.iter().map(|(s, e)| (e - s) as f64 / 1000.0).sum();
    println!(
        "{} 段、{} 个窗口；实时 {} 人，会后 {} 人；声纹共 {:.0}ms（每秒语音 {:.1}ms）；会后归类 {:.1}ms",
        segs.len(),
        n_windows,
        n_on,
        fin.speaker_count(),
        embed_ms,
        embed_ms / speech_s.max(0.001),
        cluster_ms
    );
    if let Some(r) = &rttm {
        // 0.25 秒一格，与标准答案对比（只看有人说话且只有一个人说话的格子）
        let (mut cells, mut on, mut off, mut truth) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let end = segs.last().map_or(0, |x| x.1);
        let mut t = 0;
        while t < end {
            let (a, b) = (t as f64 / 1000.0, (t + 250) as f64 / 1000.0);
            let active: Vec<&String> = r.iter().filter(|(s, e, _)| *s < b && *e > a).map(|x| &x.2).collect();
            if active.len() == 1
                && let (Some(lo), Some(lf)) = (diar_label_online(&online_rows, &segs, t), fin.label(t, t + 250))
            {
                cells.push((a, b));
                on.push(lo);
                off.push(lf);
                truth.push(Some(active[0].clone()));
            }
            t += 250;
        }
        let n_truth = r.iter().map(|x| &x.2).collect::<std::collections::HashSet<_>>().len();
        println!(
            "标准答案 {} 人；按时长计准确率：实时 {:.1}%，会后 {:.1}%（覆盖 {:.0} 秒）",
            n_truth,
            accuracy(&cells, &on, &truth) * 100.0,
            accuracy(&cells, &off, &truth) * 100.0,
            cells.len() as f64 * 0.25
        );
    }
    Ok(())
}

/// 从实时标签的显示行里取出某一时刻的标签（实时结果在会后归类前已经记下）
fn diar_label_online(rows: &[String], segs: &[(u64, u64)], t: u64) -> Option<usize> {
    let i = segs.iter().position(|(s, e)| t >= *s && t < *e)?;
    let c = rows[i].chars().nth(((t - segs[i].0) / 750) as usize)?;
    c.to_digit(36).map(|d| d as usize - 1)
}

/// 用历史记录保存的声纹（.voices，不含录音）重新归类：模拟进行中的归类过程（每次统一归类后的人数），
/// 再统一归类，打印每个人的句数。用来在真实会议数据上检查效果
pub fn relabel_voices(file: &Path, speakers: Option<usize>, record: Option<&Path>, out: Option<&Path>) -> Result<()> {
    let data = SpeakerData::read(file)?;
    for (channel, wins) in data.windows() {
        let mut d = ChannelDiarizer::new(DiarizerConfig::default());
        let t = Instant::now();
        let mut i = 0;
        let mut timeline = Vec::new();
        while i < wins.len() {
            let seg = wins[i].seg;
            let mut j = i;
            let mut ws = Vec::new();
            while j < wins.len() && wins[j].seg == seg {
                ws.push(Window { start_ms: wins[j].start_ms, end_ms: wins[j].end_ms, emb: wins[j].emb.clone() });
                j += 1;
            }
            if d.push_segment(seg, ws, wins[i].speech_ms) {
                timeline.push(format!("{}:{:02} {}人", wins[j - 1].end_ms / 60_000, wins[j - 1].end_ms / 1000 % 60, d.speaker_count()));
            }
            i = j;
        }
        let live_ms = t.elapsed().as_secs_f64() * 1000.0;
        println!("[{}] {} 个窗口；进行中统一归类 {} 次，共 {:.0}ms", channel.label(), wins.len(), timeline.len(), live_ms);
        println!("  进行中人数变化：{}", timeline.join(" → "));
        let t = Instant::now();
        d.finalize(speakers, true);
        println!("  结束后：{} 人（{:.0}ms）", d.speaker_count(), t.elapsed().as_secs_f64() * 1000.0);
    }
    let labels = data.relabel(speakers);
    let mut by: std::collections::BTreeMap<(String, u32), usize> = Default::default();
    for (c, _, s) in &labels {
        *by.entry((c.label().to_string(), *s)).or_default() += 1;
    }
    println!("历史记录「重新区分」：{} 人", by.len());
    for ((c, s), n) in by {
        println!("  [{c}] 说话人 {}：{n} 句", s + 1);
    }
    // 把新的说话人写进记录的副本（之后可以用 summarize 生成报告）
    if let (Some(record), Some(out)) = (record, out) {
        let mut rec: serde_json::Value = serde_json::from_slice(&std::fs::read(record)?)?;
        let map: HashMap<u64, u32> = labels.iter().map(|(_, u, s)| (*u, *s)).collect();
        if let Some(entries) = rec["entries"].as_array_mut() {
            for e in entries {
                if let Some(s) = e["id"].as_u64().and_then(|id| map.get(&id)) {
                    e["speaker"] = (*s).into();
                }
            }
        }
        rec["speakerNames"] = serde_json::json!({});
        std::fs::write(out, serde_json::to_vec_pretty(&rec)?)?;
        println!("已写入 {}", out.display());
    }
    Ok(())
}
