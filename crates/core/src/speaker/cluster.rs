//! 说话人归类：边说边归类（在线）+ 结束后统一重新归类（离线层次聚类）。
//! 声纹向量都已归一化，相似度就是点积（余弦相似度）。

/// 有效语音短于它的句子，声纹不可靠：不新建说话人，也不参与离线聚类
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

struct Centroid {
    sum: Vec<f32>,
    unit: Vec<f32>,
}

impl Centroid {
    fn new(emb: &[f32], w: f32) -> Self {
        let sum: Vec<f32> = emb.iter().map(|x| x * w).collect();
        let mut unit = sum.clone();
        normalize(&mut unit);
        Self { sum, unit }
    }
    fn add(&mut self, emb: &[f32], w: f32) {
        self.sum.iter_mut().zip(emb).for_each(|(s, x)| *s += x * w);
        self.unit.copy_from_slice(&self.sum);
        normalize(&mut self.unit);
    }
}

/// 句子越长声纹越可靠，权重按时长增长，最多算 6 秒
fn weight(speech_ms: u32) -> f32 {
    (speech_ms.min(6000) as f32 / 1000.0).max(0.5)
}

/// 在线归类：每来一句，归到最像的已知说话人，或新建一个
pub struct OnlineClusterer {
    /// 与已知说话人的相似度达到它就算同一个人
    join: f32,
    speakers: Vec<Centroid>,
}

impl OnlineClusterer {
    pub fn new(join: f32) -> Self {
        Self { join, speakers: Vec::new() }
    }

    pub fn len(&self) -> usize {
        self.speakers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.speakers.is_empty()
    }

    /// 返回说话人编号（从 0 开始）。prev：同一路上一句的说话人（短句拿不准时沿用）
    pub fn assign(&mut self, emb: &[f32], speech_ms: u32, prev: Option<usize>) -> usize {
        let best = self.speakers.iter().enumerate().map(|(i, c)| (i, dot(emb, &c.unit))).max_by(|a, b| a.1.total_cmp(&b.1));
        let Some((best, sim)) = best else {
            self.speakers.push(Centroid::new(emb, weight(speech_ms)));
            return 0;
        };
        if speech_ms < RELIABLE_MS {
            return if sim >= self.join * 0.6 { best } else { prev.unwrap_or(best) };
        }
        if sim >= self.join {
            self.speakers[best].add(emb, weight(speech_ms));
            best
        } else {
            self.speakers.push(Centroid::new(emb, weight(speech_ms)));
            self.speakers.len() - 1
        }
    }
}

/// 离线归类的输入：按时间顺序的一段语音（一个窗口，或连续几个窗口合并后的平均声纹）
pub struct Utterance<'a> {
    pub emb: &'a [f32],
    pub speech_ms: u32,
    /// 代表几个窗口（层次聚类里作为类的初始大小）
    pub count: usize,
}

/// 参与层次聚类的句子上限（约 3 小时的内容），更多的句子按声纹直接归到最近的类
const MAX_AHC: usize = 3000;
/// 总有效语音少于它的类当作噪声，并入最近的类
const MIN_CLUSTER_MS: u32 = 2000;

/// 离线重新归类：平均链接层次聚类（最近邻链算法，O(n²)），在相似度 threshold 处切开；
/// 给了 num_speakers 时切成恰好这么多类。返回每句的说话人编号，按首次出现的顺序从 0 编号。
pub fn cluster_offline(utts: &[Utterance], threshold: f32, num_speakers: Option<usize>) -> Vec<usize> {
    let n = utts.len();
    if n == 0 {
        return Vec::new();
    }
    // 参与聚类的句子：足够长的；都很短时全部参与
    let mut core: Vec<usize> = (0..n).filter(|&i| utts[i].speech_ms >= RELIABLE_MS).collect();
    if core.is_empty() {
        core = (0..n).collect();
    }
    if core.len() > MAX_AHC {
        core.sort_by_key(|&i| std::cmp::Reverse(utts[i].speech_ms));
        core.truncate(MAX_AHC);
        core.sort_unstable();
    }
    let m = core.len();

    // 相似度矩阵
    let mut sim = vec![0f32; m * m];
    for a in 0..m {
        for b in a + 1..m {
            let s = dot(utts[core[a]].emb, utts[core[b]].emb);
            sim[a * m + b] = s;
            sim[b * m + a] = s;
        }
    }
    let mut size: Vec<usize> = core.iter().map(|&i| utts[i].count.max(1)).collect();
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

    // 各类的中心
    let dim = utts[0].emb.len();
    let mut roots: Vec<usize> = Vec::new();
    let label_of_core: Vec<usize> = (0..m)
        .map(|i| {
            let r = find(&mut parent, i);
            match roots.iter().position(|&x| x == r) {
                Some(l) => l,
                None => {
                    roots.push(r);
                    roots.len() - 1
                }
            }
        })
        .collect();
    let mut centroids = vec![vec![0f32; dim]; roots.len()];
    let mut total_ms = vec![0u32; roots.len()];
    for (i, &u) in core.iter().enumerate() {
        let l = label_of_core[i];
        let w = weight(utts[u].speech_ms);
        centroids[l].iter_mut().zip(utts[u].emb).for_each(|(c, x)| *c += x * w);
        total_ms[l] += utts[u].speech_ms;
    }
    centroids.iter_mut().for_each(|c| normalize(c));
    // 太小的类（多半是咳嗽、噪声或误判）不单独成为一个人：没指定人数时才处理
    let keep: Vec<bool> = if num_speakers.is_none() && roots.len() > 1 {
        total_ms.iter().map(|&ms| ms >= MIN_CLUSTER_MS).collect()
    } else {
        vec![true; roots.len()]
    };
    let nearest = |emb: &[f32]| -> (usize, f32) {
        centroids
            .iter()
            .enumerate()
            .filter(|(l, _)| keep[*l])
            .map(|(l, c)| (l, dot(emb, c)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0, 0.0))
    };

    let mut labels = vec![usize::MAX; n];
    for (i, &u) in core.iter().enumerate() {
        let l = label_of_core[i];
        labels[u] = if keep[l] { l } else { nearest(utts[u].emb).0 };
    }
    // 其余句子（短句、超出上限的）：像某一类就归它，拿不准就沿用前一句的说话人
    let mut prev: Option<usize> = None;
    for i in 0..n {
        if labels[i] == usize::MAX {
            let (l, s) = nearest(utts[i].emb);
            labels[i] = match prev {
                Some(p) if s < 0.25 => p,
                _ => l,
            };
        }
        prev = Some(labels[i]);
    }

    // 按首次出现重新编号
    let mut order: Vec<usize> = Vec::new();
    labels
        .into_iter()
        .map(|l| match order.iter().position(|&x| x == l) {
            Some(p) => p,
            None => {
                order.push(l);
                order.len() - 1
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 造几组"声纹"：每组围绕一个方向加一点扰动
    fn fake(groups: &[(usize, usize)], dim: usize) -> Vec<(Vec<f32>, usize)> {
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
                let mut v: Vec<f32> = bases[spk].iter().map(|x| x + rand() * 0.06).collect();
                normalize(&mut v);
                out.push((v, spk));
            }
        }
        out
    }

    #[test]
    fn online_and_offline_find_speakers() {
        let data = fake(&[(0, 4), (1, 3), (0, 2), (2, 5), (1, 2)], 64);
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

        let utts: Vec<Utterance> = data.iter().map(|(e, _)| Utterance { emb: e, speech_ms: 3000, count: 1 }).collect();
        assert_eq!(cluster_offline(&utts, 0.4, None), truth);
        // 指定人数
        let two = cluster_offline(&utts, 0.4, Some(2));
        assert_eq!(two.iter().max(), Some(&1));
    }

    #[test]
    fn short_utterances_follow_neighbors() {
        let data = fake(&[(0, 3), (1, 3)], 64);
        let mut utts: Vec<Utterance> = data.iter().map(|(e, _)| Utterance { emb: e, speech_ms: 3000, count: 1 }).collect();
        // 一句很短的"嗯"，声纹是随机方向
        let noise = {
            let mut v: Vec<f32> = (0..64).map(|i| if i % 2 == 0 { 1.0 } else { -1.0 }).collect();
            normalize(&mut v);
            v
        };
        utts.insert(4, Utterance { emb: &noise, speech_ms: 400, count: 1 });
        let labels = cluster_offline(&utts, 0.4, None);
        assert_eq!(labels, vec![0, 0, 0, 1, 1, 1, 1]);
    }
}
