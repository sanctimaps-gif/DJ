use crate::rt::{AudioEngine, FromF32, Routing};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type SharedEngine = Arc<Mutex<AudioEngine>>;

pub const COMMON_RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];

#[derive(Clone, Debug, Serialize)]
pub struct DeviceInfo {
    pub host: String,
    pub name: String,
    pub max_channels: u16,
    pub sample_rates: Vec<u32>,
    pub default_sample_rate: u32,
    pub buffer_min: Option<u32>,
    pub buffer_max: Option<u32>,
    pub is_default: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum CueRouting {
    /// No independent headphone output.
    #[default]
    None,
    /// Cue on other channels of the master device (multichannel interface).
    SameDevice { left: usize, right: usize },
    /// Cue on a second device (e.g. USB headphone adapter). Clocks are not
    /// shared: drift is compensated by dropping / repeating frames.
    Device { host: Option<String>, device: String, left: usize, right: usize },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AudioConfig {
    pub host: Option<String>,
    pub device: Option<String>,
    pub sample_rate: Option<u32>,
    pub buffer_size: Option<u32>,
    pub master_left: usize,
    pub master_right: usize,
    pub cue: CueRouting,
    /// Force the silent null backend (tests / headless).
    pub null: bool,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self { host: None, device: None, sample_rate: None, buffer_size: None, master_left: 0, master_right: 1, cue: CueRouting::None, null: false }
    }
}

#[derive(Clone, Debug, Serialize, Default)]
pub struct ActiveAudio {
    pub backend: String,
    pub host: String,
    pub device: String,
    pub sample_rate: u32,
    pub buffer_size: Option<u32>,
    pub channels: u16,
    pub latency_ms: f32,
    pub sample_format: String,
    /// Whether an independent headphone (cue) output is actually running.
    pub cue_available: bool,
    pub cue_device: String,
    /// Human-readable explanation when cue isn't available.
    pub cue_message: String,
}

pub fn host_name(id: cpal::HostId) -> String {
    id.name().to_string()
}

fn find_host(name: Option<&str>) -> cpal::Host {
    if let Some(n) = name {
        for id in cpal::available_hosts() {
            if id.name().eq_ignore_ascii_case(n) {
                if let Ok(h) = cpal::host_from_id(id) {
                    return h;
                }
            }
        }
    }
    cpal::default_host()
}

/// Lists output devices of every available host API.
pub fn list_devices() -> Vec<DeviceInfo> {
    let mut out = Vec::new();
    for id in cpal::available_hosts() {
        let Ok(host) = cpal::host_from_id(id) else { continue };
        let default_name = host.default_output_device().and_then(|d| d.name().ok());
        let Ok(devs) = host.output_devices() else { continue };
        for d in devs {
            let Ok(name) = d.name() else { continue };
            let mut max_ch = 0u16;
            let mut rates: Vec<u32> = Vec::new();
            let (mut bmin, mut bmax) = (None, None);
            if let Ok(cfgs) = d.supported_output_configs() {
                for c in cfgs {
                    max_ch = max_ch.max(c.channels());
                    for r in COMMON_RATES {
                        if r >= c.min_sample_rate().0 && r <= c.max_sample_rate().0 && !rates.contains(&r) {
                            rates.push(r);
                        }
                    }
                    if let cpal::SupportedBufferSize::Range { min, max } = c.buffer_size() {
                        bmin = Some(bmin.map_or(*min, |m: u32| m.min(*min)));
                        bmax = Some(bmax.map_or(*max, |m: u32| m.max(*max)));
                    }
                }
            }
            rates.sort();
            let default_sr = d.default_output_config().map(|c| c.sample_rate().0).unwrap_or(48_000);
            out.push(DeviceInfo {
                host: host_name(id),
                is_default: default_name.as_deref() == Some(name.as_str()),
                name,
                max_channels: max_ch,
                sample_rates: rates,
                default_sample_rate: default_sr,
                buffer_min: bmin,
                buffer_max: bmax,
            });
        }
    }
    out
}

fn find_device(host: &cpal::Host, name: Option<&str>) -> Option<cpal::Device> {
    match name {
        Some(n) => host.output_devices().ok()?.find(|d| d.name().map(|x| x == n).unwrap_or(false)),
        None => host.default_output_device(),
    }
}

/// Picks the sample rate the stream will actually use (before building the engine).
pub fn resolve_sample_rate(cfg: &AudioConfig) -> u32 {
    if cfg.null {
        return cfg.sample_rate.unwrap_or(48_000);
    }
    let host = find_host(cfg.host.as_deref());
    let Some(dev) = find_device(&host, cfg.device.as_deref()) else { return cfg.sample_rate.unwrap_or(48_000) };
    let default = dev.default_output_config().map(|c| c.sample_rate().0).unwrap_or(48_000);
    match cfg.sample_rate {
        Some(sr) => {
            let ok = dev
                .supported_output_configs()
                .map(|mut it| it.any(|c| sr >= c.min_sample_rate().0 && sr <= c.max_sample_rate().0))
                .unwrap_or(false);
            if ok { sr } else { default }
        }
        None => default,
    }
}

/// Owns the running streams (must stay on the thread that created them).
pub struct RunningOutput {
    _streams: Vec<cpal::Stream>,
    null_stop: Option<Arc<AtomicBool>>,
    null_thread: Option<std::thread::JoinHandle<()>>,
    pub failed: Arc<AtomicBool>,
    pub info: ActiveAudio,
}

impl Drop for RunningOutput {
    fn drop(&mut self) {
        if let Some(s) = &self.null_stop {
            s.store(true, Ordering::SeqCst);
        }
        if let Some(t) = self.null_thread.take() {
            let _ = t.join();
        }
    }
}

fn err_fn(failed: Arc<AtomicBool>, what: &'static str) -> impl FnMut(cpal::StreamError) + Send + 'static {
    move |e| {
        log::error!("{what} stream error: {e}");
        if matches!(e, cpal::StreamError::DeviceNotAvailable) {
            failed.store(true, Ordering::SeqCst);
        } else {
            // Backend-specific errors (xruns are reported here on some hosts) are
            // logged; repeated fatal errors also mark the stream as failed.
            if format!("{e}").to_lowercase().contains("disconnect") {
                failed.store(true, Ordering::SeqCst);
            }
        }
    }
}

fn build_master<T>(
    dev: &cpal::Device,
    config: &cpal::StreamConfig,
    engine: SharedEngine,
    routing: Routing,
    mut cue_tx: Option<rtrb::Producer<[f32; 2]>>,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + FromF32 + Send + 'static,
{
    let channels = config.channels as usize;
    dev.build_output_stream::<T, _, _>(
        config,
        move |out: &mut [T], _info| {
            let t0 = Instant::now();
            match engine.try_lock() {
                Ok(mut e) => {
                    e.render_interleaved(out, channels, &routing, cue_tx.as_mut());
                    let frames = out.len() / channels.max(1);
                    e.update_load(t0.elapsed().as_secs_f64(), frames);
                }
                Err(_) => {
                    for v in out.iter_mut() {
                        *v = T::from_f32(0.0);
                    }
                }
            }
        },
        err_fn(failed, "master"),
        None,
    )
}

fn build_cue<T>(
    dev: &cpal::Device,
    config: &cpal::StreamConfig,
    mut rx: rtrb::Consumer<[f32; 2]>,
    left: usize,
    right: usize,
    failed: Arc<AtomicBool>,
) -> Result<cpal::Stream, cpal::BuildStreamError>
where
    T: cpal::SizedSample + FromF32 + Send + 'static,
{
    let channels = config.channels as usize;
    let target_fill = 2_048usize;
    dev.build_output_stream::<T, _, _>(
        config,
        move |out: &mut [T], _| {
            for v in out.iter_mut() {
                *v = T::from_f32(0.0);
            }
            let frames = out.len() / channels.max(1);
            // Drift compensation: drop frames when the queue grows too much.
            while rx.slots() > target_fill * 2 {
                let _ = rx.pop();
            }
            for f in 0..frames {
                if let Ok(s) = rx.pop() {
                    if left < channels {
                        out[f * channels + left] = T::from_f32(s[0]);
                    }
                    if right < channels {
                        out[f * channels + right] = T::from_f32(s[1]);
                    }
                }
            }
        },
        err_fn(failed, "cue"),
        None,
    )
}

fn stream_config(dev: &cpal::Device, sr: u32, buffer: Option<u32>, min_channels: u16) -> anyhow::Result<(cpal::StreamConfig, cpal::SampleFormat, Option<u32>)> {
    let mut best: Option<cpal::SupportedStreamConfigRange> = None;
    for c in dev.supported_output_configs()? {
        if sr < c.min_sample_rate().0 || sr > c.max_sample_rate().0 {
            continue;
        }
        let score = |c: &cpal::SupportedStreamConfigRange| -> i32 {
            let fmt = match c.sample_format() {
                cpal::SampleFormat::F32 => 30,
                cpal::SampleFormat::I32 => 20,
                cpal::SampleFormat::I16 => 10,
                cpal::SampleFormat::U16 => 5,
                _ => -100,
            };
            let ch = if c.channels() >= min_channels { 100 } else { 0 };
            fmt + ch - (c.channels() as i32 - min_channels as i32).abs()
        };
        if best.as_ref().map(|b| score(&c) > score(b)).unwrap_or(true) {
            best = Some(c);
        }
    }
    let range = best.ok_or_else(|| anyhow::anyhow!("device does not support {sr} Hz"))?;
    let fmt = range.sample_format();
    let buf = match (buffer, range.buffer_size()) {
        (Some(b), cpal::SupportedBufferSize::Range { min, max }) => Some(b.clamp(*min, *max)),
        (Some(b), cpal::SupportedBufferSize::Unknown) => Some(b),
        (None, _) => None,
    };
    let cfg = cpal::StreamConfig {
        channels: range.channels(),
        sample_rate: cpal::SampleRate(sr),
        buffer_size: match buf {
            Some(b) => cpal::BufferSize::Fixed(b),
            None => cpal::BufferSize::Default,
        },
    };
    Ok((cfg, fmt, buf))
}

macro_rules! by_format {
    ($fmt:expr, $f:ident, $($args:expr),*) => {
        match $fmt {
            cpal::SampleFormat::F32 => $f::<f32>($($args),*),
            cpal::SampleFormat::I16 => $f::<i16>($($args),*),
            cpal::SampleFormat::I32 => $f::<i32>($($args),*),
            cpal::SampleFormat::U16 => $f::<u16>($($args),*),
            other => return Err(anyhow::anyhow!("unsupported sample format {other:?}")),
        }
    };
}

/// Opens the master (and optional cue) streams for an engine running at
/// `engine_sr`. The device must support that rate (see `resolve_sample_rate`).
pub fn open_output(engine: SharedEngine, cfg: &AudioConfig, engine_sr: u32) -> anyhow::Result<RunningOutput> {
    if cfg.null {
        return Ok(open_null(engine, engine_sr, cfg.buffer_size.unwrap_or(256), true));
    }
    let host = find_host(cfg.host.as_deref());
    let dev = find_device(&host, cfg.device.as_deref()).ok_or_else(|| anyhow::anyhow!("audio device not found: {}", cfg.device.as_deref().unwrap_or("(default)")))?;
    let dev_name = dev.name().unwrap_or_default();
    let mut need_ch = (cfg.master_left.max(cfg.master_right) + 1) as u16;
    if let CueRouting::SameDevice { left, right } = cfg.cue {
        need_ch = need_ch.max((left.max(right) + 1) as u16);
    }
    let (mut scfg, fmt, buf) = stream_config(&dev, engine_sr, cfg.buffer_size, need_ch)?;
    let failed = Arc::new(AtomicBool::new(false));
    let mut info = ActiveAudio {
        backend: "cpal".into(),
        host: host_name(host.id()),
        device: dev_name.clone(),
        sample_rate: engine_sr,
        buffer_size: buf,
        channels: scfg.channels,
        latency_ms: buf.map(|b| b as f32 / engine_sr as f32 * 1000.0).unwrap_or(0.0),
        sample_format: format!("{fmt:?}"),
        ..Default::default()
    };

    let mut routing = Routing { master: (cfg.master_left, cfg.master_right), cue: None };
    let mut cue_stream: Option<cpal::Stream> = None;
    let mut cue_tx: Option<rtrb::Producer<[f32; 2]>> = None;
    match &cfg.cue {
        CueRouting::None => {
            info.cue_message = "Aucune sortie casque indépendante configurée : la préécoute (PFL) n'est pas disponible.".into();
        }
        CueRouting::SameDevice { left, right } => {
            if (*left.max(right) as u16) < scfg.channels && left != &cfg.master_left && right != &cfg.master_right {
                routing.cue = Some((*left, *right));
                info.cue_available = true;
                info.cue_device = format!("{dev_name} (canaux {}-{})", left + 1, right + 1);
            } else {
                info.cue_message = format!(
                    "Le périphérique « {dev_name} » n'a que {} canaux : impossible d'envoyer la préécoute sur les canaux {}-{}.",
                    scfg.channels,
                    left + 1,
                    right + 1
                );
            }
        }
        CueRouting::Device { host: h, device, left, right } => {
            let ch = find_host(h.as_deref());
            match find_device(&ch, Some(device)) {
                Some(cdev) if cdev.name().ok().as_deref() != Some(dev_name.as_str()) => {
                    let need = (left.max(right) + 1) as u16;
                    match stream_config(&cdev, engine_sr, cfg.buffer_size, need) {
                        Ok((ccfg, cfmt, _)) => {
                            let (tx, rx) = rtrb::RingBuffer::<[f32; 2]>::new(16_384);
                            let r = by_format!(cfmt, build_cue, &cdev, &ccfg, rx, *left, *right, failed.clone());
                            match r {
                                Ok(s) => {
                                    cue_stream = Some(s);
                                    cue_tx = Some(tx);
                                    info.cue_available = true;
                                    info.cue_device = device.clone();
                                }
                                Err(e) => info.cue_message = format!("Impossible d'ouvrir la sortie casque « {device} » : {e}"),
                            }
                        }
                        Err(e) => info.cue_message = format!("La sortie casque « {device} » ne supporte pas {engine_sr} Hz : {e}"),
                    }
                }
                Some(_) => info.cue_message = "La sortie casque doit être un périphérique différent de la sortie Master.".into(),
                None => info.cue_message = format!("Sortie casque introuvable : {device}"),
            }
        }
    }

    let build = |scfg: &cpal::StreamConfig, cue_tx: Option<rtrb::Producer<[f32; 2]>>| -> anyhow::Result<cpal::Stream> {
        Ok(by_format!(fmt, build_master, &dev, scfg, engine.clone(), routing, cue_tx, failed.clone())?)
    };
    let master = match build(&scfg, cue_tx) {
        Ok(s) => s,
        Err(e) if buf.is_some() => {
            log::warn!("fixed buffer rejected ({e}); retrying with the default buffer size");
            scfg.buffer_size = cpal::BufferSize::Default;
            info.buffer_size = None;
            info.latency_ms = 0.0;
            // The cue producer was moved into the failed closure; rebuild cue too.
            if cue_stream.is_some() {
                cue_stream = None;
                info.cue_available = false;
                info.cue_message = "Sortie casque désactivée après un repli de configuration ; reconfigurez-la.".into();
            }
            build(&scfg, None)?
        }
        Err(e) => return Err(e),
    };
    master.play()?;
    let mut streams = vec![master];
    if let Some(c) = cue_stream {
        c.play()?;
        streams.push(c);
    }
    Ok(RunningOutput { _streams: streams, null_stop: None, null_thread: None, failed, info })
}

/// Silent backend: renders in real time (or as fast as possible) without a
/// device. Used when no audio hardware is available and in CI.
pub fn open_null(engine: SharedEngine, sr: u32, buffer: u32, realtime: bool) -> RunningOutput {
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let buffer = buffer.clamp(32, 4096) as usize;
    let t = std::thread::Builder::new()
        .name("nexus-null-audio".into())
        .spawn(move || {
            let mut out = vec![0.0f32; buffer * 2];
            let period = Duration::from_secs_f64(buffer as f64 / sr as f64);
            let mut next = Instant::now();
            let routing = Routing::default();
            while !s2.load(Ordering::Relaxed) {
                let t0 = Instant::now();
                if let Ok(mut e) = engine.try_lock() {
                    e.render_interleaved(&mut out, 2, &routing, None);
                    e.update_load(t0.elapsed().as_secs_f64(), buffer);
                }
                if realtime {
                    next += period;
                    let now = Instant::now();
                    if next > now {
                        std::thread::sleep(next - now);
                    } else {
                        next = now;
                    }
                }
            }
        })
        .expect("spawn null audio thread");
    RunningOutput {
        _streams: vec![],
        null_stop: Some(stop),
        null_thread: Some(t),
        failed: Arc::new(AtomicBool::new(false)),
        info: ActiveAudio {
            backend: "null".into(),
            host: "Null".into(),
            device: "Sortie silencieuse (aucun périphérique)".into(),
            sample_rate: sr,
            buffer_size: Some(buffer as u32),
            channels: 2,
            latency_ms: buffer as f32 / sr as f32 * 1000.0,
            sample_format: "F32".into(),
            cue_available: false,
            cue_device: String::new(),
            cue_message: "Sortie silencieuse : aucune préécoute.".into(),
        },
    }
}

// ---------------------------------------------------------------------------
// Device thread
// ---------------------------------------------------------------------------

pub enum DeviceRequest {
    Open { engine: SharedEngine, cfg: AudioConfig, sr: u32, reply: crossbeam_channel::Sender<Result<ActiveAudio, String>> },
    Close { reply: crossbeam_channel::Sender<()> },
    /// Returns true if the running stream reported a fatal error.
    CheckFailed { reply: crossbeam_channel::Sender<bool> },
}

/// Thread owning the (non-`Send`) CPAL streams.
pub struct DeviceThread {
    tx: crossbeam_channel::Sender<DeviceRequest>,
}

impl DeviceThread {
    pub fn spawn() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded::<DeviceRequest>();
        std::thread::Builder::new()
            .name("nexus-audio-devices".into())
            .spawn(move || {
                let mut current: Option<RunningOutput> = None;
                for req in rx {
                    match req {
                        DeviceRequest::Open { engine, cfg, sr, reply } => {
                            current = None; // stop the old stream first
                            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| open_output(engine, &cfg, sr)));
                            let res = match r {
                                Ok(Ok(o)) => {
                                    let info = o.info.clone();
                                    current = Some(o);
                                    Ok(info)
                                }
                                Ok(Err(e)) => Err(e.to_string()),
                                Err(_) => Err("audio backend panicked while opening the device".into()),
                            };
                            let _ = reply.send(res);
                        }
                        DeviceRequest::Close { reply } => {
                            current = None;
                            let _ = reply.send(());
                        }
                        DeviceRequest::CheckFailed { reply } => {
                            let _ = reply.send(current.as_ref().map(|c| c.failed.load(Ordering::SeqCst)).unwrap_or(false));
                        }
                    }
                }
            })
            .expect("spawn device thread");
        Self { tx }
    }

    pub fn open(&self, engine: SharedEngine, cfg: AudioConfig, sr: u32) -> Result<ActiveAudio, String> {
        let (rtx, rrx) = crossbeam_channel::bounded(1);
        self.tx.send(DeviceRequest::Open { engine, cfg, sr, reply: rtx }).map_err(|e| e.to_string())?;
        rrx.recv_timeout(Duration::from_secs(15)).map_err(|_| "timeout opening audio device".to_string())?
    }

    pub fn close(&self) {
        let (rtx, rrx) = crossbeam_channel::bounded(1);
        if self.tx.send(DeviceRequest::Close { reply: rtx }).is_ok() {
            let _ = rrx.recv_timeout(Duration::from_secs(5));
        }
    }

    pub fn failed(&self) -> bool {
        let (rtx, rrx) = crossbeam_channel::bounded(1);
        if self.tx.send(DeviceRequest::CheckFailed { reply: rtx }).is_err() {
            return false;
        }
        rrx.recv_timeout(Duration::from_secs(2)).unwrap_or(false)
    }
}
