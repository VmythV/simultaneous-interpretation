//! Kaldi 兼容的 fbank 特征，参数与 torchaudio.compliance.kaldi.fbank / kaldi-native-fbank 的默认值一致：
//! 25ms 帧长、10ms 帧移、snip_edges、去直流、预加重 0.97、povey 窗、512 点 FFT、功率谱、80 个梅尔滤波器（20Hz~奈奎斯特）、取对数。

use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};

pub const NUM_BINS: usize = 80;
const SAMPLE_RATE: f64 = 16_000.0;
const FRAME_LEN: usize = 400;
const FRAME_SHIFT: usize = 160;
const FFT_LEN: usize = 512;
const PREEMPH: f32 = 0.97;
const LOW_FREQ: f64 = 20.0;

fn mel(freq: f64) -> f64 {
    1127.0 * (1.0 + freq / 700.0).ln()
}

pub struct Fbank {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    /// 每个滤波器：(起始频点, 权重)
    banks: Vec<(usize, Vec<f32>)>,
}

impl Default for Fbank {
    fn default() -> Self {
        Self::new()
    }
}

impl Fbank {
    pub fn new() -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(FFT_LEN);
        let a = 2.0 * std::f64::consts::PI / (FRAME_LEN - 1) as f64;
        let window = (0..FRAME_LEN).map(|i| (0.5 - 0.5 * (a * i as f64).cos()).powf(0.85) as f32).collect();

        let num_fft_bins = FFT_LEN / 2;
        let bin_width = SAMPLE_RATE / FFT_LEN as f64;
        let (mel_low, mel_high) = (mel(LOW_FREQ), mel(SAMPLE_RATE / 2.0));
        let delta = (mel_high - mel_low) / (NUM_BINS + 1) as f64;
        let banks = (0..NUM_BINS)
            .map(|b| {
                let left = mel_low + b as f64 * delta;
                let center = left + delta;
                let right = center + delta;
                let mut first = None;
                let mut weights = Vec::new();
                for i in 0..num_fft_bins {
                    let m = mel(bin_width * i as f64);
                    if m > left && m < right {
                        let w = if m <= center { (m - left) / (center - left) } else { (right - m) / (right - center) };
                        first.get_or_insert(i);
                        weights.push(w as f32);
                    }
                }
                (first.unwrap_or(0), weights)
            })
            .collect();
        Self { fft, window, banks }
    }

    /// 帧数（snip_edges：不足一帧的尾巴丢掉）
    pub fn num_frames(samples: usize) -> usize {
        if samples < FRAME_LEN { 0 } else { 1 + (samples - FRAME_LEN) / FRAME_SHIFT }
    }

    /// 计算 fbank。输入 16kHz、[-1, 1] 的采样；返回 (帧数, 帧数 × 80 的行优先数组)
    pub fn compute(&self, samples: &[f32]) -> (usize, Vec<f32>) {
        let frames = Self::num_frames(samples.len());
        let mut out = Vec::with_capacity(frames * NUM_BINS);
        let mut buf = self.fft.make_input_vec();
        let mut spec = self.fft.make_output_vec();
        let mut power = vec![0f32; FFT_LEN / 2 + 1];
        for f in 0..frames {
            let frame = &samples[f * FRAME_SHIFT..f * FRAME_SHIFT + FRAME_LEN];
            let mean = frame.iter().sum::<f32>() / FRAME_LEN as f32;
            buf[..FRAME_LEN].iter_mut().zip(frame).for_each(|(b, s)| *b = s - mean);
            for i in (1..FRAME_LEN).rev() {
                buf[i] -= PREEMPH * buf[i - 1];
            }
            buf[0] -= PREEMPH * buf[0];
            buf[..FRAME_LEN].iter_mut().zip(&self.window).for_each(|(b, w)| *b *= w);
            buf[FRAME_LEN..].fill(0.0);
            // 输入长度固定，不会出错
            let _ = self.fft.process(&mut buf, &mut spec);
            power.iter_mut().zip(&spec).for_each(|(p, c)| *p = c.re * c.re + c.im * c.im);
            for (first, weights) in &self.banks {
                let e: f32 = weights.iter().zip(&power[*first..]).map(|(w, p)| w * p).sum();
                out.push(e.max(f32::EPSILON).ln());
            }
        }
        (frames, out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_count_and_shape() {
        assert_eq!(Fbank::num_frames(399), 0);
        assert_eq!(Fbank::num_frames(400), 1);
        assert_eq!(Fbank::num_frames(16_000), 98);
        let fb = Fbank::new();
        let tone: Vec<f32> = (0..16_000).map(|i| (i as f32 * 2.0 * std::f32::consts::PI * 1000.0 / 16_000.0).sin() * 0.3).collect();
        let (n, feats) = fb.compute(&tone);
        assert_eq!(feats.len(), n * NUM_BINS);
        // 1kHz 正弦：能量最大的滤波器应在 1kHz 附近（梅尔刻度上约第 27 个）
        let row = &feats[NUM_BINS * 10..NUM_BINS * 11];
        let peak = row.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).unwrap().0;
        assert!((24..=30).contains(&peak), "peak bin {peak}");
    }
}
