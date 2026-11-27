//! 一路音频的说话人区分：窗口声纹边听边归类；结束后统一重新归类；
//! 一句话是谁说的，由它时间范围内的窗口投票决定。

use std::collections::HashSet;

use super::Window;
use super::cluster::{OnlineClusterer, Utterance, cluster_offline, dot, normalize};

/// 窗口数不超过它时，每个窗口单独参与会后聚类（约 25 分钟的语音）
const DIRECT_MAX: usize = 2000;

#[derive(Debug, Clone, Copy)]
pub struct DiarizerConfig {
    /// 实时：窗口与已知说话人的相似度达到它算同一人
    pub join: f32,
    /// 会后：两类的平均相似度达到它就合并
    pub threshold: f32,
}

impl Default for DiarizerConfig {
    fn default() -> Self {
        Self { join: 0.5, threshold: 0.4 }  // 用 3D-Speaker 的 2 人 / 7 人示例录音调出来的（见 docs/SUMMARY.md 第 11 节）
    }
}

struct Win {
    start_ms: u64,
    end_ms: u64,
    emb: Vec<f32>,
    seg: u64,
    /// 所在这段话的有效语音时长（短于 1 秒的整段都不可靠）
    speech_ms: u32,
    online: usize,
    fin: Option<usize>,
}

/// 保存 / 恢复用的窗口信息
#[derive(Debug, Clone)]
pub struct SavedWindow {
    pub seg: u64,
    pub start_ms: u64,
    pub end_ms: u64,
    pub speech_ms: u32,
    pub online: usize,
    pub emb: Vec<f32>,
}

pub struct ChannelDiarizer {
    cfg: DiarizerConfig,
    online: OnlineClusterer,
    wins: Vec<Win>,
    prev: Option<usize>,
    segs: HashSet<u64>,
    finalized: bool,
}

/// 同一段话里夹在两个相同标签中间的单个窗口，多半是误判，抹平
fn smooth(labels: &mut [usize]) {
    for i in 1..labels.len().saturating_sub(1) {
        if labels[i - 1] == labels[i + 1] && labels[i] != labels[i - 1] {
            labels[i] = labels[i - 1];
        }
    }
}

impl ChannelDiarizer {
    pub fn new(cfg: DiarizerConfig) -> Self {
        Self { cfg, online: OnlineClusterer::new(cfg.join), wins: Vec::new(), prev: None, segs: HashSet::new(), finalized: false }
    }

    /// 从保存的窗口恢复（用于历史记录指定人数重新归类）
    pub fn from_saved(cfg: DiarizerConfig, windows: Vec<SavedWindow>) -> Self {
        let mut d = Self::new(cfg);
        for w in windows {
            d.segs.insert(w.seg);
            d.wins.push(Win { start_ms: w.start_ms, end_ms: w.end_ms, emb: w.emb, seg: w.seg, speech_ms: w.speech_ms, online: w.online, fin: None });
        }
        d
    }

    /// 加入一段语音（一次 VAD 断句）的窗口声纹，按时间顺序调用。speech_ms：这段的有效语音时长
    pub fn push_segment(&mut self, seg: u64, windows: Vec<Window>, speech_ms: u32) {
        self.segs.insert(seg);
        let mut labels: Vec<usize> = windows
            .iter()
            .map(|w| {
                let ms = ((w.end_ms - w.start_ms) as u32).min(speech_ms);
                let l = self.online.assign(&w.emb, ms, self.prev);
                self.prev = Some(l);
                l
            })
            .collect();
        smooth(&mut labels);
        if let Some(&last) = labels.last() {
            self.prev = Some(last);
        }
        self.wins.extend(windows.into_iter().zip(labels).map(|(w, online)| Win { start_ms: w.start_ms, end_ms: w.end_ms, emb: w.emb, seg, speech_ms, online, fin: None }));
    }

    /// 这段语音的声纹是否已经算完
    pub fn has_segment(&self, seg: u64) -> bool {
        self.segs.contains(&seg)
    }

    pub fn is_finalized(&self) -> bool {
        self.finalized
    }

    /// 目前分出了几个人
    pub fn speaker_count(&self) -> usize {
        let it = self.wins.iter().map(|w| if self.finalized { w.fin.unwrap_or(w.online) } else { w.online });
        it.max().map_or(0, |m| m + 1)
    }

    /// 一段时间（一句话）的说话人：重叠窗口按重叠时长投票；没有重叠时取 2 秒内最近的窗口
    pub fn label(&self, start_ms: u64, end_ms: u64) -> Option<usize> {
        let end_ms = end_ms.max(start_ms + 1);
        let mut votes: Vec<u64> = Vec::new();
        let lo = self.wins.partition_point(|w| w.end_ms <= start_ms);
        for w in self.wins[lo..].iter().take_while(|w| w.start_ms < end_ms) {
            let o = end_ms.min(w.end_ms).saturating_sub(start_ms.max(w.start_ms));
            let l = self.label_of(w);
            if votes.len() <= l {
                votes.resize(l + 1, 0);
            }
            votes[l] += o;
        }
        if let Some((l, _)) = votes.iter().enumerate().filter(|(_, v)| **v > 0).max_by_key(|(_, v)| **v) {
            return Some(l);
        }
        let mid = (start_ms + end_ms) / 2;
        self.wins
            .iter()
            .map(|w| (w, ((w.start_ms + w.end_ms) / 2).abs_diff(mid)))
            .filter(|(_, d)| *d <= 2000)
            .min_by_key(|(_, d)| *d)
            .map(|(w, _)| self.label_of(w))
    }

    fn label_of(&self, w: &Win) -> usize {
        if self.finalized { w.fin.unwrap_or(w.online) } else { w.online }
    }

    /// 结束后统一重新归类。num_speakers：已知人数时指定
    pub fn finalize(&mut self, num_speakers: Option<usize>) {
        if self.wins.is_empty() {
            self.finalized = true;
            return;
        }
        // 窗口不多时每个窗口单独参与聚类（最准）；很多时（长会议）先把同一段话里连续、
        // 实时标签相同且彼此很像的窗口合并成一组（平均声纹），控制计算量
        let merge = self.wins.len() > DIRECT_MAX;
        let mut groups: Vec<(usize, usize, Vec<f32>, u32)> = Vec::new(); // (起, 止, 声纹, 时长)
        let mut i = 0;
        while i < self.wins.len() {
            let mut j = i + 1;
            while merge
                && j < self.wins.len()
                && j - i < 8
                && self.wins[j].seg == self.wins[i].seg
                && self.wins[j].online == self.wins[i].online
                && dot(&self.wins[j].emb, &self.wins[j - 1].emb) >= 0.6
            {
                j += 1;
            }
            let mut emb = vec![0f32; self.wins[i].emb.len()];
            for w in &self.wins[i..j] {
                emb.iter_mut().zip(&w.emb).for_each(|(a, b)| *a += b);
            }
            normalize(&mut emb);
            let ms = ((self.wins[j - 1].end_ms - self.wins[i].start_ms) as u32).min(self.wins[i].speech_ms);
            groups.push((i, j, emb, ms));
            i = j;
        }
        let items: Vec<Utterance> = groups.iter().map(|(a, b, e, ms)| Utterance { emb: e, speech_ms: *ms, count: b - a }).collect();
        let labels = cluster_offline(&items, self.cfg.threshold, num_speakers);
        for ((a, b, ..), l) in groups.iter().zip(labels) {
            for w in &mut self.wins[*a..*b] {
                w.fin = Some(l);
            }
        }
        // 每段话内再抹平一次
        let mut s = 0;
        while s < self.wins.len() {
            let mut e = s + 1;
            while e < self.wins.len() && self.wins[e].seg == self.wins[s].seg {
                e += 1;
            }
            let mut ls: Vec<usize> = self.wins[s..e].iter().map(|w| w.fin.unwrap_or(0)).collect();
            smooth(&mut ls);
            for (w, l) in self.wins[s..e].iter_mut().zip(ls) {
                w.fin = Some(l);
            }
            s = e;
        }
        self.finalized = true;
    }

    /// 所有窗口（保存到历史记录，以后可以指定人数重新归类）
    pub fn saved(&self) -> Vec<SavedWindow> {
        self.wins
            .iter()
            .map(|w| SavedWindow { seg: w.seg, start_ms: w.start_ms, end_ms: w.end_ms, speech_ms: w.speech_ms, online: w.online, emb: w.emb.clone() })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn win(start: u64, dir: usize) -> Window {
        let mut emb = vec![0.05f32; 16];
        emb[dir] = 1.0;
        normalize(&mut emb);
        Window { start_ms: start, end_ms: start + 1500, emb }
    }

    #[test]
    fn labels_sentences_by_window_votes() {
        let mut d = ChannelDiarizer::new(DiarizerConfig::default());
        // 一段话里 A 说了约 3 秒后 B 接着说
        d.push_segment(1, vec![win(0, 0), win(750, 0), win(1500, 0), win(2250, 1), win(3000, 1), win(3750, 1)], 5000);
        assert_eq!(d.label(0, 2500), Some(0));
        assert_eq!(d.label(3000, 5200), Some(1));
        assert_eq!(d.speaker_count(), 2);
        d.push_segment(2, vec![win(8000, 0), win(8750, 0)], 2000);
        assert_eq!(d.label(8000, 10000), Some(0));
        d.finalize(None);
        assert_eq!(d.label(0, 2500), Some(0));
        assert_eq!(d.label(3000, 5200), Some(1));
        assert_eq!(d.label(8000, 10000), Some(0));
        assert_eq!(d.label(20_000, 21_000), None);
    }
}
