//! 音。cpal の上に小さなミキサーを自分で書いている。
//!
//! 気持ちよさのための工夫（調査メモ docs/research-game-feel.md より）:
//! - 同じ音でも毎回ピッチを ±6%（約 1 半音）、音量を ±1.5dB 揺らす → 機械的に聞こえない
//! - 当たりの音は「アタック（立ち上がり）」＋「胴」＋「低音のドン」を重ねる。低音は合成で作る
//! - クリティカルは普通の当たりの音のあとに専用の音を重ねる
//! - 同じ音は 25ms 以内に重ねない（範囲攻撃で 20 体に当たっても音が割れない）
//! - 大きな音が鳴る間は曲を少し下げる（ダッキング）
//! - 最後に柔らかいリミッター（tanh）で音割れを防ぐ

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::sync::Arc;
use std::time::Instant;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

const MAX_VOICES: usize = 56;

enum Cmd {
    Play { data: Arc<Vec<f32>>, vol: f32, rate: f32, pan: f32 },
    Duck { amount: f32, secs: f32 },
}

struct Voice {
    data: Arc<Vec<f32>>,
    pos: f32,
    rate: f32,
    l: f32,
    r: f32,
}

pub struct Audio {
    tx: Option<Sender<Cmd>>,
    music_tx: Option<Sender<Option<std::path::PathBuf>>>,
    banks: HashMap<String, Vec<Arc<Vec<f32>>>>,
    last: HashMap<String, Instant>,
    seed: u32,
    rate: u32,
    _stream: Option<cpal::Stream>,
    pub current_music: String,
    pub sfx_volume: f32,
}

/// 0..1 の値（音の揺らぎ用の小さな乱数）。
fn rnd(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed >> 8) as f32 / (1u32 << 24) as f32
}

/// ogg か wav を読み、モノラルの f32 にして `rate` へ合わせる。
fn decode_mono(path: &Path, rate: u32) -> Option<Vec<f32>> {
    let (mut samples, src_rate, chans): (Vec<f32>, u32, usize) = match path.extension()?.to_str()? {
        "ogg" => {
            let f = std::fs::File::open(path).ok()?;
            let mut r = lewton::inside_ogg::OggStreamReader::new(std::io::BufReader::new(f)).ok()?;
            let ch = r.ident_hdr.audio_channels as usize;
            let sr = r.ident_hdr.audio_sample_rate;
            let mut out = Vec::new();
            while let Ok(Some(p)) = r.read_dec_packet_itl() {
                out.extend(p.iter().map(|s| *s as f32 / 32768.0));
            }
            (out, sr, ch)
        }
        "wav" => {
            let mut r = hound::WavReader::open(path).ok()?;
            let spec = r.spec();
            let v: Vec<f32> = match spec.sample_format {
                hound::SampleFormat::Float => r.samples::<f32>().filter_map(|s| s.ok()).collect(),
                hound::SampleFormat::Int => {
                    let max = (1i64 << (spec.bits_per_sample - 1)) as f32;
                    r.samples::<i32>().filter_map(|s| s.ok()).map(|s| s as f32 / max).collect()
                }
            };
            (v, spec.sample_rate, spec.channels as usize)
        }
        _ => return None,
    };
    if chans > 1 {
        samples = samples.chunks(chans).map(|c| c.iter().sum::<f32>() / chans as f32).collect();
    }
    Some(resample(&samples, src_rate, rate))
}

fn resample(s: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to || s.is_empty() {
        return s.to_vec();
    }
    let ratio = from as f64 / to as f64;
    let n = (s.len() as f64 / ratio) as usize;
    (0..n)
        .map(|i| {
            let p = i as f64 * ratio;
            let k = p as usize;
            let t = (p - k as f64) as f32;
            let a = s[k.min(s.len() - 1)];
            let b = s[(k + 1).min(s.len() - 1)];
            a + (b - a) * t
        })
        .collect()
}

/// 当たりの「ドン」（低い音が下がっていく短い音）を合成する。
fn synth_thump(rate: u32, f0: f32, f1: f32, ms: f32, gain: f32) -> Vec<f32> {
    let n = (rate as f32 * ms / 1000.0) as usize;
    let mut phase = 0.0f32;
    (0..n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let f = f0 * (f1 / f0).powf(t);
            phase += f / rate as f32 * std::f32::consts::TAU;
            let env = (1.0 - t).powf(2.2) * (i as f32 / (rate as f32 * 0.002)).min(1.0);
            (phase.sin() + 0.25 * (phase * 2.0).sin()) * env * gain
        })
        .collect()
}

/// 白い雑音を短く（ヒットの「パシッ」というアタックを足す）。
fn synth_snap(rate: u32, ms: f32, gain: f32) -> Vec<f32> {
    let n = (rate as f32 * ms / 1000.0) as usize;
    let mut s = 12345u32;
    let mut lp = 0.0f32;
    (0..n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let w = rnd(&mut s) * 2.0 - 1.0;
            lp += (w - lp) * 0.55;
            (w - lp) * (1.0 - t).powf(3.0) * gain
        })
        .collect()
}

impl Audio {
    /// 音を出さない（試験用）。
    pub fn silent() -> Audio {
        Audio {
            tx: None,
            music_tx: None,
            banks: HashMap::new(),
            last: HashMap::new(),
            seed: 1,
            rate: 48000,
            _stream: None,
            current_music: String::new(),
            sfx_volume: 0.0,
        }
    }

    pub fn new(assets: &Path) -> Audio {
        let mut a = Audio {
            tx: None,
            music_tx: None,
            banks: HashMap::new(),
            last: HashMap::new(),
            seed: 0x1234_5678,
            rate: 48000,
            _stream: None,
            current_music: String::new(),
            sfx_volume: 0.9,
        };
        let host = cpal::default_host();
        let Some(dev) = host.default_output_device() else {
            eprintln!("音を出す装置が見つからない（音なしで続ける）");
            return a;
        };
        let Ok(cfg) = dev.default_output_config() else { return a };
        let rate = cfg.sample_rate();
        let channels = cfg.channels() as usize;
        a.rate = rate;
        let (tx, rx) = mpsc::channel::<Cmd>();
        let (mtx, mrx) = mpsc::sync_channel::<Vec<f32>>(6);
        let stream = match cfg.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&dev, cfg.into(), channels, rx, mrx),
            cpal::SampleFormat::I16 => build::<i16>(&dev, cfg.into(), channels, rx, mrx),
            cpal::SampleFormat::I32 => build::<i32>(&dev, cfg.into(), channels, rx, mrx),
            _ => None,
        };
        let Some(stream) = stream else { return a };
        if stream.play().is_err() {
            return a;
        }
        a._stream = Some(stream);
        a.tx = Some(tx);
        a.music_tx = Some(spawn_music_thread(mtx, rate));
        a.load_bank(assets);
        a
    }

    fn load_bank(&mut self, assets: &Path) {
        let dir = assets.join("sfx");
        let Ok(rd) = std::fs::read_dir(&dir) else { return };
        let mut files: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        files.sort();
        for p in files {
            let stem = p.file_stem().unwrap().to_string_lossy().to_string();
            // 名前_番号.ogg → 名前
            let name = stem.rsplit_once('_').map(|(a, _)| a.to_string()).unwrap_or(stem);
            if let Some(d) = decode_mono(&p, self.rate) {
                self.banks.entry(name).or_default().push(Arc::new(d));
            }
        }
        let r = self.rate;
        self.banks.insert("thump".into(), vec![Arc::new(synth_thump(r, 140.0, 48.0, 140.0, 0.9))]);
        self.banks.insert("thump_big".into(), vec![Arc::new(synth_thump(r, 110.0, 32.0, 320.0, 1.0))]);
        self.banks.insert("snap".into(), vec![Arc::new(synth_snap(r, 35.0, 0.6))]);
    }

    /// 鳴らす。`vol` は 0..1、`pan` は -1(左)..1(右)、`pitch` は 1 が元の高さ。
    pub fn play_ex(&mut self, name: &str, vol: f32, pitch: f32, pan: f32) {
        let Some(tx) = &self.tx else { return };
        let Some(bank) = self.banks.get(name) else { return };
        let now = Instant::now();
        if let Some(t) = self.last.get(name)
            && now.duration_since(*t).as_millis() < 25
        {
            return;
        }
        self.last.insert(name.to_string(), now);
        let k = (rnd(&mut self.seed) * bank.len() as f32) as usize % bank.len();
        let data = bank[k].clone();
        // ±6% のピッチと ±1.5dB の音量
        let p = pitch * (1.0 + (rnd(&mut self.seed) - 0.5) * 0.12);
        let v = vol * self.sfx_volume * 10f32.powf((rnd(&mut self.seed) - 0.5) * 3.0 / 20.0);
        let _ = tx.send(Cmd::Play { data, vol: v, rate: p, pan: pan.clamp(-1.0, 1.0) });
    }

    pub fn play(&mut self, name: &str, vol: f32) {
        self.play_ex(name, vol, 1.0, 0.0);
    }

    /// 曲を少しの間下げる。
    pub fn duck(&mut self, amount: f32, secs: f32) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(Cmd::Duck { amount, secs });
        }
    }

    pub fn music(&mut self, assets: &Path, name: &str) {
        if self.current_music == name {
            return;
        }
        self.current_music = name.to_string();
        if let Some(tx) = &self.music_tx {
            let _ = tx.send(if name.is_empty() { None } else { Some(assets.join(format!("music/{name}.ogg"))) });
        }
    }

}

/// 曲を少しずつ読み（ogg を全部読むと大きいので）、ステレオの塊にしてミキサーへ送る。
fn spawn_music_thread(out: SyncSender<Vec<f32>>, rate: u32) -> Sender<Option<std::path::PathBuf>> {
    let (tx, rx) = mpsc::channel::<Option<std::path::PathBuf>>();
    std::thread::Builder::new()
        .name("music".into())
        .spawn(move || {
            let mut cur: Option<std::path::PathBuf> = None;
            let mut reader: Option<lewton::inside_ogg::OggStreamReader<std::io::BufReader<std::fs::File>>> = None;
            let mut fade_in = 0usize;
            loop {
                // 新しい曲の指示
                let msg = if reader.is_none() { rx.recv().ok() } else { rx.try_recv().ok() };
                if let Some(m) = msg {
                    cur = m;
                    reader = None;
                    fade_in = rate as usize; // 1 秒で上げる
                    if cur.is_none() {
                        continue;
                    }
                }
                if reader.is_none()
                    && let Some(p) = &cur
                    && let Ok(f) = std::fs::File::open(p)
                {
                    reader = lewton::inside_ogg::OggStreamReader::new(std::io::BufReader::new(f)).ok();
                }
                let Some(r) = reader.as_mut() else {
                    if cur.is_none() {
                        continue;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    continue;
                };
                let ch = r.ident_hdr.audio_channels as usize;
                let sr = r.ident_hdr.audio_sample_rate;
                match r.read_dec_packet_itl() {
                    Ok(Some(p)) => {
                        let frames = p.len() / ch.max(1);
                        let mut l = Vec::with_capacity(frames);
                        let mut rr = Vec::with_capacity(frames);
                        for f in 0..frames {
                            let a = p[f * ch] as f32 / 32768.0;
                            let b = if ch > 1 { p[f * ch + 1] as f32 / 32768.0 } else { a };
                            l.push(a);
                            rr.push(b);
                        }
                        let l = resample(&l, sr, rate);
                        let rr = resample(&rr, sr, rate);
                        let mut chunk = Vec::with_capacity(l.len() * 2);
                        for i in 0..l.len() {
                            let g = if fade_in > 0 {
                                fade_in -= 1;
                                1.0 - fade_in as f32 / rate as f32
                            } else {
                                1.0
                            };
                            chunk.push(l[i] * g);
                            chunk.push(rr[i] * g);
                        }
                        // 曲が変わったら古い塊は送らない
                        if out.send(chunk).is_err() {
                            return;
                        }
                    }
                    _ => {
                        // 終わったら頭から（ループ）
                        reader = None;
                    }
                }
            }
        })
        .unwrap();
    tx
}

fn build<T>(dev: &cpal::Device, cfg: cpal::StreamConfig, channels: usize, rx: Receiver<Cmd>, mrx: Receiver<Vec<f32>>) -> Option<cpal::Stream>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    let mut voices: Vec<Voice> = Vec::with_capacity(MAX_VOICES);
    let mut music: Vec<f32> = Vec::new();
    let mut mpos = 0usize;
    let mut duck = 1.0f32;
    let mut duck_target = 1.0f32;
    let mut duck_time = 0.0f32;
    let music_vol = 0.55f32;
    let rate = cfg.sample_rate as f32;
    let stream = dev
        .build_output_stream(
            cfg,
            move |out: &mut [T], _| {
                while let Ok(c) = rx.try_recv() {
                    match c {
                        Cmd::Play { data, vol, rate, pan } => {
                            if voices.len() >= MAX_VOICES {
                                // 一番進んだ（終わりかけの）音をやめる
                                if let Some((k, _)) = voices.iter().enumerate().max_by(|a, b| (a.1.pos / a.1.data.len() as f32).partial_cmp(&(b.1.pos / b.1.data.len() as f32)).unwrap()) {
                                    voices.swap_remove(k);
                                }
                            }
                            let a = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
                            voices.push(Voice { data, pos: 0.0, rate, l: vol * a.cos() * 1.41, r: vol * a.sin() * 1.41 });
                        }
                        Cmd::Duck { amount, secs } => {
                            duck_target = duck_target.min(amount);
                            duck_time = duck_time.max(secs);
                        }
                    }
                }
                for frame in out.chunks_mut(channels) {
                    let (mut l, mut r) = (0.0f32, 0.0f32);
                    voices.retain_mut(|v| {
                        let i = v.pos as usize;
                        if i + 1 >= v.data.len() {
                            return false;
                        }
                        let t = v.pos - i as f32;
                        let s = v.data[i] + (v.data[i + 1] - v.data[i]) * t;
                        l += s * v.l;
                        r += s * v.r;
                        v.pos += v.rate;
                        true
                    });
                    // 曲
                    if mpos + 1 >= music.len() {
                        if let Ok(c) = mrx.try_recv() {
                            music = c;
                            mpos = 0;
                        }
                    }
                    if mpos + 1 < music.len() {
                        l += music[mpos] * music_vol * duck;
                        r += music[mpos + 1] * music_vol * duck;
                        mpos += 2;
                    }
                    // ダッキングを戻す
                    if duck_time > 0.0 {
                        duck_time -= 1.0 / rate;
                        duck += (duck_target - duck) * 0.002;
                    } else {
                        duck_target = 1.0;
                        duck += (1.0 - duck) * 0.0004;
                    }
                    // 柔らかいリミッター
                    let l = (l * 0.9).tanh();
                    let r = (r * 0.9).tanh();
                    for (c, s) in frame.iter_mut().enumerate() {
                        *s = T::from_sample(if c % 2 == 0 { l } else { r });
                    }
                }
            },
            |e| eprintln!("音のエラー: {e}"),
            None,
        )
        .ok()?;
    Some(stream)
}
