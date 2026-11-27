//! 区分说话人：每句话用本地声纹模型（3D-Speaker CAM++，中文，192 维）算出声纹，再按相似度归类。
//!
//! 模型不打包进程序：放在 resources/speaker_campplus_zh.onnx（scripts/fetch-models.sh 下载），
//! 桌面应用作为资源文件打包，运行时按路径加载；找不到模型时只是不区分说话人。

pub mod cluster;
pub mod diarizer;
pub mod fbank;
pub mod hub;

use std::path::Path;

use anyhow::{Result, anyhow};
use ort::session::Session;
use ort::value::Tensor;

use self::fbank::{Fbank, NUM_BINS};

pub const MODEL_FILE: &str = "speaker_campplus_zh.onnx";
/// 至少要这么多帧（约 0.3 秒）才算声纹
const MIN_FRAMES: usize = 30;
/// 窗口：1.5 秒，每 0.75 秒一个（一段话里换人时，靠窗口才能分开）
pub const WIN_FRAMES: usize = 150;
pub const HOP_FRAMES: usize = 75;
const FRAME_MS: u64 = 10;

/// 一个窗口的声纹。时间是这一路音频从开始算起的毫秒数
#[derive(Debug, Clone)]
pub struct Window {
    pub start_ms: u64,
    pub end_ms: u64,
    pub emb: Vec<f32>,
}

/// 按时间减去均值（模型训练时的做法）
fn mean_normalize(feats: &mut [f32], frames: usize) {
    for b in 0..NUM_BINS {
        let mean = (0..frames).map(|f| feats[f * NUM_BINS + b]).sum::<f32>() / frames as f32;
        (0..frames).for_each(|f| feats[f * NUM_BINS + b] -= mean);
    }
}

pub struct SpeakerEmbedder {
    session: Session,
    fbank: Fbank,
}

impl SpeakerEmbedder {
    pub fn load(path: &Path) -> Result<Self> {
        let session = Session::builder(crate::vad::env()?)
            .map_err(|e| anyhow!("{e}"))?
            .with_intra_threads(2)
            .map_err(|e| anyhow!("{e}"))?
            .commit_from_file(path)
            .map_err(|e| anyhow!("加载声纹模型失败（{}）：{e}", path.display()))?;
        Ok(Self { session, fbank: Fbank::new() })
    }

    /// 计算一段 16kHz 音频的声纹（已归一化）。太短时返回 None
    pub fn embed(&mut self, samples: &[f32]) -> Result<Option<Vec<f32>>> {
        let (frames, mut feats) = self.fbank.compute(samples);
        if frames < MIN_FRAMES {
            return Ok(None);
        }
        mean_normalize(&mut feats, frames);
        Ok(self.run(1, frames, feats)?.pop())
    }

    /// 把一段语音切成 1.5 秒的窗口（间隔 0.75 秒）分别算声纹，一次批量推理。
    /// start_ms：这段音频在这一路里的起点。不足 1.5 秒的整段算一个窗口
    pub fn embed_windows(&mut self, samples: &[f32], start_ms: u64) -> Result<Vec<Window>> {
        let (frames, feats) = self.fbank.compute(samples);
        if frames < MIN_FRAMES {
            return Ok(Vec::new());
        }
        let mut starts: Vec<usize> = if frames <= WIN_FRAMES { vec![0] } else { (0..=frames - WIN_FRAMES).step_by(HOP_FRAMES).collect() };
        let len = frames.min(WIN_FRAMES);
        // 末尾没被覆盖到的部分超过 0.4 秒：补一个靠右对齐的窗口
        if let Some(&last) = starts.last()
            && frames > WIN_FRAMES
            && frames - (last + WIN_FRAMES) > 40
        {
            starts.push(frames - WIN_FRAMES);
        }
        let mut batch = Vec::with_capacity(starts.len() * len * NUM_BINS);
        for &s in &starts {
            let mut w = feats[s * NUM_BINS..(s + len) * NUM_BINS].to_vec();
            mean_normalize(&mut w, len);
            batch.extend(w);
        }
        let embs = self.run(starts.len(), len, batch)?;
        Ok(starts
            .into_iter()
            .zip(embs)
            .map(|(s, emb)| Window { start_ms: start_ms + s as u64 * FRAME_MS, end_ms: start_ms + (s + len) as u64 * FRAME_MS + 15, emb })
            .collect())
    }

    fn run(&mut self, n: usize, frames: usize, feats: Vec<f32>) -> Result<Vec<Vec<f32>>> {
        let x = Tensor::from_array(([n, frames, NUM_BINS], feats))?;
        let outputs = self.session.run(ort::inputs!["x" => x])?;
        let (_, out) = outputs[0].try_extract_tensor::<f32>()?;
        let dim = out.len() / n.max(1);
        Ok(out
            .chunks(dim)
            .map(|c| {
                let mut v = c.to_vec();
                cluster::normalize(&mut v);
                v
            })
            .collect())
    }
}
