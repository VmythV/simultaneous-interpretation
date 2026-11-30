//! 说话人归类：边说边归类（在线）+ 统一重新归类（谱聚类，进行中定期做、结束后再做一次）。
//! 声纹向量都已归一化，相似度就是点积（余弦相似度）。
//!
//! 统一重新归类最初用固定阈值的层次聚类：会议室一个麦克风录多人时，同一个人的片段之间相似度
//! 经常低于阈值，3 个人被分成 35 个。现在用谱聚类（与 3D-Speaker 官方的说话人分离流程相同）：
//! 每个片段只和最像的少数几个片段相连，由图的特征值间隔估计人数，不依赖固定阈值。

use nalgebra::DMatrix;

/// 有效语音短于它的句子，声纹不可靠：不新建说话人，也不参与统一归类
pub const RELIABLE_MS: u32 = 1000;

pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

pub fn normalize(v: &mut [f32]) {
    let n = dot(v, v).sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
}

/// 一个说话人的声纹中心
#[derive(Debug, Clone)]
pub struct Centroid {
    sum: Vec<f32>,
    unit: Vec<f32>,
}

impl Centroid {
    pub fn new(emb: &[f32], w: f32) -> Self {
        let sum: Vec<f32> = emb.iter().map(|x| x * w).collect();
        let mut unit = sum.clone();
        normalize(&mut unit);
        Self { sum, unit }
    }
    pub fn add(&mut self, emb: &[f32], w: f32) {
        self.sum.iter_mut().zip(emb).for_each(|(s, x)| *s += x * w);
        self.unit.copy_from_slice(&self.sum);
        normalize(&mut self.unit);
    }
    pub fn unit(&self) -> &[f32] {
        &self.unit
    }
}

/// 句子越长声纹越可靠，权重按时长增长，最多算 6 秒
pub fn weight(speech_ms: u32) -> f32 {
    (speech_ms.min(6000) as f32 / 1000.0).max(0.5)
}

/// 在线归类：每来一个窗口，归到最像的已知说话人。
/// 刚开始（grow）时不像任何人就新建一个；统一归类过之后（reset）只归到已知的人，新出现的人由下一次统一归类发现。
pub struct OnlineClusterer {
    /// 与已知说话人的相似度达到它就算同一个人
    join: f32,
    /// 下标就是说话人编号；None 是已经不存在的编号（被合并掉了）
    speakers: Vec<Option<Centroid>>,
    grow: bool,
}

impl OnlineClusterer {
    pub fn new(join: f32) -> Self {
        Self { join, speakers: Vec::new(), grow: true }
    }

    /// 目前有几个人
    pub fn len(&self) -> usize {
        self.speakers.iter().flatten().count()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// 换成统一归类得到的说话人（下标是编号），之后不再自己新建说话人
    pub fn reset(&mut self, speakers: Vec<Option<Centroid>>) {
        self.speakers = speakers;
        self.grow = false;
    }

    /// 返回说话人编号。prev：同一路上一句的说话人（短句拿不准时沿用）
    pub fn assign(&mut self, emb: &[f32], speech_ms: u32, prev: Option<usize>) -> usize {
        let best = self
            .speakers
            .iter()
            .enumerate()
            .filter_map(|(i, c)| c.as_ref().map(|c| (i, dot(emb, &c.unit))))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((best, sim)) = best else {
            self.speakers.push(Some(Centroid::new(emb, weight(speech_ms))));
            return self.speakers.len() - 1;
        };
        if speech_ms < RELIABLE_MS {
            return if sim >= self.join * 0.6 { best } else { prev.unwrap_or(best) };
        }
        if sim >= self.join || !self.grow {
            if let Some(c) = self.speakers[best].as_mut() {
                c.add(emb, weight(speech_ms));
            }
            best
        } else {
            self.speakers.push(Some(Centroid::new(emb, weight(speech_ms))));
            self.speakers.len() - 1
        }
    }
}

/// 统一归类的输入：按时间顺序的一段语音（一个窗口，或连续几个窗口合并后的平均声纹）
pub struct Utterance<'a> {
    pub emb: &'a [f32],
    pub speech_ms: u32,
    /// 代表几个窗口
    pub count: usize,
}

/// 参与谱聚类的上限：特征分解是 O(n³)，1000 个约 0.4 秒。更多的按时间均匀抽样，其余按声纹归到最近的人
pub const MAX_SPECTRAL: usize = 1000;
/// 少于它时谱聚类估计人数不可靠，改用层次聚类
const MIN_SPECTRAL: usize = 20;
/// 谱聚类参数（3D-Speaker 的默认值）：每个片段只保留与最像的 1.2%（至少 6 个）片段的连接
const PVAL: f32 = 0.012;
const MIN_PNUM: usize = 6;
const MAX_SPEAKERS: usize = 15;
/// 少于这么多窗口（约 3 秒）的类当作噪声，并入最近的类
const MIN_CLUSTER_WINDOWS: usize = 4;
/// 两类中心的相似度达到它就合并
const MERGE_COS: f32 = 0.8;
/// 最大的特征值间隔至少是第二大的这么多倍，人数估计才算明确。进行中片段还少时间隔往往差不多大，
/// 估计会在 3、7、2、5 之间跳；不明确时沿用上一次的人数
const CONFIDENT_GAP: f64 = 1.5;

/// 统一归类：谱聚类（片段太少时用层次聚类，阈值 threshold）；给了 num_speakers 时分成恰好这么多类。
/// prior：进行中上一次分出的人数，这次估计不明确时沿用。
/// 返回每句的说话人编号，按首次出现的顺序从 0 编号。
pub fn cluster_offline(utts: &[Utterance], threshold: f32, num_speakers: Option<usize>, prior: Option<usize>) -> Vec<usize> {
    let n = utts.len();
    if n == 0 {
        return Vec::new();
    }
    // 参与聚类的句子：足够长的；都很短时全部参与
    let mut core: Vec<usize> = (0..n).filter(|&i| utts[i].speech_ms >= RELIABLE_MS).collect();
    if core.is_empty() {
        core = (0..n).collect();
    }
    if core.len() > MAX_SPECTRAL {
        core = (0..MAX_SPECTRAL).map(|i| core[i * core.len() / MAX_SPECTRAL]).collect();
    }
    let embs: Vec<&[f32]> = core.iter().map(|&i| utts[i].emb).collect();
    let counts: Vec<usize> = core.iter().map(|&i| utts[i].count.max(1)).collect();
    let spectral_ok = core.len() >= MIN_SPECTRAL;
    let (mut labels, fixed) = if spectral_ok {
        spectral(&embs, num_speakers, prior)
    } else {
        (ahc(&embs, &counts, threshold, num_speakers), num_speakers.is_some())
    };
    if !fixed {
        filter_minor(&mut labels, &embs, &counts, if spectral_ok { MIN_CLUSTER_WINDOWS } else { 2 });
        merge_close(&mut labels, &embs, &counts);
    }

    // 各类的中心
    let centroids = centroids(&labels, &embs, &counts);
    let nearest = |emb: &[f32]| -> (usize, f32) {
        centroids
            .iter()
            .enumerate()
            .filter_map(|(l, c)| c.as_ref().map(|c| (l, dot(emb, c))))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0, 0.0))
    };
    let mut out = vec![usize::MAX; n];
    for (i, &u) in core.iter().enumerate() {
        out[u] = labels[i];
    }
    // 其余句子（短句、抽样时没抽到的）：像某一类就归它，短句拿不准就沿用前一句的说话人
    let mut prev: Option<usize> = None;
    for i in 0..n {
        if out[i] == usize::MAX {
            let (l, s) = nearest(utts[i].emb);
            out[i] = match prev {
                Some(p) if s < 0.25 && utts[i].speech_ms < RELIABLE_MS => p,
                _ => l,
            };
        }
        prev = Some(out[i]);
    }
    renumber(&out)
}

/// 按首次出现重新编号
pub fn renumber(labels: &[usize]) -> Vec<usize> {
    let mut order: Vec<usize> = Vec::new();
    labels
        .iter()
        .map(|&l| match order.iter().position(|&x| x == l) {
            Some(p) => p,
            None => {
                order.push(l);
                order.len() - 1
            }
        })
        .collect()
}

/// 每类的中心（按窗口数加权后归一化）；没有成员的类为 None
fn centroids(labels: &[usize], embs: &[&[f32]], counts: &[usize]) -> Vec<Option<Vec<f32>>> {
    let k = labels.iter().max().map_or(0, |m| m + 1);
    let dim = embs.first().map_or(0, |e| e.len());
    let mut sums: Vec<Option<Vec<f32>>> = vec![None; k];
    for ((&l, e), &c) in labels.iter().zip(embs).zip(counts) {
        let s = sums[l].get_or_insert_with(|| vec![0f32; dim]);
        s.iter_mut().zip(e.iter()).for_each(|(a, b)| *a += b * c as f32);
    }
    sums.iter_mut().flatten().for_each(|s| normalize(s));
    sums
}

/// 太小的类（多半是咳嗽、噪声或误判）并入最近的大类
fn filter_minor(labels: &mut [usize], embs: &[&[f32]], counts: &[usize], min_windows: usize) {
    let k = labels.iter().max().map_or(0, |m| m + 1);
    let mut size = vec![0usize; k];
    for (&l, &c) in labels.iter().zip(counts) {
        size[l] += c;
    }
    if !size.iter().any(|&s| s >= min_windows) || size.iter().all(|&s| s == 0 || s >= min_windows) {
        return;
    }
    let cents = centroids(labels, embs, counts);
    let major: Vec<(usize, &Vec<f32>)> = cents.iter().enumerate().filter_map(|(l, c)| c.as_ref().filter(|_| size[l] >= min_windows).map(|c| (l, c))).collect();
    for (l, e) in labels.iter_mut().zip(embs) {
        if size[*l] < min_windows {
            *l = major.iter().max_by(|a, b| dot(e, a.1).total_cmp(&dot(e, b.1))).map(|m| m.0).unwrap_or(*l);
        }
    }
}

/// 中心很像的两类合并（同一个人被分成了两类）
fn merge_close(labels: &mut [usize], embs: &[&[f32]], counts: &[usize]) {
    loop {
        let cents: Vec<(usize, Vec<f32>)> = centroids(labels, embs, counts).into_iter().enumerate().filter_map(|(l, c)| c.map(|c| (l, c))).collect();
        let mut best: Option<(usize, usize, f32)> = None;
        for a in 0..cents.len() {
            for b in a + 1..cents.len() {
                let s = dot(&cents[a].1, &cents[b].1);
                if s >= MERGE_COS && best.is_none_or(|x| s > x.2) {
                    best = Some((cents[a].0, cents[b].0, s));
                }
            }
        }
        let Some((a, b, _)) = best else { return };
        labels.iter_mut().filter(|l| **l == b).for_each(|l| *l = a);
    }
}

/// 谱聚类：相似度矩阵每行只保留最大的几个 → 对称化 → 拉普拉斯矩阵 → 最小特征值的最大间隔定人数 → 特征向量上做 k-means。
/// 返回 (标签, 人数是否是指定的或沿用的)
fn spectral(embs: &[&[f32]], num_speakers: Option<usize>, prior: Option<usize>) -> (Vec<usize>, bool) {
    let m = embs.len();
    let mut sim = vec![0f32; m * m];
    for i in 0..m {
        sim[i * m + i] = dot(embs[i], embs[i]);
        for j in i + 1..m {
            let s = dot(embs[i], embs[j]);
            sim[i * m + j] = s;
            sim[j * m + i] = s;
        }
    }
    let pval = if (m as f32) * PVAL < MIN_PNUM as f32 { MIN_PNUM as f32 / m as f32 } else { PVAL };
    let keep = m - (((1.0 - pval) * m as f32) as usize).min(m);
    let mut pruned = vec![0f64; m * m];
    let mut idx: Vec<usize> = (0..m).collect();
    for i in 0..m {
        let row = &sim[i * m..(i + 1) * m];
        idx.sort_unstable_by(|&a, &b| row[b].total_cmp(&row[a]));
        for &j in &idx[..keep] {
            pruned[i * m + j] = row[j].max(0.0) as f64;
        }
    }
    let mut lap = DMatrix::<f64>::zeros(m, m);
    for i in 0..m {
        let mut deg = 0.0;
        for j in 0..m {
            if i != j {
                let w = 0.5 * (pruned[i * m + j] + pruned[j * m + i]);
                lap[(i, j)] = -w;
                deg += w;
            }
        }
        lap[(i, i)] = deg;
    }
    let eig = lap.symmetric_eigen();
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| eig.eigenvalues[a].total_cmp(&eig.eigenvalues[b]));
    let (k, fixed) = match num_speakers {
        Some(k) => (k.clamp(1, m), true),
        None => {
            // 前 16 个最小特征值里间隔最大的位置就是人数
            let top = (MAX_SPEAKERS + 1).min(m);
            let gaps: Vec<f64> = (0..top - 1).map(|i| eig.eigenvalues[order[i + 1]] - eig.eigenvalues[order[i]]).collect();
            let mut k = 1;
            for (i, g) in gaps.iter().enumerate() {
                if *g > gaps[k - 1] {
                    k = i + 1;
                }
            }
            let second = gaps.iter().enumerate().filter(|(i, _)| *i != k - 1).map(|(_, g)| *g).fold(0.0, f64::max);
            match prior {
                Some(p) if gaps[k - 1] < second * CONFIDENT_GAP => (p.clamp(1, m), true),
                _ => (k, false),
            }
        }
    };
    if k <= 1 {
        return (vec![0; m], fixed);
    }
    let feats: Vec<Vec<f64>> = (0..m).map(|r| order[..k].iter().map(|&c| eig.eigenvectors[(r, c)]).collect()).collect();
    (kmeans(&feats, k), fixed)
}

/// k-means（k-means++ 初始化，固定随机种子，跑 10 次取最好的）
fn kmeans(x: &[Vec<f64>], k: usize) -> Vec<usize> {
    let n = x.len();
    let d2 = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(p, q)| (p - q) * (p - q)).sum::<f64>();
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut rand = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut best: Option<(f64, Vec<usize>)> = None;
    for _ in 0..10 {
        let mut cents: Vec<Vec<f64>> = vec![x[((rand() * n as f64) as usize).min(n - 1)].clone()];
        while cents.len() < k {
            let dist: Vec<f64> = x.iter().map(|p| cents.iter().map(|c| d2(p, c)).fold(f64::INFINITY, f64::min)).collect();
            let total: f64 = dist.iter().sum();
            let pick = if total > 0.0 {
                let mut r = rand() * total;
                dist.iter().position(|&d| {
                    r -= d;
                    r <= 0.0
                })
                .unwrap_or(n - 1)
            } else {
                ((rand() * n as f64) as usize).min(n - 1)
            };
            cents.push(x[pick].clone());
        }
        let mut labels = vec![0usize; n];
        for _ in 0..100 {
            let mut changed = false;
            for (i, p) in x.iter().enumerate() {
                let l = (0..k).min_by(|&a, &b| d2(p, &cents[a]).total_cmp(&d2(p, &cents[b]))).unwrap_or(0);
                if l != labels[i] {
                    labels[i] = l;
                    changed = true;
                }
            }
            let dim = x[0].len();
            let mut sums = vec![vec![0f64; dim]; k];
            let mut cnt = vec![0usize; k];
            for (p, &l) in x.iter().zip(&labels) {
                sums[l].iter_mut().zip(p).for_each(|(s, v)| *s += v);
                cnt[l] += 1;
            }
            for c in 0..k {
                if cnt[c] > 0 {
                    cents[c] = sums[c].iter().map(|s| s / cnt[c] as f64).collect();
                }
            }
            if !changed {
                break;
            }
        }
        let inertia: f64 = x.iter().zip(&labels).map(|(p, &l)| d2(p, &cents[l])).sum();
        if best.as_ref().is_none_or(|b| inertia < b.0) {
            best = Some((inertia, labels));
        }
    }
    best.map(|b| b.1).unwrap_or_else(|| vec![0; n])
}

/// 平均链接层次聚类（最近邻链算法，O(n²)），在相似度 threshold 处切开；给了 num_speakers 时切成恰好这么多类。
/// 只在片段很少（不到 20 个）时使用
fn ahc(embs: &[&[f32]], counts: &[usize], threshold: f32, num_speakers: Option<usize>) -> Vec<usize> {
    let m = embs.len();
    let mut sim = vec![0f32; m * m];
    for a in 0..m {
        for b in a + 1..m {
            let s = dot(embs[a], embs[b]);
            sim[a * m + b] = s;
            sim[b * m + a] = s;
        }
    }
    let mut size: Vec<usize> = counts.to_vec();
    let mut active = vec![true; m];
    let mut merges: Vec<(usize, usize, f32)> = Vec::with_capacity(m.saturating_sub(1));
    let mut chain: Vec<usize> = Vec::new();
    let mut remaining = m;
    while remaining > 1 {
        if chain.is_empty() {
            chain.push((0..m).find(|&i| active[i]).unwrap());
        }
        let a = *chain.last().unwrap();
        let prev = if chain.len() >= 2 { Some(chain[chain.len() - 2]) } else { None };
        // a 的最近邻；与链上前一个并列时优先选它，保证链能终止
        let mut best = usize::MAX;
        let mut best_sim = f32::NEG_INFINITY;
        for k in 0..m {
            if k == a || !active[k] {
                continue;
            }
            let s = sim[a * m + k];
            if s > best_sim || (s == best_sim && Some(k) == prev) {
                best = k;
                best_sim = s;
            }
        }
        if Some(best) == prev {
            chain.pop();
            chain.pop();
            let (x, y) = (a.min(best), a.max(best));
            merges.push((x, y, best_sim));
            // 合并到 x：平均链接的相似度按大小加权
            let (sx, sy) = (size[x] as f32, size[y] as f32);
            for k in 0..m {
                if !active[k] || k == x || k == y {
                    continue;
                }
                let s = (sx * sim[x * m + k] + sy * sim[y * m + k]) / (sx + sy);
                sim[x * m + k] = s;
                sim[k * m + x] = s;
            }
            size[x] += size[y];
            active[y] = false;
            remaining -= 1;
        } else {
            chain.push(best);
        }
    }

    // 切树：从最像的合并开始，相似度不低于阈值（或直到剩下 num_speakers 类）
    merges.sort_by(|a, b| b.2.total_cmp(&a.2));
    let mut parent: Vec<usize> = (0..m).collect();
    fn find(p: &mut [usize], x: usize) -> usize {
        let mut r = x;
        while p[r] != r {
            r = p[r];
        }
        let mut c = x;
        while p[c] != r {
            let next = p[c];
            p[c] = r;
            c = next;
        }
        r
    }
    let wanted_merges = num_speakers.map(|k| m.saturating_sub(k.max(1)));
    for (i, &(x, y, s)) in merges.iter().enumerate() {
        let take = match wanted_merges {
            Some(w) => i < w,
            None => s >= threshold,
        };
        if !take {
            break;
        }
        let (rx, ry) = (find(&mut parent, x), find(&mut parent, y));
        parent[ry] = rx;
    }
    let roots: Vec<usize> = (0..m).map(|i| find(&mut parent, i)).collect();
    renumber(&roots)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 造几组"声纹"：每组围绕一个方向加扰动
    fn fake(groups: &[(usize, usize)], dim: usize, noise: f32) -> Vec<(Vec<f32>, usize)> {
        let mut seed = 42u64;
        let mut rand = move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as f32 / (1u64 << 31) as f32) - 0.5
        };
        let bases: Vec<Vec<f32>> = (0..8)
            .map(|_| {
                let mut v: Vec<f32> = (0..dim).map(|_| rand()).collect();
                normalize(&mut v);
                v
            })
            .collect();
        let mut out = Vec::new();
        for &(spk, count) in groups {
            for _ in 0..count {
                let mut v: Vec<f32> = bases[spk].iter().map(|x| x + rand() * noise).collect();
                normalize(&mut v);
                out.push((v, spk));
            }
        }
        out
    }

    fn utts(data: &[(Vec<f32>, usize)]) -> Vec<Utterance<'_>> {
        data.iter().map(|(e, _)| Utterance { emb: e, speech_ms: 1500, count: 1 }).collect()
    }

    #[test]
    fn online_grows_then_follows_reset() {
        let data = fake(&[(0, 4), (1, 3), (0, 2), (2, 5), (1, 2)], 64, 0.06);
        let mut online = OnlineClusterer::new(0.5);
        let mut prev = None;
        let got: Vec<usize> = data
            .iter()
            .map(|(e, _)| {
                let s = online.assign(e, 3000, prev);
                prev = Some(s);
                s
            })
            .collect();
        let truth: Vec<usize> = data.iter().map(|(_, s)| *s).collect();
        assert_eq!(got, truth);
        assert_eq!(online.len(), 3);
        // 统一归类后只剩编号 0 和 2：新的窗口只会归到这两个人
        online.reset(vec![Some(Centroid::new(&data[0].0, 1.0)), None, Some(Centroid::new(&data[9].0, 1.0))]);
        assert_eq!(online.assign(&data[4].0, 3000, None), 2);
        assert_eq!(online.assign(&data[0].0, 3000, None), 0);
        assert_eq!(online.len(), 2);
    }

    #[test]
    fn small_input_uses_ahc() {
        let data = fake(&[(0, 4), (1, 3), (0, 2), (2, 5), (1, 2)], 64, 0.06);
        let truth: Vec<usize> = data.iter().map(|(_, s)| *s).collect();
        assert_eq!(cluster_offline(&utts(&data), 0.4, None, None), truth);
        let two = cluster_offline(&utts(&data), 0.4, Some(2), None);
        assert_eq!(two.iter().max(), Some(&1));
    }

    #[test]
    fn spectral_finds_speaker_count() {
        // 3 个人轮流说，每人多段；声纹扰动较大（同一人窗口之间相似度约 0.4–0.8，接近真实会议室录音）
        let groups: Vec<(usize, usize)> = (0..12).map(|i| ([0, 1, 2, 0, 2, 1][i % 6], 8 + i % 5)).collect();
        let data = fake(&groups, 64, 0.16);
        let truth: Vec<usize> = renumber(&data.iter().map(|(_, s)| *s).collect::<Vec<_>>());
        let got = cluster_offline(&utts(&data), 0.4, None, None);
        assert_eq!(got, truth);
        // 只有一个人
        let one = fake(&[(3, 40)], 64, 0.16);
        assert!(cluster_offline(&utts(&one), 0.4, None, None).iter().all(|&l| l == 0));
        // 指定人数
        assert_eq!(cluster_offline(&utts(&data), 0.4, Some(2), None).iter().max(), Some(&1));
    }

    #[test]
    fn short_utterances_follow_neighbors() {
        let data = fake(&[(0, 3), (1, 3)], 64, 0.06);
        let mut utts = utts(&data);
        // 一句很短的"嗯"，声纹是随机方向
        let noise = {
            let mut v: Vec<f32> = (0..64).map(|i| if i % 2 == 0 { 1.0 } else { -1.0 }).collect();
            normalize(&mut v);
            v
        };
        utts.insert(4, Utterance { emb: &noise, speech_ms: 400, count: 1 });
        let labels = cluster_offline(&utts, 0.4, None, None);
        assert_eq!(labels, vec![0, 0, 0, 1, 1, 1, 1]);
    }
}
