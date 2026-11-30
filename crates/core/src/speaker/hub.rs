//! 一次会话的说话人区分：后台线程按段算窗口声纹并实时归类（定期统一重新归类，修正之前的标签）；
//! 每句话识别完成后按它的时间范围投票给出说话人；停止时统一重新归类，并返回可保存的声纹数据
//!（历史记录里可以指定人数重新归类）。

use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc as std_mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::SpeakerEmbedder;
use super::diarizer::{ChannelDiarizer, DiarizerConfig, SavedWindow};
use crate::audio::Channel;

#[derive(Debug, Clone)]
pub struct SpeakerSettings {
    /// 声纹模型路径
    pub model: PathBuf,
    /// 需要区分说话人的通道（会议模式下麦克风就是"我"，只区分电脑声音）
    pub channels: Vec<Channel>,
    pub diarizer: DiarizerConfig,
}

/// 一句话的说话人：(通道, 句子 id, 说话人编号)。编号按通道各自从 0 开始
pub type Label = (Channel, u64, u32);

/// 标签有变化的句子（一次统一重新归类可能一起改很多句）
type OnLabel = Box<dyn Fn(Vec<Label>) + Send + Sync>;

struct Job {
    channel: Channel,
    seg: u64,
    start_ms: u64,
    speech_ms: u32,
    samples: Vec<f32>,
}

struct Utt {
    channel: Channel,
    utt_id: u64,
    seg: u64,
    /// 这句话的时间范围；None 表示用整段的范围
    span: Option<(u64, u64)>,
    label: Option<u32>,
}

#[derive(Default)]
struct State {
    diar: HashMap<Channel, ChannelDiarizer>,
    segs: HashMap<(Channel, u64), (u64, u64)>,
    utts: Vec<Utt>,
    /// 模型加载失败等原因停用
    disabled: bool,
}

impl State {
    fn range(&self, u: &Utt) -> Option<(u64, u64)> {
        u.span.or_else(|| self.segs.get(&(u.channel, u.seg)).copied())
    }

    /// 给某段的句子（或某一句）打标签，标签变化时回调
    fn relabel(&mut self, filter: impl Fn(&Utt) -> bool, on_label: &OnLabel) {
        let mut changed = Vec::new();
        for i in 0..self.utts.len() {
            let u = &self.utts[i];
            if !filter(u) {
                continue;
            }
            let Some(d) = self.diar.get(&u.channel) else { continue };
            if !d.has_segment(u.seg) {
                continue;
            }
            let Some((s, e)) = self.range(u) else { continue };
            if let Some(l) = d.label(s, e).map(|l| l as u32)
                && u.label != Some(l)
            {
                changed.push((i, l));
            }
        }
        let labels: Vec<Label> = changed
            .into_iter()
            .map(|(i, l)| {
                let u = &mut self.utts[i];
                u.label = Some(l);
                (u.channel, u.utt_id, l)
            })
            .collect();
        if !labels.is_empty() {
            on_label(labels);
        }
    }
}

pub struct SpeakerHub {
    channels: Vec<Channel>,
    cfg: DiarizerConfig,
    jobs: Mutex<Option<std_mpsc::Sender<Job>>>,
    state: Arc<Mutex<State>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    on_label: Arc<OnLabel>,
}

impl SpeakerHub {
    /// 启动后台线程（在线程里加载模型；失败时调用 on_info 说明原因，之后不再区分说话人）
    pub fn start(settings: SpeakerSettings, on_label: impl Fn(Vec<Label>) + Send + Sync + 'static, on_info: impl Fn(String) + Send + 'static) -> Self {
        let (tx, rx) = std_mpsc::channel::<Job>();
        let state = Arc::new(Mutex::new(State::default()));
        let on_label: Arc<OnLabel> = Arc::new(Box::new(on_label));
        let (st, cb, cfg, model) = (state.clone(), on_label.clone(), settings.diarizer, settings.model.clone());
        let thread = std::thread::Builder::new()
            .name("speaker".into())
            .spawn(move || {
                let mut emb = match SpeakerEmbedder::load(&model) {
                    Ok(e) => e,
                    Err(e) => {
                        st.lock().unwrap().disabled = true;
                        on_info(format!("暂时无法区分说话人：{e}"));
                        while rx.recv().is_ok() {}
                        return;
                    }
                };
                while let Ok(job) = rx.recv() {
                    let windows = match emb.embed_windows(&job.samples, job.start_ms) {
                        Ok(w) => w,
                        Err(e) => {
                            eprintln!("声纹计算失败：{e}");
                            Vec::new()
                        }
                    };
                    let (ch, seg) = (job.channel, job.seg);
                    // 统一重新归类要几百毫秒：拿出来在锁外面算，不耽误识别结果的处理
                    let mut d = st.lock().unwrap().diar.remove(&ch).unwrap_or_else(|| ChannelDiarizer::new(cfg));
                    let all = d.push_segment(seg, windows, job.speech_ms);
                    let mut s = st.lock().unwrap();
                    s.diar.insert(ch, d);
                    // 重新归类过就检查这一路所有的句子；还没有标签的句子（锁外计算期间识别完成的）也补上
                    s.relabel(|u| u.channel == ch && (all || u.seg == seg || u.label.is_none()), &cb);
                }
            })
            .expect("创建声纹线程失败");
        Self {
            channels: settings.channels,
            cfg: settings.diarizer,
            jobs: Mutex::new(Some(tx)),
            state,
            thread: Mutex::new(Some(thread)),
            on_label,
        }
    }

    pub fn wants(&self, channel: Channel) -> bool {
        self.channels.contains(&channel)
    }

    /// 一段话结束（VAD 断句）：交给后台算声纹。时间都是这一路从开始算起的毫秒数
    pub fn segment(&self, channel: Channel, seg: u64, start_ms: u64, end_ms: u64, speech_ms: u32, samples: Vec<f32>) {
        {
            let mut s = self.state.lock().unwrap();
            if s.disabled {
                return;
            }
            s.segs.insert((channel, seg), (start_ms, end_ms));
        }
        if let Some(tx) = self.jobs.lock().unwrap().as_ref() {
            let _ = tx.send(Job { channel, seg, start_ms, speech_ms, samples });
        }
    }

    /// 一句话识别完成。span：这句话的时间范围（已换算成这一路的时间），没有就用整段
    pub fn utterance(&self, channel: Channel, utt_id: u64, seg: u64, span: Option<(u64, u64)>) {
        let mut s = self.state.lock().unwrap();
        if s.disabled {
            return;
        }
        s.utts.push(Utt { channel, utt_id, seg, span, label: None });
        s.relabel(|u| u.utt_id == utt_id, &self.on_label);
    }

    /// 停止：等后台算完剩下的段，统一重新归类。返回所有句子的最终标签和可保存的声纹数据
    pub fn finish(&self) -> (Vec<Label>, Option<SpeakerData>) {
        drop(self.jobs.lock().unwrap().take());
        if let Some(t) = self.thread.lock().unwrap().take() {
            let _ = t.join();
        }
        let mut s = self.state.lock().unwrap();
        if s.disabled || s.diar.is_empty() {
            return (Vec::new(), None);
        }
        for d in s.diar.values_mut() {
            d.finalize(None, true);
        }
        let mut labels = Vec::new();
        let mut utts_meta: Vec<SavedUtt> = Vec::new();
        for u in &s.utts {
            let Some(range) = s.range(u) else { continue };
            utts_meta.push(SavedUtt { channel: u.channel, utt_id: u.utt_id, start_ms: range.0, end_ms: range.1 });
            if let Some(l) = s.diar.get(&u.channel).and_then(|d| d.label(range.0, range.1)) {
                labels.push((u.channel, u.utt_id, l as u32));
            }
        }
        let channels = s.diar.iter().map(|(c, d)| (*c, d.saved())).collect();
        (labels, Some(SpeakerData { cfg: self.cfg, channels, utts: utts_meta }))
    }
}

// ───────────── 保存 / 重新归类 ─────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedUtt {
    pub channel: Channel,
    pub utt_id: u64,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// 一次会话的声纹数据（不含录音）
pub struct SpeakerData {
    cfg: DiarizerConfig,
    channels: Vec<(Channel, Vec<SavedWindow>)>,
    utts: Vec<SavedUtt>,
}

/// 窗口信息：(段号, 开始, 结束, 有效语音, 实时标签)
type WinMeta = (u64, u64, u64, u32, usize);

#[derive(Serialize, Deserialize)]
struct Header {
    version: u32,
    dim: usize,
    join: f32,
    threshold: f32,
    channels: Vec<(Channel, Vec<WinMeta>)>,
    utts: Vec<SavedUtt>,
}

impl SpeakerData {
    /// 文件格式：第一行 JSON（窗口信息、句子范围），之后是所有窗口声纹的 f32 小端原始数据
    pub fn write(&self, path: &Path) -> Result<()> {
        let dim = self.channels.iter().flat_map(|(_, w)| w.first()).map(|w| w.emb.len()).next().unwrap_or(0);
        let header = Header {
            version: 1,
            dim,
            join: self.cfg.join,
            threshold: self.cfg.threshold,
            channels: self.channels.iter().map(|(c, ws)| (*c, ws.iter().map(|w| (w.seg, w.start_ms, w.end_ms, w.speech_ms, w.online)).collect())).collect(),
            utts: self.utts.clone(),
        };
        let tmp = path.with_extension("tmp");
        {
            let mut f = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
            serde_json::to_writer(&mut f, &header)?;
            f.write_all(b"\n")?;
            for (_, ws) in &self.channels {
                for w in ws {
                    for x in &w.emb {
                        f.write_all(&x.to_le_bytes())?;
                    }
                }
            }
            f.flush()?;
        }
        std::fs::rename(&tmp, path)?;
        Ok(())
    }

    pub fn read(path: &Path) -> Result<Self> {
        let mut r = std::io::BufReader::new(std::fs::File::open(path).context("这条记录没有保存声纹")?);
        let mut line = String::new();
        r.read_line(&mut line)?;
        let h: Header = serde_json::from_str(&line).context("声纹文件损坏")?;
        let mut channels = Vec::new();
        let mut buf = vec![0u8; h.dim * 4];
        for (c, metas) in h.channels {
            let mut ws = Vec::with_capacity(metas.len());
            for (seg, start_ms, end_ms, speech_ms, online) in metas {
                r.read_exact(&mut buf).context("声纹文件不完整")?;
                let emb = buf.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
                ws.push(SavedWindow { seg, start_ms, end_ms, speech_ms, online, emb });
            }
            channels.push((c, ws));
        }
        Ok(Self { cfg: DiarizerConfig { join: h.join, threshold: h.threshold }, channels, utts: h.utts })
    }

    /// 各路的窗口声纹（命令行工具模拟进行中的归类用）
    pub fn windows(&self) -> &[(Channel, Vec<SavedWindow>)] {
        &self.channels
    }

    /// 重新归类（num_speakers：指定每一路的人数，None 为自动；按首次出现重新编号），返回每句的说话人
    pub fn relabel(&self, num_speakers: Option<usize>) -> Vec<Label> {
        let diars: HashMap<Channel, ChannelDiarizer> = self
            .channels
            .iter()
            .map(|(c, ws)| {
                let mut d = ChannelDiarizer::from_saved(self.cfg, ws.clone());
                d.finalize(num_speakers, false);
                (*c, d)
            })
            .collect();
        self.utts
            .iter()
            .filter_map(|u| diars.get(&u.channel).and_then(|d| d.label(u.start_ms, u.end_ms)).map(|l| (u.channel, u.utt_id, l as u32)))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speaker::cluster::normalize;

    #[test]
    fn save_and_relabel_roundtrip() {
        let mk = |seg: u64, start: u64, dir: usize| {
            let mut emb = vec![0.05f32; 8];
            emb[dir] = 1.0;
            normalize(&mut emb);
            SavedWindow { seg, start_ms: start, end_ms: start + 1500, speech_ms: 3000, online: dir, emb }
        };
        let data = SpeakerData {
            cfg: DiarizerConfig::default(),
            channels: vec![(Channel::System, vec![mk(1, 0, 0), mk(1, 750, 0), mk(2, 5000, 1), mk(2, 5750, 1), mk(3, 9000, 2), mk(3, 9750, 2)])],
            utts: vec![
                SavedUtt { channel: Channel::System, utt_id: 7, start_ms: 0, end_ms: 2000 },
                SavedUtt { channel: Channel::System, utt_id: 8, start_ms: 5000, end_ms: 7000 },
                SavedUtt { channel: Channel::System, utt_id: 9, start_ms: 9000, end_ms: 11000 },
            ],
        };
        let path = std::env::temp_dir().join(format!("tingyi-voices-{}.bin", std::process::id()));
        data.write(&path).unwrap();
        let back = SpeakerData::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        let auto: Vec<u32> = back.relabel(None).into_iter().map(|l| l.2).collect();
        assert_eq!(auto, vec![0, 1, 2]);
        let two: Vec<u32> = back.relabel(Some(2)).into_iter().map(|l| l.2).collect();
        assert_eq!(two.iter().max(), Some(&1));
    }
}
