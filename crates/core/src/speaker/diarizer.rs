//! 一路音频的说话人区分：窗口声纹边听边归类，每积累约 30 秒新语音统一重新归类一次（修正之前的标签）；
//! 结束后再统一归类一次。一句话是谁说的，由它时间范围内的窗口投票决定。

use std::collections::{HashMap, HashSet};

use super::Window;
use super::cluster::{Centroid, MAX_SPECTRAL, OnlineClusterer, Utterance, cluster_offline, dot, normalize, renumber, weight};

/// 窗口数达到它（约 45 秒语音）才开始进行中的统一归类；之前片段太少，估计人数不可靠
const LIVE_MIN_WINDOWS: usize = 60;
/// 每新增这么多窗口（约 30 秒语音）统一归类一次
const LIVE_EVERY: usize = 40;

#[derive(Debug, Clone, Copy)]
pub struct DiarizerConfig {
    /// 刚开始（还没统一归类过）时：窗口与已知说话人的相似度达到它算同一人
    pub join: f32,
    /// 片段很少时用层次聚类：两类的平均相似度达到它就合并
    pub threshold: f32,
}

impl Default for DiarizerConfig {
    fn default() -> Self {
        Self { join: 0.5, threshold: 0.4 } // 用 3D-Speaker 的 2 人 / 7 人示例录音调出来的（见 docs/SUMMARY.md 第 11 节）
    }
}

struct Win {
    start_ms: u64,
    end_ms: u64,
    emb: Vec<f32>,
    seg: u64,
    /// 所在这段话的有效语音时长（短于 1 秒的整段都不可靠）
    speech_ms: u32,
    /// 进行中的标签（统一归类后会被修正）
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
    /// 保存时的标签
    pub online: usize,
    pub emb: Vec<f32>,
}

pub struct ChannelDiarizer {
    cfg: DiarizerConfig,
    online: OnlineClusterer,
    wins: Vec<Win>,
    prev: Option<usize>,
    segs: HashSet<u64>,
    /// 上次统一归类之后新增的窗口数
    since_recluster: usize,
    /// 进行中统一归类过（之后的编号尽量保持不变）
    reclustered: bool,
    /// 上一次统一归类分出的人数（这次人数估计不明确时沿用）
    live_count: Option<usize>,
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

/// 新的归类结果对应到原来的编号：重叠（窗口数）最多的配成一对，原来的人保持原编号（起过的名字跟着人走）；
/// 新出现的人用没被占用的最小编号。返回每个窗口的编号
fn stable_ids(new: &[usize], old: &[usize]) -> Vec<usize> {
    let mut overlap: HashMap<(usize, usize), usize> = HashMap::new();
    for (&a, &b) in new.iter().zip(old) {
        *overlap.entry((a, b)).or_default() += 1;
    }
    let mut pairs: Vec<((usize, usize), usize)> = overlap.into_iter().collect();
    pairs.sort_by(|x, y| y.1.cmp(&x.1).then(x.0.1.cmp(&y.0.1)).then(x.0.0.cmp(&y.0.0)));
    let k = new.iter().max().map_or(0, |m| m + 1);
    let mut map: Vec<Option<usize>> = vec![None; k];
    let mut used: HashSet<usize> = HashSet::new();
    for ((a, b), _) in pairs {
        if map[a].is_none() && !used.contains(&b) {
            map[a] = Some(b);
            used.insert(b);
        }
    }
    for slot in map.iter_mut() {
        if slot.is_none() {
            let id = (0..).find(|x| !used.contains(x)).unwrap();
            *slot = Some(id);
            used.insert(id);
        }
    }
    new.iter().map(|&a| map[a].unwrap()).collect()
}

impl ChannelDiarizer {
    pub fn new(cfg: DiarizerConfig) -> Self {
        Self {
            cfg,
            online: OnlineClusterer::new(cfg.join),
            wins: Vec::new(),
            prev: None,
            segs: HashSet::new(),
            since_recluster: 0,
            reclustered: false,
            live_count: None,
            finalized: false,
        }
    }

    /// 从保存的窗口恢复（用于历史记录重新归类）
    pub fn from_saved(cfg: DiarizerConfig, windows: Vec<SavedWindow>) -> Self {
        let mut d = Self::new(cfg);
        for w in windows {
            d.segs.insert(w.seg);
            d.wins.push(Win { start_ms: w.start_ms, end_ms: w.end_ms, emb: w.emb, seg: w.seg, speech_ms: w.speech_ms, online: w.online, fin: None });
        }
        d
    }

    /// 加入一段语音（一次 VAD 断句）的窗口声纹，按时间顺序调用。speech_ms：这段的有效语音时长。
    /// 返回 true 表示刚刚统一重新归类过，之前句子的标签可能变了
    pub fn push_segment(&mut self, seg: u64, windows: Vec<Window>, speech_ms: u32) -> bool {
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
        self.since_recluster += windows.len();
        self.wins.extend(windows.into_iter().zip(labels).map(|(w, online)| Win { start_ms: w.start_ms, end_ms: w.end_ms, emb: w.emb, seg, speech_ms, online, fin: None }));
        if self.wins.len() >= LIVE_MIN_WINDOWS && self.since_recluster >= LIVE_EVERY {
            self.recluster_live();
            return true;
        }
        false
    }

    /// 进行中统一重新归类：第一次按出现顺序编号，之后尽量保持原来的编号；再用新的结果继续边听边归类
    fn recluster_live(&mut self) {
        let labels = self.cluster_all(None, self.live_count);
        self.live_count = labels.iter().max().map(|m| m + 1);
        let old: Vec<usize> = self.wins.iter().map(|w| w.online).collect();
        let ids = if self.reclustered { stable_ids(&labels, &old) } else { labels };
        let mut speakers: Vec<Option<Centroid>> = Vec::new();
        for (w, id) in self.wins.iter_mut().zip(ids) {
            w.online = id;
            if speakers.len() <= id {
                speakers.resize(id + 1, None);
            }
            let wt = weight(((w.end_ms - w.start_ms) as u32).min(w.speech_ms));
            match speakers[id].as_mut() {
                Some(c) => c.add(&w.emb, wt),
                None => speakers[id] = Some(Centroid::new(&w.emb, wt)),
            }
        }
        self.prev = self.wins.last().map(|w| w.online);
        self.online.reset(speakers);
        self.since_recluster = 0;
        self.reclustered = true;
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
        self.wins.iter().map(|w| self.label_of(w)).collect::<HashSet<_>>().len()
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

    /// 所有窗口统一归类，返回每个窗口的标签（按首次出现编号，每段话内抹平过）
    fn cluster_all(&self, num_speakers: Option<usize>, prior: Option<usize>) -> Vec<usize> {
        if self.wins.is_empty() {
            return Vec::new();
        }
        // 窗口不多时每个窗口单独参与聚类（最准）；很多时（长会议）先把同一段话里连续、
        // 标签相同且彼此很像的窗口合并成一组（平均声纹），控制计算量
        let merge = self.wins.len() > MAX_SPECTRAL;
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
        let labels = cluster_offline(&items, self.cfg.threshold, num_speakers, prior);
        let mut out = vec![0usize; self.wins.len()];
        for ((a, b, ..), l) in groups.iter().zip(labels) {
            out[*a..*b].iter_mut().for_each(|x| *x = l);
        }
        // 每段话内再抹平一次
        let mut s = 0;
        while s < self.wins.len() {
            let mut e = s + 1;
            while e < self.wins.len() && self.wins[e].seg == self.wins[s].seg {
                e += 1;
            }
            smooth(&mut out[s..e]);
            s = e;
        }
        renumber(&out)
    }

    /// 结束后统一重新归类。num_speakers：已知人数时指定。
    /// keep_ids：编号尽量和进行中的保持一致（进行中起的名字跟着人走）；否则按首次出现重新编号
    pub fn finalize(&mut self, num_speakers: Option<usize>, keep_ids: bool) {
        let labels = self.cluster_all(num_speakers, None);
        let labels = if keep_ids && !labels.is_empty() {
            let old: Vec<usize> = self.wins.iter().map(|w| w.online).collect();
            stable_ids(&labels, &old)
        } else {
            labels
        };
        for (w, l) in self.wins.iter_mut().zip(labels) {
            w.fin = Some(l);
        }
        self.finalized = true;
    }

    /// 所有窗口（保存到历史记录，以后可以指定人数重新归类）。标签是目前的结果
    pub fn saved(&self) -> Vec<SavedWindow> {
        self.wins
            .iter()
            .map(|w| SavedWindow { seg: w.seg, start_ms: w.start_ms, end_ms: w.end_ms, speech_ms: w.speech_ms, online: self.label_of(w), emb: w.emb.clone() })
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
        d.finalize(None, true);
        assert_eq!(d.label(0, 2500), Some(0));
        assert_eq!(d.label(3000, 5200), Some(1));
        assert_eq!(d.label(8000, 10000), Some(0));
        assert_eq!(d.label(20_000, 21_000), None);
    }

    #[test]
    fn stable_ids_keep_old_numbers() {
        // 原来分成 0、1、2、3（3 是误判出来的），新结果把 3 并进了 0，又发现一个新人
        let old = vec![0, 0, 3, 1, 1, 2, 2, 2];
        let new = vec![0, 0, 0, 1, 1, 2, 2, 3];
        assert_eq!(stable_ids(&new, &old), vec![0, 0, 0, 1, 1, 2, 2, 3]);
        // 新结果的编号顺序和原来不同：仍对应到原来的编号
        let new = vec![2, 2, 2, 0, 0, 1, 1, 1];
        assert_eq!(stable_ids(&new, &old), vec![0, 0, 0, 1, 1, 2, 2, 2]);
    }

    #[test]
    fn live_recluster_settles_on_real_count() {
        // 两个人轮流说；同一人的声纹随时间慢慢变化并带随机扰动（模拟会议室里离麦克风远近、语气的变化）
        let mut seed = 7u64;
        let mut rand = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as f32 / (1u64 << 31) as f32) - 0.5
        };
        let mut d = ChannelDiarizer::new(DiarizerConfig::default());
        let mut t = 0;
        let mut reclustered = false;
        for seg in 0..60u64 {
            let base = (seg % 2) as usize;
            let drift = (seg / 2) as f32 * 0.04;
            let ws: Vec<Window> = (0..4)
                .map(|i| {
                    let mut emb: Vec<f32> = (0..32).map(|_| rand() * 0.25).collect();
                    emb[base] += 1.0;
                    emb[base + 16] += drift;
                    normalize(&mut emb);
                    Window { start_ms: t + i * 750, end_ms: t + i * 750 + 1500, emb }
                })
                .collect();
            t += 6000;
            reclustered |= d.push_segment(seg, ws, 3750);
        }
        assert!(reclustered);
        assert_eq!(d.speaker_count(), 2);
        assert_eq!(d.label(0, 3000), Some(0));
        d.finalize(None, true);
        assert_eq!(d.speaker_count(), 2);
        assert_eq!(d.label(0, 3000), Some(0));
        assert_eq!(d.label(6000, 9000), Some(1));
    }
}
