//! Control thread: the bridge between IPC requests and the real-time engine.
//!
//! Threads:
//! * stdin reader → `Msg::Request`
//! * control loop (this module) — owns the engine command producer, drains
//!   status / RT events at ~30 Hz, handles requests
//! * library thread (SQLite), analysis workers, loader threads
//! * device thread (CPAL streams), volume watcher, MIDI callbacks
//! * stdout writer

mod handlers;
pub mod jobs;
pub mod libthread;
pub mod out;

use crate::audio::{self, ActiveAudio, AudioConfig, DeviceThread, SharedEngine};
use crate::midi::{MappingEntry, MidiManager};
use crate::protocol::{self, Request};
use crate::rt::{self, AudioEngine, Command, EngineHandles, EngineStatus, RtEvent, TrackBuffer, NUM_DECKS};
use crossbeam_channel::{Receiver, Sender};
use jobs::{AnalysisQueue, LoadReady};
use libthread::LibHandle;
use nexus_analysis::AnalysisOptions;
use nexus_library::{AnalysisRecord, HotCue, Library, TrackRow};
use out::Out;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const HOT_CUE_COLORS: [&str; rt::NUM_HOT_CUES] = ["#ef4444", "#f97316", "#eab308", "#22c55e", "#14b8a6", "#3b82f6", "#8b5cf6", "#ec4899"];

pub enum Msg {
    Request(Request),
    BadLine(String),
    StdinClosed,
    LoadReady(Box<LoadReady>),
    LoadFailed { deck: usize, load_id: u64, code: String, message: String },
    DeckAnalyzed { deck: usize, load_id: u64, analysis: AnalysisRecord, row: Box<TrackRow> },
    AnalysisDone { track_id: i64, ok: bool, error: Option<String>, remaining: usize },
    Midi { port: String, bytes: Vec<u8> },
    Volumes(Value),
}

#[derive(Clone, Debug)]
pub struct Options {
    pub data_dir: PathBuf,
    pub force_null_audio: bool,
    pub watch_volumes: bool,
    pub midi: bool,
    pub analysis_workers: usize,
}

#[derive(Default)]
struct DeckCtl {
    load_id: u64,
    track_id: i64,
    track: Option<Arc<TrackBuffer>>,
    cancel: Arc<AtomicBool>,
    hot_cues: Vec<HotCue>,
    row: Option<TrackRow>,
    loading: bool,
}

/// Sensitivity of the controller's jogs / encoders and tempo pickup.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MidiOptions {
    /// Multiplier when the jog is turned by its edge (pitch bend).
    pub bend: f64,
    /// Multiplier when the platter is touched (scratch); 1 = vinyl-accurate.
    pub scratch: f64,
    /// Browse encoder: rows per click.
    pub browse: f64,
    /// Tempo fader soft takeover after SYNC / mouse.
    pub pickup: bool,
}

impl Default for MidiOptions {
    fn default() -> Self {
        Self { bend: 2.5, scratch: 1.0, browse: 1.0, pickup: true }
    }
}

pub struct Controller {
    opts: Options,
    out: Out,
    tx: Sender<Msg>,
    lib: LibHandle,
    analysis: AnalysisQueue,
    engine: SharedEngine,
    handles: EngineHandles,
    engine_sr: u32,
    device: DeviceThread,
    audio_cfg: AudioConfig,
    audio_info: ActiveAudio,
    audio_fallback: bool,
    last_device_check: Instant,
    decks: [DeckCtl; NUM_DECKS],
    next_load_id: u64,
    last_status: Option<EngineStatus>,
    /// Idempotent setter commands replayed after an engine rebuild.
    replay: BTreeMap<String, (String, Value)>,
    midi: Option<MidiManager>,
    midi_map: Vec<MappingEntry>,
    midi_learn: bool,
    last_midi_scan: Instant,
    session: i64,
    shutdown: bool,
    analysis_opts: AnalysisOptions,
    fx_state: [[FxState; rt::FX_SLOTS]; NUM_DECKS],
    recording: Option<Recording>,
    /// Last LSB of 14-bit controls, keyed by (channel, msb cc).
    cc_lsb: std::collections::HashMap<(u8, u8), u8>,
    midi_profile: String,
    pickup: crate::midi::Pickup,
    /// Controller sensitivity options (set by the UI with `midi.options`).
    pub(crate) midi_opts: MidiOptions,
    pub(crate) jog_touched: [bool; NUM_DECKS],
    pub(crate) midi_monitor: bool,
    led_refresh: Instant,
    vu_at: Instant,
    vu_sent: [i32; NUM_DECKS],
    started: Instant,
    /// LED state last sent to the controller, keyed by (channel, note).
    leds: std::collections::HashMap<(u8, u8), bool>,
}

struct Recording {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<anyhow::Result<u64>>,
    path: PathBuf,
    started: Instant,
}

/// Writes interleaved stereo f32 frames to a 32-bit float WAV file.
fn wav_writer(path: PathBuf, sr: u32, mut rx: rtrb::Consumer<f32>, stop: Arc<AtomicBool>) -> anyhow::Result<u64> {
    use std::io::{Seek, SeekFrom, Write};
    let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
    let header = |data: u32| -> Vec<u8> {
        let mut h = Vec::with_capacity(44);
        h.extend_from_slice(b"RIFF");
        h.extend_from_slice(&(36 + data).to_le_bytes());
        h.extend_from_slice(b"WAVEfmt ");
        h.extend_from_slice(&16u32.to_le_bytes());
        h.extend_from_slice(&3u16.to_le_bytes()); // IEEE float
        h.extend_from_slice(&2u16.to_le_bytes());
        h.extend_from_slice(&sr.to_le_bytes());
        h.extend_from_slice(&(sr * 8).to_le_bytes());
        h.extend_from_slice(&8u16.to_le_bytes());
        h.extend_from_slice(&32u16.to_le_bytes());
        h.extend_from_slice(b"data");
        h.extend_from_slice(&data.to_le_bytes());
        h
    };
    f.write_all(&header(0))?;
    let mut bytes: u64 = 0;
    loop {
        let mut wrote = false;
        while let Ok(v) = rx.pop() {
            f.write_all(&v.to_le_bytes())?;
            bytes += 4;
            wrote = true;
        }
        if !wrote {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
    }
    f.flush()?;
    let mut file = f.into_inner().map_err(|e| anyhow::anyhow!("{e}"))?;
    file.seek(SeekFrom::Start(0))?;
    file.write_all(&header(bytes.min(u32::MAX as u64 - 64) as u32))?;
    Ok(bytes / 8)
}

#[derive(Clone, Copy)]
struct FxState {
    kind: nexus_dsp::EffectKind,
    on: bool,
    params: nexus_dsp::EffectParams,
}

impl Default for FxState {
    fn default() -> Self {
        Self { kind: nexus_dsp::EffectKind::None, on: false, params: Default::default() }
    }
}

fn spawn_stdin_reader<R: BufRead + Send + 'static>(input: R, tx: Sender<Msg>) {
    std::thread::Builder::new()
        .name("nexus-ipc-in".into())
        .spawn(move || {
            for line in input.lines() {
                match line {
                    Ok(l) if l.trim().is_empty() => continue,
                    Ok(l) => match protocol::parse_request(&l) {
                        Ok(r) => {
                            let _ = tx.send(Msg::Request(r));
                        }
                        Err(e) => {
                            let _ = tx.send(Msg::BadLine(e.message));
                        }
                    },
                    Err(_) => break,
                }
            }
            let _ = tx.send(Msg::StdinClosed);
        })
        .expect("spawn stdin reader");
}

fn spawn_volume_watcher(lib: LibHandle, tx: Sender<Msg>, stop: Arc<AtomicBool>) {
    std::thread::Builder::new()
        .name("nexus-volumes".into())
        .spawn(move || {
            let mut first = true;
            while !stop.load(Ordering::Relaxed) {
                let vols = nexus_library::volumes::list_volumes();
                let r = lib.wait(move |l| l.sync_volumes(&vols).map(|c| (c, vols)));
                if let Ok(Ok((changes, vols))) = r {
                    if first || !changes.mounted.is_empty() || !changes.unmounted.is_empty() {
                        let _ = tx.send(Msg::Volumes(json!({
                            "volumes": vols,
                            "mounted": if first { vec![] } else { changes.mounted.clone() },
                            "unmounted": changes.unmounted,
                            "tracks_restored": changes.tracks_restored,
                            "tracks_unavailable": changes.tracks_unavailable,
                            "initial": first,
                        })));
                    }
                }
                first = false;
                for _ in 0..20 {
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        })
        .expect("spawn volume watcher");
}

impl Controller {
    pub fn run<R: BufRead + Send + 'static, W: std::io::Write + Send + 'static>(opts: Options, input: R, output: W) -> anyhow::Result<()> {
        let (out, out_thread) = Out::spawn(output);
        let (tx, rx) = crossbeam_channel::unbounded::<Msg>();
        std::fs::create_dir_all(&opts.data_dir)?;
        let lib = Library::open(&opts.data_dir.join("library.db"), &opts.data_dir.join("cache"))?;
        let settings = lib.all_settings().unwrap_or_default();
        auto_backup(&lib, &opts.data_dir, &settings);
        let lib = LibHandle::spawn(lib);

        let mut analysis_opts = AnalysisOptions::default();
        if let Some(v) = settings.get("analysis.bpm_min").and_then(|v| v.as_f64()) {
            analysis_opts.bpm_min = v.clamp(40.0, 200.0);
        }
        if let Some(v) = settings.get("analysis.bpm_max").and_then(|v| v.as_f64()) {
            analysis_opts.bpm_max = v.clamp(analysis_opts.bpm_min + 20.0, 250.0);
        }
        let analysis = AnalysisQueue::spawn(opts.analysis_workers, lib.clone(), tx.clone(), analysis_opts.clone());

        let mut audio_cfg: AudioConfig = settings.get("audio.config").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default();
        if opts.force_null_audio {
            audio_cfg.null = true;
        }
        let sr = audio::resolve_sample_rate(&audio_cfg);
        let (engine, handles) = AudioEngine::new(sr);
        let engine: SharedEngine = Arc::new(Mutex::new(engine));
        let device = DeviceThread::spawn();

        let mut c = Controller {
            opts: opts.clone(),
            out: out.clone(),
            tx: tx.clone(),
            lib: lib.clone(),
            analysis,
            engine,
            handles,
            engine_sr: sr,
            device,
            audio_cfg: audio_cfg.clone(),
            audio_info: ActiveAudio::default(),
            audio_fallback: false,
            last_device_check: Instant::now(),
            decks: Default::default(),
            next_load_id: 1,
            last_status: None,
            replay: BTreeMap::new(),
            midi: None,
            midi_map: settings.get("midi.mapping").and_then(|v| serde_json::from_value(v.clone()).ok()).unwrap_or_default(),
            midi_learn: false,
            last_midi_scan: Instant::now() - Duration::from_secs(60),
            session: nexus_library::now(),
            shutdown: false,
            analysis_opts,
            fx_state: Default::default(),
            recording: None,
            cc_lsb: Default::default(),
            midi_profile: String::new(),
            pickup: Default::default(),
            midi_opts: Default::default(),
            jog_touched: [false; NUM_DECKS],
            midi_monitor: false,
            led_refresh: Instant::now(),
            vu_at: Instant::now(),
            vu_sent: [-10; NUM_DECKS],
            started: Instant::now(),
            leds: Default::default(),
        };
        c.open_audio(audio_cfg);
        if opts.midi {
            c.midi = Some(MidiManager::new());
            c.scan_midi();
        }
        let stop = Arc::new(AtomicBool::new(false));
        if opts.watch_volumes {
            spawn_volume_watcher(lib.clone(), tx.clone(), stop.clone());
        }
        spawn_stdin_reader(input, tx.clone());

        let stats = lib.wait(|l| l.stats().ok()).ok().flatten();
        out.event(
            "ready",
            json!({"version": VERSION, "protocol": protocol::PROTOCOL_VERSION, "audio": c.audio_info, "library": stats,
                   "data_dir": opts.data_dir, "midi_ports": c.midi.as_ref().map(|m| m.connected()).unwrap_or_default()}),
        );
        c.event_loop(rx);
        stop.store(true, Ordering::SeqCst);
        c.device.close();
        drop(c);
        drop(out);
        let _ = out_thread.join();
        Ok(())
    }

    fn event_loop(&mut self, rx: Receiver<Msg>) {
        let ticker = crossbeam_channel::tick(Duration::from_millis(33));
        while !self.shutdown {
            crossbeam_channel::select! {
                recv(rx) -> m => match m {
                    Ok(m) => self.handle_msg(m),
                    Err(_) => break,
                },
                recv(ticker) -> _ => self.tick(),
            }
        }
    }

    fn handle_msg(&mut self, m: Msg) {
        match m {
            Msg::Request(r) => {
                let id = r.id;
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.handle_request(r)));
                match res {
                    Ok(Some(result)) => self.out.reply(id, result),
                    Ok(None) => {} // answered asynchronously
                    Err(_) => self.out.err(id, &protocol::ProtoError::new("internal", "handler panicked")),
                }
            }
            Msg::BadLine(e) => self.out.event("log", json!({"level": "warn", "message": format!("invalid request: {e}")})),
            Msg::StdinClosed => self.shutdown = true,
            Msg::LoadReady(r) => self.on_load_ready(*r),
            Msg::LoadFailed { deck, load_id, code, message } => {
                if self.decks[deck].load_id == load_id {
                    self.decks[deck].loading = false;
                    self.out.event("deck.load_error", json!({"deck": deck, "load_id": load_id, "code": code, "message": message}));
                }
            }
            Msg::DeckAnalyzed { deck, load_id, analysis, row } => {
                if self.decks[deck].load_id == load_id {
                    let bpm = analysis.effective_bpm().unwrap_or(0.0);
                    let fb = analysis.effective_first_beat().unwrap_or(0.0);
                    self.send(Command::SetBeatGrid { deck, bpm, first_beat: fb });
                    self.decks[deck].row = Some((*row).clone());
                    let wf = self
                        .lib
                        .wait(move |l| l.waveform_cache_path(row.id).ok())
                        .ok()
                        .flatten()
                        .and_then(|p| std::fs::read(p).ok())
                        .map(|b| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, b));
                    self.out.event("deck.analyzed", json!({"deck": deck, "load_id": load_id, "analysis": analysis, "track": self.decks[deck].row, "waveform": wf}));
                }
            }
            Msg::AnalysisDone { track_id, ok, error, remaining } => {
                self.out.event("analysis.done", json!({"track_id": track_id, "ok": ok, "error": error, "remaining": remaining}));
            }
            Msg::Midi { port, bytes } => self.on_midi(&port, &bytes),
            Msg::Volumes(v) => {
                if let Some(un) = v.get("unmounted").and_then(|u| u.as_array()) {
                    for u in un {
                        let mount = u.get("mount_point").and_then(|m| m.as_str()).unwrap_or("");
                        for (d, dc) in self.decks.iter().enumerate() {
                            if let Some(r) = &dc.row {
                                if !mount.is_empty() && r.path.starts_with(mount) {
                                    self.out.event("deck.media_lost", json!({"deck": d, "mount": mount,
                                        "message": "Le support du morceau a été déconnecté : la lecture continue depuis la mémoire."}));
                                }
                            }
                        }
                    }
                }
                self.out.event("volumes.changed", v);
            }
        }
    }

    // ------------------------------------------------------------------ engine plumbing
    pub(crate) fn send(&mut self, c: Command) {
        if self.handles.commands.push(c).is_err() {
            log::warn!("engine command queue full; command dropped");
        }
    }

    fn tick(&mut self) {
        let mut latest = None;
        while let Ok(s) = self.handles.status.pop() {
            latest = Some(s);
        }
        while let Ok(e) = self.handles.events.pop() {
            self.on_rt_event(e);
        }
        while let Ok(g) = self.handles.garbage.pop() {
            drop(g); // large buffers freed here, off the audio thread
        }
        if let Some(s) = latest {
            self.out.event("status", status_json(&s));
            self.last_status = Some(s);
            self.update_leds(&s);
        }
        if self.last_device_check.elapsed() > Duration::from_secs(1) {
            self.last_device_check = Instant::now();
            self.check_device();
        }
        if self.midi.is_some() && self.last_midi_scan.elapsed() > Duration::from_secs(3) {
            self.scan_midi();
        }
    }

    fn on_rt_event(&mut self, e: RtEvent) {
        let tid_for = |decks: &[DeckCtl; NUM_DECKS], deck: usize, load_id: u64| -> Option<i64> {
            let d = &decks[deck];
            (d.load_id == load_id && d.track_id > 0).then_some(d.track_id)
        };
        match e {
            RtEvent::HotCueSet { deck, load_id, slot, position } => {
                if let Some(tid) = tid_for(&self.decks, deck, load_id) {
                    let existing = self.decks[deck].hot_cues.iter().find(|c| c.slot == slot as i64).cloned();
                    let cue = HotCue {
                        slot: slot as i64,
                        position,
                        color: existing.as_ref().map(|c| c.color.clone()).unwrap_or_else(|| HOT_CUE_COLORS[slot % 8].to_string()),
                        name: existing.map(|c| c.name).unwrap_or_default(),
                    };
                    self.decks[deck].hot_cues.retain(|c| c.slot != slot as i64);
                    self.decks[deck].hot_cues.push(cue.clone());
                    self.decks[deck].hot_cues.sort_by_key(|c| c.slot);
                    self.lib.call(move |l| {
                        let _ = l.set_hot_cue(tid, &cue);
                    });
                    self.emit_hot_cues(deck);
                }
            }
            RtEvent::HotCueDeleted { deck, load_id, slot } => {
                if let Some(tid) = tid_for(&self.decks, deck, load_id) {
                    self.decks[deck].hot_cues.retain(|c| c.slot != slot as i64);
                    self.lib.call(move |l| {
                        let _ = l.delete_hot_cue(tid, slot as i64);
                    });
                    self.emit_hot_cues(deck);
                }
            }
            RtEvent::CuePointSet { deck, load_id, position } => {
                if let Some(tid) = tid_for(&self.decks, deck, load_id) {
                    self.lib.call(move |l| {
                        let _ = l.set_cue_point(tid, position);
                    });
                }
            }
            RtEvent::LoopSet { deck, load_id, start, end } => {
                self.out.event("deck.loop", json!({"deck": deck, "load_id": load_id, "start": start, "end": end}));
            }
            RtEvent::TrackEnded { deck, load_id } => self.out.event("deck.ended", json!({"deck": deck, "load_id": load_id})),
            RtEvent::Started { deck, load_id } => {
                if let Some(tid) = tid_for(&self.decks, deck, load_id) {
                    let session = self.session;
                    let name = if deck == 0 { "A" } else { "B" };
                    self.lib.call(move |l| {
                        let _ = l.record_play(tid, name, session);
                    });
                    self.out.event("library.history_changed", json!({"track_id": tid}));
                }
            }
        }
    }

    fn emit_hot_cues(&self, deck: usize) {
        self.out.event("deck.hotcues", json!({"deck": deck, "track_id": self.decks[deck].track_id, "hot_cues": self.decks[deck].hot_cues}));
    }

    // ------------------------------------------------------------------ loading
    pub(crate) fn start_load(&mut self, deck: usize, track_id: Option<i64>, path: Option<String>, start_at: Option<f64>, play: bool) -> u64 {
        self.decks[deck].cancel.store(true, Ordering::SeqCst);
        let cancel = Arc::new(AtomicBool::new(false));
        let load_id = self.next_load_id;
        self.next_load_id += 1;
        self.decks[deck].cancel = cancel.clone();
        self.decks[deck].load_id = load_id;
        self.decks[deck].loading = true;
        let req = jobs::LoadRequest { deck, load_id, track_id, path, sample_rate: self.engine_sr, cancel, start_at, play, opts: self.analysis_opts.clone() };
        let lib = self.lib.clone();
        let tx = self.tx.clone();
        std::thread::Builder::new()
            .name(format!("nexus-load-{deck}"))
            .spawn(move || {
                let tx2 = tx.clone();
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| jobs::run_load(req, lib, tx))).is_err() {
                    let _ = tx2.send(Msg::LoadFailed { deck, load_id, code: "internal".into(), message: "loader panicked".into() });
                }
            })
            .expect("spawn loader");
        self.out.event("deck.loading", json!({"deck": deck, "load_id": load_id, "track_id": track_id}));
        load_id
    }

    fn on_load_ready(&mut self, r: LoadReady) {
        let deck = r.deck;
        if self.decks[deck].load_id != r.load_id || r.track.sample_rate != self.engine_sr {
            if r.track.sample_rate != self.engine_sr && self.decks[deck].load_id == r.load_id {
                // Engine rate changed while decoding: reload.
                self.start_load(deck, Some(r.row.id), None, Some(r.start_at), r.play);
            }
            return;
        }
        let bpm = r.analysis.as_ref().and_then(|a| a.effective_bpm()).or(r.row.bpm).unwrap_or(0.0);
        let fb = r.analysis.as_ref().and_then(|a| a.effective_first_beat()).unwrap_or(0.0);
        let saved_loop = r.loops.iter().find(|l| l.slot == 0).map(|l| (l.start, l.end));
        self.send(Command::Load {
            deck,
            track: r.track.clone(),
            load_id: r.load_id,
            timing: rt::TrackTiming { bpm, first_beat: fb },
            cue_point: r.cue_point,
            hot_cues: jobs::hot_cue_array(&r.hot_cues),
            saved_loop,
            start_at: r.start_at,
            play: r.play,
        });
        let dc = &mut self.decks[deck];
        dc.track = Some(r.track.clone());
        dc.track_id = r.row.id;
        dc.hot_cues = r.hot_cues.clone();
        dc.row = Some(r.row.clone());
        dc.loading = false;
        let wf = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, r.waveform.to_bytes());
        self.out.event(
            "deck.loaded",
            json!({
                "deck": deck, "load_id": r.load_id, "track": r.row, "analysis": r.analysis, "hot_cues": r.hot_cues,
                "loops": r.loops, "cue_point": r.cue_point, "waveform": wf, "duration": r.track.duration(),
                "decode_ms": r.decode_ms as u64, "codec": r.codec, "source_sample_rate": r.source_sample_rate,
                "sample_rate": self.engine_sr,
            }),
        );
    }

    // ------------------------------------------------------------------ audio device
    pub(crate) fn open_audio(&mut self, cfg: AudioConfig) -> ActiveAudio {
        let sr = audio::resolve_sample_rate(&cfg);
        if sr != self.engine_sr {
            self.rebuild_engine(sr);
        }
        let res = self.device.open(self.engine.clone(), cfg.clone(), sr);
        self.audio_cfg = cfg.clone();
        match res {
            Ok(info) => {
                self.audio_fallback = false;
                self.audio_info = info;
                self.out.event("audio.device", json!({"state": "running", "info": self.audio_info}));
            }
            Err(e) => {
                log::error!("audio open failed: {e}");
                self.out.event("audio.device", json!({"state": "error", "message": format!("Impossible d'ouvrir le périphérique audio : {e}")}));
                self.fallback_audio();
            }
        }
        self.audio_info.clone()
    }

    fn fallback_audio(&mut self) {
        self.audio_fallback = true;
        if !self.audio_cfg.null {
            let def = AudioConfig { cue: audio::CueRouting::None, ..Default::default() };
            let sr = audio::resolve_sample_rate(&def);
            if sr != self.engine_sr {
                self.rebuild_engine(sr);
            }
            if let Ok(info) = self.device.open(self.engine.clone(), def, sr) {
                self.audio_info = info;
                self.out.event("audio.device", json!({"state": "fallback", "info": self.audio_info,
                    "message": "Périphérique indisponible : sortie par défaut utilisée."}));
                return;
            }
        }
        let null = AudioConfig { null: true, ..Default::default() };
        let info = self.device.open(self.engine.clone(), null, self.engine_sr).unwrap_or_default();
        self.audio_info = info;
        self.out.event("audio.device", json!({"state": if self.audio_cfg.null { "running" } else { "null" }, "info": self.audio_info,
            "message": if self.audio_cfg.null { "" } else { "Aucun périphérique audio disponible : moteur en sortie silencieuse." }}));
        if self.audio_cfg.null {
            self.audio_fallback = false;
        }
    }

    fn check_device(&mut self) {
        if self.device.failed() {
            self.out.event("audio.device", json!({"state": "lost", "message": "Périphérique audio déconnecté. Tentative de reconnexion…"}));
            let cfg = self.audio_cfg.clone();
            self.open_audio(cfg);
            return;
        }
        if self.audio_fallback && !self.audio_cfg.null {
            // Retry the preferred device when it reappears.
            let wanted = self.audio_cfg.device.clone();
            let present = match &wanted {
                Some(n) => audio::list_devices().iter().any(|d| &d.name == n),
                None => !audio::list_devices().is_empty(),
            };
            if present {
                let cfg = self.audio_cfg.clone();
                self.open_audio(cfg);
            }
        }
    }

    /// Replaces the engine (sample-rate change), preserving deck state.
    fn rebuild_engine(&mut self, sr: u32) {
        log::info!("rebuilding engine at {sr} Hz");
        self.device.close();
        let snapshot = self.last_status;
        let (engine, handles) = AudioEngine::new(sr);
        *self.engine.lock().unwrap() = engine;
        self.handles = handles;
        self.engine_sr = sr;
        // Replay mixer / fx / deck settings.
        let replay: Vec<(String, Value)> = self.replay.values().cloned().collect();
        for (cmd, args) in replay {
            let _ = self.handle_request(Request { id: 0, cmd, args });
        }
        for d in 0..NUM_DECKS {
            if let Some(tid) = self.decks[d].row.as_ref().map(|r| r.id) {
                let (pos, playing) = snapshot.map(|s| (s.decks[d].position, s.decks[d].playing)).unwrap_or((0.0, false));
                self.start_load(d, Some(tid), None, Some(pos), playing);
            }
        }
    }

    // ------------------------------------------------------------------ recording
    pub(crate) fn set_recording(&mut self, on: bool) -> crate::protocol::PResult<Value> {
        if on {
            if let Some(r) = &self.recording {
                return Ok(json!({"recording": true, "path": r.path}));
            }
            let dir = self.opts.data_dir.join("recordings");
            std::fs::create_dir_all(&dir).map_err(|e| crate::protocol::ProtoError::new("io", e.to_string()))?;
            let path = dir.join(format!("NEXUS-DJ-mix-{}.wav", nexus_library::now()));
            let (tx, rx) = rtrb::RingBuffer::<f32>::new((self.engine_sr as usize) * 2 * 4);
            let stop = Arc::new(AtomicBool::new(false));
            let (p2, s2, sr) = (path.clone(), stop.clone(), self.engine_sr);
            let thread = std::thread::Builder::new().name("nexus-recorder".into()).spawn(move || wav_writer(p2, sr, rx, s2)).map_err(|e| crate::protocol::ProtoError::new("io", e.to_string()))?;
            self.send(Command::SetRecorder { tap: Some(tx) });
            self.recording = Some(Recording { stop, thread, path: path.clone(), started: Instant::now() });
            self.out.event("record.state", json!({"recording": true, "path": path}));
            Ok(json!({"recording": true, "path": path}))
        } else {
            let Some(r) = self.recording.take() else { return Ok(json!({"recording": false})) };
            self.send(Command::SetRecorder { tap: None });
            std::thread::sleep(Duration::from_millis(30));
            r.stop.store(true, Ordering::SeqCst);
            let frames = r.thread.join().map_err(|_| crate::protocol::ProtoError::new("internal", "recorder panicked"))?.map_err(crate::protocol::ProtoError::from)?;
            let secs = frames as f64 / self.engine_sr as f64;
            self.out.event("record.state", json!({"recording": false, "path": r.path, "seconds": secs}));
            Ok(json!({"recording": false, "path": r.path, "seconds": secs, "wall_seconds": r.started.elapsed().as_secs_f64()}))
        }
    }

    // ------------------------------------------------------------------ MIDI
    fn scan_midi(&mut self) {
        self.last_midi_scan = Instant::now();
        let tx = self.tx.clone();
        if let Some(m) = self.midi.as_mut() {
            let (added, removed) = m.refresh(move |port, bytes| {
                let _ = tx.send(Msg::Midi { port, bytes });
            });
            for port in &added {
                if let Some(sx) = crate::midi::builtin_init_sysex(port) {
                    m.send(port, &sx);
                }
            }
            if !added.is_empty() {
                self.leds.clear();
            }
            if !added.is_empty() || !removed.is_empty() {
                self.out.event("midi.devices", json!({"connected": m.connected(), "added": added, "removed": removed}));
            }
            // Built-in profile (e.g. Pioneer DDJ-400): always applied to a recognized
            // controller; a personal profile chosen by the user is applied after by the UI.
            for port in &added {
                if let Some((name, map)) = crate::midi::builtin_for(port) {
                    self.midi_map = map;
                    self.midi_profile = name.clone();
                    self.out.event("midi.profile", json!({"name": name, "port": port}));
                }
            }
        }
    }

    /// LED feedback: lights the controller's buttons (and level meters) from the engine status.
    fn update_leds(&mut self, st: &EngineStatus) {
        let Some(m) = self.midi.as_mut() else { return };
        if !m.has_outputs() {
            return;
        }
        // Full refresh every 2 s (lost messages, controller that reset its lights).
        if self.led_refresh.elapsed() > Duration::from_secs(2) {
            self.led_refresh = Instant::now();
            self.leds.clear();
            self.vu_sent = [-10; NUM_DECKS];
        }
        let blink = (self.started.elapsed().as_millis() / 500) % 2 == 0;
        for e in self.midi_map.iter().filter(|e| e.led && e.kind == "note") {
            let parts: Vec<&str> = e.action.split('.').collect();
            if parts.len() < 3 || parts[0] != "deck" {
                continue;
            }
            let deck = if parts[1] == "a" { 0 } else { 1 };
            let d = &st.decks[deck];
            let at_cue = (d.position - d.cue_point).abs() < 0.02;
            let on = match parts[2] {
                // Pioneer style: solid while playing, blinking when loaded and paused.
                "play" => d.playing || (d.loaded && blink),
                "cue" => d.loaded && !d.playing && (at_cue || blink),
                "sync" | "sync_lock" => d.sync_lock,
                "pfl" => st.mixer.pfl[deck],
                "loop_in" | "loop_out" => d.loop_active || (d.loop_in_pending.is_finite() && blink),
                "loop_toggle" | "loop_halve" | "loop_double" => d.loop_active,
                "hotcue" => parts.get(3).and_then(|i| i.parse::<usize>().ok()).and_then(|i| d.hot_cues.get(i.wrapping_sub(1))).map(|h| h.is_finite()).unwrap_or(false),
                "loop" => {
                    let want: f64 = parts[3..].join(".").parse().unwrap_or(-1.0);
                    let len = if d.bpm > 0.0 && d.loop_end > d.loop_start { (d.loop_end - d.loop_start) * d.bpm / 60.0 } else { 0.0 };
                    d.loaded && (!d.loop_active || (len - want).abs() < 0.01)
                }
                "jump" | "start" => d.loaded,
                _ => continue,
            };
            if self.leds.get(&(e.channel, e.data1)) == Some(&on) {
                continue;
            }
            self.leds.insert((e.channel, e.data1), on);
            m.send_all(&[0x90 | e.channel, e.data1, if on { 0x7F } else { 0x00 }]);
        }
        // Channel level meters of the built-in profile.
        if self.vu_at.elapsed() > Duration::from_millis(50) {
            self.vu_at = Instant::now();
            for (deck, ch, cc) in crate::midi::builtin_vu(&self.midi_profile) {
                if deck >= NUM_DECKS {
                    continue;
                }
                let mt = st.decks[deck].meter;
                let val = (mt.peak_l.max(mt.peak_r) * 150.0).round().clamp(0.0, 127.0) as i32;
                let prev = self.vu_sent[deck];
                if (prev - val).abs() < 2 && !(val == 0 && prev != 0) {
                    continue;
                }
                self.vu_sent[deck] = val;
                m.send_all(&[0xB0 | ch, cc, val as u8]);
            }
        }
    }

    /// "Tester les lumières": every mapped light on (cleared by the next refresh).
    pub(crate) fn test_lights(&mut self) -> Vec<String> {
        let Some(m) = self.midi.as_mut() else { return vec![] };
        for e in self.midi_map.iter().filter(|e| e.led && e.kind == "note") {
            m.send_all(&[0x90 | e.channel, e.data1, 0x7F]);
        }
        self.led_refresh = Instant::now() - Duration::from_millis(500);
        self.leds.clear();
        // Keep them on until the next refresh (≈1.5 s): mark as "on" so they are not resent off now.
        for e in self.midi_map.iter().filter(|e| e.led && e.kind == "note") {
            self.leds.insert((e.channel, e.data1), true);
        }
        m.output_names()
    }

    fn on_midi(&mut self, port: &str, bytes: &[u8]) {
        let Some(msg) = crate::midi::parse(bytes) else { return };
        if self.midi_learn {
            self.out.event("midi.message", json!({"port": port, "message": msg}));
            return;
        }
        // Unknown name but a DDJ by its messages, and nothing mapped: use the DDJ-400 profile.
        if self.midi_map.is_empty() && crate::midi::looks_like_ddj(&msg) {
            let (name, map) = crate::midi::default_builtin();
            self.midi_map = map;
            self.midi_profile = name.clone();
            self.out.event("midi.profile", json!({"name": name, "port": port, "detected": true}));
        }
        // 14-bit controls: remember LSBs (cc 0x20..0x3F) of mapped MSBs.
        if msg.kind == crate::midi::MsgKind::Cc && (0x20..0x40).contains(&msg.data1) {
            let msb = msg.data1 - 0x20;
            if self.midi_map.iter().any(|e| e.msb14 && e.kind == "cc" && e.channel == msg.channel && e.data1 == msb) {
                self.cc_lsb.insert((msg.channel, msb), msg.value);
                return;
            }
        }
        let matches: Vec<MappingEntry> = self.midi_map.iter().filter(|e| e.matches(&msg)).cloned().collect();
        for e in matches {
            let mut v = crate::midi::value_for(&e, &msg);
            if e.msb14 {
                if let crate::midi::ActionValue::Absolute(_) = v {
                    let lsb = *self.cc_lsb.get(&(msg.channel, msg.data1)).unwrap_or(&0) as f32;
                    let x = ((msg.value as f32) * 128.0 + lsb) / 16383.0;
                    v = crate::midi::ActionValue::Absolute(if e.invert { 1.0 - x } else { x }.clamp(0.0, 1.0));
                }
            }
            handlers::midi_action(self, &e.action, v, e.scale.unwrap_or(1.0 / 128.0));
        }
        if self.midi_monitor {
            let actions: Vec<&str> = self.midi_map.iter().filter(|e| e.matches(&msg)).map(|e| e.action.as_str()).collect();
            self.out.event("midi.monitor", json!({"port": port, "message": msg, "actions": actions}));
        }
    }
}

fn auto_backup(lib: &Library, data_dir: &std::path::Path, settings: &serde_json::Map<String, Value>) {
    if settings.get("general.auto_backup").and_then(|v| v.as_bool()) == Some(false) {
        return;
    }
    let dir = data_dir.join("backups");
    let last = settings.get("general.last_backup").and_then(|v| v.as_i64()).unwrap_or(0);
    let now = nexus_library::now();
    if now - last < 24 * 3600 {
        return;
    }
    let name = format!("library-{now}.db");
    if lib.backup_to(&dir.join(&name)).is_ok() {
        let _ = lib.set_setting("general.last_backup", &json!(now));
        // Keep the 7 most recent automatic backups.
        if let Ok(rd) = std::fs::read_dir(&dir) {
            let mut files: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with("library-")).unwrap_or(false)).collect();
            files.sort();
            while files.len() > 7 {
                let _ = std::fs::remove_file(files.remove(0));
            }
        }
    }
}

pub fn status_json(s: &EngineStatus) -> Value {
    let mut v = serde_json::to_value(s).unwrap_or(Value::Null);
    // NaN → null is handled by serde_json (non-finite floats become null).
    if let Some(decks) = v.get_mut("decks").and_then(|d| d.as_array_mut()) {
        for d in decks {
            if let Some(obj) = d.as_object_mut() {
                if let Some(hc) = obj.get_mut("hot_cues").and_then(|h| h.as_array_mut()) {
                    for h in hc.iter_mut() {
                        if h.as_f64().map(|x| x < 0.0).unwrap_or(true) {
                            *h = Value::Null;
                        }
                    }
                }
            }
        }
    }
    v
}
