//! Background jobs: track loading (decode → waveform → analysis) and the
//! library analysis queue. Never runs on the audio thread.

use super::libthread::LibHandle;
use super::Msg;
use crate::rt::{TrackBuffer, NUM_HOT_CUES};
use crossbeam_channel::Sender;
use nexus_analysis::{AnalysisOptions, AnalysisResult, Waveform};
use nexus_library::{AnalysisData, AnalysisRecord, HotCue, SavedLoop, TrackRow};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct LoadRequest {
    pub deck: usize,
    pub load_id: u64,
    pub track_id: Option<i64>,
    pub path: Option<String>,
    pub sample_rate: u32,
    pub cancel: Arc<AtomicBool>,
    pub start_at: Option<f64>,
    pub play: bool,
    pub opts: AnalysisOptions,
}

pub struct LoadReady {
    pub deck: usize,
    pub load_id: u64,
    pub track: Arc<TrackBuffer>,
    pub row: TrackRow,
    pub analysis: Option<AnalysisRecord>,
    pub hot_cues: Vec<HotCue>,
    pub loops: Vec<SavedLoop>,
    pub cue_point: f64,
    pub waveform: Waveform,
    pub start_at: f64,
    pub play: bool,
    pub decode_ms: u128,
    pub codec: String,
    pub source_sample_rate: u32,
}

pub fn to_analysis_data(r: &AnalysisResult) -> AnalysisData {
    AnalysisData {
        bpm: r.bpm,
        bpm_confidence: r.bpm_confidence,
        first_beat: r.first_beat,
        camelot: r.camelot.clone(),
        key_confidence: r.key_confidence,
        loudness_db: r.loudness_db,
        peak: r.peak,
        transients: r.transients.clone(),
        duration: r.duration,
    }
}

fn write_waveform(path: &Path, w: &Waveform) {
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, w.to_bytes()).is_ok() {
        let _ = std::fs::rename(&tmp, path);
    }
}

pub fn hot_cue_array(cues: &[HotCue]) -> [f64; NUM_HOT_CUES] {
    let mut a = [f64::NAN; NUM_HOT_CUES];
    for c in cues {
        if (c.slot as usize) < NUM_HOT_CUES {
            a[c.slot as usize] = c.position;
        }
    }
    a
}

/// Runs a deck load in the calling (background) thread.
pub fn run_load(req: LoadRequest, lib: LibHandle, tx: Sender<Msg>) {
    let deck = req.deck;
    let load_id = req.load_id;
    let fail = |code: &str, msg: String| {
        let _ = tx.send(Msg::LoadFailed { deck, load_id, code: code.to_string(), message: msg });
    };
    // 1. Resolve the library entry (importing a raw path if necessary).
    let tid = match (req.track_id, req.path.clone()) {
        (Some(id), _) => id,
        (None, Some(p)) => {
            let pb = PathBuf::from(&p);
            let r = lib.wait(move |l| -> anyhow::Result<i64> {
                if let Some(id) = l.track_id_for_path(&pb)? {
                    return Ok(id);
                }
                l.import_paths(&[pb.clone()], &mut |_| {}, &AtomicBool::new(false))?;
                l.track_id_for_path(&pb)?.ok_or_else(|| anyhow::anyhow!("unsupported file"))
            });
            match r {
                Ok(Ok(id)) => id,
                Ok(Err(e)) => return fail("unsupported", e.to_string()),
                Err(e) => return fail("error", e.to_string()),
            }
        }
        _ => return fail("bad_request", "track_id or path required".into()),
    };
    let info = lib.wait(move |l| -> anyhow::Result<_> {
        let row = l.track(tid)?.ok_or_else(|| anyhow::anyhow!("track {tid} not found"))?;
        Ok((row, l.get_analysis(tid)?, l.hot_cues(tid)?, l.loops(tid)?, l.cue_point(tid)?, l.waveform_cache_path(tid)?))
    });
    let (row, analysis, hot_cues, loops, cue_point, wf_path) = match info {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return fail("not_found", e.to_string()),
        Err(e) => return fail("error", e.to_string()),
    };
    if !Path::new(&row.path).is_file() {
        let p = row.path.clone();
        lib.call(move |l| {
            let _ = l.check_missing();
        });
        return fail("missing", format!("Fichier introuvable (support déconnecté ?) : {p}"));
    }

    // 2. Decode at the engine rate.
    let t0 = std::time::Instant::now();
    let decoded = match nexus_media::decode_file(Path::new(&row.path), Some(req.sample_rate), Some(&req.cancel)) {
        Ok(d) => d,
        Err(nexus_media::DecodeError::Cancelled) => return,
        Err(e) => return fail(e.code(), e.to_string()),
    };
    let decode_ms = t0.elapsed().as_millis();
    if req.cancel.load(Ordering::Relaxed) {
        return;
    }
    let codec = decoded.codec.clone();
    let src_sr = decoded.source_sample_rate;

    // 3. Waveform: cache or compute.
    let cached = std::fs::read(&wf_path).ok().and_then(|b| Waveform::from_bytes(&b));
    let needs_analysis = analysis.as_ref().map(|a| a.version < nexus_library::ANALYSIS_VERSION || a.bpm_detected.is_none() && a.key_detected.is_empty()).unwrap_or(true);
    let mono = if cached.is_none() || needs_analysis { Some(decoded.mono()) } else { None };
    let waveform = match cached {
        Some(w) => w,
        None => {
            let w = Waveform::compute(mono.as_ref().unwrap(), decoded.sample_rate, req.opts.waveform_pps);
            write_waveform(&wf_path, &w);
            w
        }
    };
    let track = Arc::new(TrackBuffer { left: decoded.left, right: decoded.right, sample_rate: decoded.sample_rate, track_id: tid });
    let start_at = req.start_at.unwrap_or(cue_point);
    let _ = tx.send(Msg::LoadReady(Box::new(LoadReady {
        deck,
        load_id,
        track: track.clone(),
        row,
        analysis: analysis.clone(),
        hot_cues,
        loops,
        cue_point,
        waveform,
        start_at,
        play: req.play,
        decode_ms,
        codec,
        source_sample_rate: src_sr,
    })));

    // 4. Analysis if needed (BPM / key / grid), then update the deck.
    if needs_analysis && !req.cancel.load(Ordering::Relaxed) {
        let r = nexus_analysis::analyze(&track.left, &track.right, track.sample_rate, &req.opts);
        write_waveform(&wf_path, &r.waveform);
        let data = to_analysis_data(&r);
        let saved = lib.wait(move |l| -> anyhow::Result<_> {
            l.save_analysis(tid, &data)?;
            Ok((l.get_analysis(tid)?, l.track(tid)?))
        });
        if let Ok(Ok((Some(rec), Some(row)))) = saved {
            let _ = tx.send(Msg::DeckAnalyzed { deck, load_id, analysis: rec, row: Box::new(row) });
        }
    }
}

/// Analysis queue with de-duplication and a small worker pool.
#[derive(Clone)]
pub struct AnalysisQueue {
    tx: Sender<i64>,
    pending: Arc<Mutex<HashSet<i64>>>,
    pub total: Arc<std::sync::atomic::AtomicUsize>,
}

impl AnalysisQueue {
    pub fn spawn(workers: usize, lib: LibHandle, msg: Sender<Msg>, opts: AnalysisOptions) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded::<i64>();
        let pending: Arc<Mutex<HashSet<i64>>> = Default::default();
        let total = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        for w in 0..workers.max(1) {
            let rx = rx.clone();
            let lib = lib.clone();
            let msg = msg.clone();
            let pending = pending.clone();
            let opts = opts.clone();
            std::thread::Builder::new()
                .name(format!("nexus-analysis-{w}"))
                .spawn(move || {
                    for id in rx {
                        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| analyze_one(id, &lib, &opts)));
                        let (ok, error) = match res {
                            Ok(Ok(())) => (true, None),
                            Ok(Err(e)) => (false, Some(e.to_string())),
                            Err(_) => (false, Some("analysis panicked".into())),
                        };
                        let remaining = {
                            let mut p = pending.lock().unwrap();
                            p.remove(&id);
                            p.len()
                        };
                        let _ = msg.send(Msg::AnalysisDone { track_id: id, ok, error, remaining });
                    }
                })
                .expect("spawn analysis worker");
        }
        Self { tx, pending, total }
    }

    pub fn enqueue(&self, ids: &[i64]) -> usize {
        let mut p = self.pending.lock().unwrap();
        let mut n = 0;
        for &id in ids {
            if p.insert(id) {
                let _ = self.tx.send(id);
                n += 1;
            }
        }
        self.total.fetch_add(n, Ordering::Relaxed);
        n
    }

    pub fn pending(&self) -> usize {
        self.pending.lock().unwrap().len()
    }
}

fn analyze_one(id: i64, lib: &LibHandle, opts: &AnalysisOptions) -> anyhow::Result<()> {
    let (path, wf) = lib.wait(move |l| -> anyhow::Result<_> { Ok((l.track_path(id)?, l.waveform_cache_path(id)?)) })??;
    let d = nexus_media::decode_file(&path, None, None).map_err(|e| anyhow::anyhow!("{e}"))?;
    let r = nexus_analysis::analyze(&d.left, &d.right, d.sample_rate, opts);
    write_waveform(&wf, &r.waveform);
    let data = to_analysis_data(&r);
    lib.wait(move |l| l.save_analysis(id, &data))??;
    Ok(())
}
