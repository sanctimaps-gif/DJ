//! NEXUS DJ — WebAssembly build of the native engine (web edition).
//!
//! Two independent uses of the same module:
//! * inside an `AudioWorkletProcessor`: the real-time engine (`nx_*`), i.e.
//!   exactly the same DeckEngine / MixerEngine / effects code as the desktop app;
//! * inside a Web Worker: decoding (Symphonia), tag reading (Lofty) and music
//!   analysis (`an_*`).
//!
//! Plain C ABI (no wasm-bindgen): JS passes numbers and pointers into the
//! module's linear memory; strings come back as JSON in a shared out-buffer.

#[path = "../../engine/src/rt/mod.rs"]
pub mod rt;

use rt::{AudioEngine, Command, EngineHandles, EngineStatus, EqBand, HotCueAction, JogMode, RtEvent, TrackBuffer, TrackTiming, XfAssign, NUM_HOT_CUES};
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Memory helpers
// ---------------------------------------------------------------------------

static mut OUT: Vec<u8> = Vec::new();

fn set_out(s: String) -> usize {
    unsafe {
        let out = &mut *std::ptr::addr_of_mut!(OUT);
        *out = s.into_bytes();
        out.len()
    }
}

#[no_mangle]
pub extern "C" fn nx_out_ptr() -> *const u8 {
    unsafe { (*std::ptr::addr_of!(OUT)).as_ptr() }
}

#[no_mangle]
pub extern "C" fn nx_out_len() -> usize {
    unsafe { (*std::ptr::addr_of!(OUT)).len() }
}

#[no_mangle]
pub extern "C" fn nx_alloc_f32(n: usize) -> *mut f32 {
    let mut v = vec![0.0f32; n.max(1)];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[no_mangle]
pub unsafe extern "C" fn nx_free_f32(p: *mut f32, n: usize) {
    if !p.is_null() {
        drop(Vec::from_raw_parts(p, n.max(1), n.max(1)));
    }
}

#[no_mangle]
pub extern "C" fn nx_alloc_u8(n: usize) -> *mut u8 {
    let mut v = vec![0u8; n.max(1)];
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[no_mangle]
pub unsafe extern "C" fn nx_free_u8(p: *mut u8, n: usize) {
    if !p.is_null() {
        drop(Vec::from_raw_parts(p, n.max(1), n.max(1)));
    }
}

// ---------------------------------------------------------------------------
// Real-time engine (AudioWorklet)
// ---------------------------------------------------------------------------

struct Ctx {
    engine: AudioEngine,
    h: EngineHandles,
    buf: Vec<f32>,
    status: Option<EngineStatus>,
    events: Vec<RtEvent>,
}

static mut CTX: Option<Ctx> = None;

fn ctx() -> Option<&'static mut Ctx> {
    unsafe { (*std::ptr::addr_of_mut!(CTX)).as_mut() }
}

#[no_mangle]
pub extern "C" fn nx_engine_new(sample_rate: u32) {
    let (engine, h) = AudioEngine::new(sample_rate);
    unsafe {
        *std::ptr::addr_of_mut!(CTX) = Some(Ctx { engine, h, buf: vec![0.0; 4 * 4096], status: None, events: Vec::new() });
    }
}

fn send(c: Command) {
    if let Some(x) = ctx() {
        let _ = x.h.commands.push(c);
    }
}

/// Takes ownership of two buffers allocated with `nx_alloc_f32(frames)`.
#[no_mangle]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn nx_load(
    deck: u32,
    lptr: *mut f32,
    rptr: *mut f32,
    frames: usize,
    sample_rate: u32,
    load_id: f64,
    track_id: f64,
    bpm: f64,
    first_beat: f64,
    cue: f64,
    start_at: f64,
    play: u32,
    hc_ptr: *const f64,
    loop_start: f64,
    loop_end: f64,
) {
    let n = frames.max(1);
    let left = Vec::from_raw_parts(lptr, n, n);
    let right = Vec::from_raw_parts(rptr, n, n);
    let mut hot = [f64::NAN; NUM_HOT_CUES];
    if !hc_ptr.is_null() {
        for (i, h) in hot.iter_mut().enumerate() {
            *h = *hc_ptr.add(i);
        }
    }
    let track = Arc::new(TrackBuffer { left, right, sample_rate, track_id: track_id as i64 });
    send(Command::Load {
        deck: deck as usize,
        track,
        load_id: load_id as u64,
        timing: TrackTiming { bpm, first_beat },
        cue_point: cue,
        hot_cues: hot,
        saved_loop: if loop_end > loop_start { Some((loop_start, loop_end)) } else { None },
        start_at,
        play: play != 0,
    });
}

#[no_mangle]
pub extern "C" fn nx_fx_params(unit: u32, slot: u32, wet: f64, p1: f64, p2: f64, beats: f64, sync: u32) {
    send(Command::SetFxParams {
        unit: unit as usize,
        slot: slot as usize,
        params: nexus_dsp::EffectParams { wet: wet as f32, p1: p1 as f32, p2: p2 as f32, beats: beats as f32, bpm_sync: sync != 0 },
    });
}

/// Generic command entry point (op codes documented in web/engine.ts).
#[no_mangle]
pub extern "C" fn nx_cmd(op: u32, d: u32, a: f64, b: f64, c: f64) {
    let deck = d as usize;
    let on = a > 0.5;
    let f = a as f32;
    let cmd = match op {
        1 => Command::Play { deck, on },
        2 => Command::TogglePlay { deck },
        3 => Command::Cue { deck, pressed: on },
        4 => Command::SetCuePoint { deck, pos: if a.is_finite() && a >= 0.0 { Some(a) } else { None } },
        5 => Command::Seek { deck, pos: a.max(0.0) },
        6 => Command::SeekRelative { deck, delta: a },
        7 => Command::SetPitch { deck, pitch: a },
        8 => Command::SetPitchRange { deck, range: a },
        9 => Command::PitchBend { deck, amount: a },
        10 => Command::SetKeylock { deck, on },
        11 => Command::SetKeyShift { deck, semitones: a },
        12 => Command::JogTouch { deck, touched: on },
        13 => Command::JogMove { deck, revolutions: a },
        14 => Command::JogSearch { deck, revolutions: a },
        15 => Command::SetJogMode { deck, mode: if on { JogMode::Cdj } else { JogMode::Vinyl } },
        16 => Command::Sync { deck },
        17 => Command::SetSyncLock { deck, on },
        18 => Command::SetQuantize { deck, on },
        19 => Command::HotCue {
            deck,
            slot: (a as usize).min(NUM_HOT_CUES - 1),
            action: match b as u32 {
                0 => HotCueAction::Press,
                1 => HotCueAction::Release,
                2 => HotCueAction::Delete,
                _ => HotCueAction::Set(c),
            },
        },
        20 => Command::LoopIn { deck },
        21 => Command::LoopOut { deck },
        22 => Command::LoopToggle { deck },
        23 => Command::AutoLoop { deck, beats: a },
        24 => Command::LoopScale { deck, factor: a },
        25 => Command::SetLoop { deck, start: a, end: b, active: c > 0.5 },
        26 => Command::LoopOff { deck },
        27 => Command::BeatJump { deck, beats: a },
        28 => Command::SetBeatGrid { deck, bpm: a, first_beat: b },
        29 => Command::Unload { deck },
        40 => Command::SetGain { ch: deck, gain: f },
        41 => Command::SetEq { ch: deck, band: match b as u32 { 0 => EqBand::Low, 1 => EqBand::Mid, _ => EqBand::High }, gain: f },
        42 => Command::SetFilter { ch: deck, value: f },
        43 => Command::SetFilterResonance { ch: deck, value: f },
        44 => Command::SetVolume { ch: deck, value: f },
        45 => Command::SetPfl { ch: deck, on },
        46 => Command::SetXfAssign { ch: deck, assign: match a as u32 { 0 => XfAssign::A, 2 => XfAssign::B, _ => XfAssign::Thru } },
        47 => Command::SetCrossfader { value: f },
        48 => Command::SetCrossfaderCurve {
            curve: match a as u32 {
                0 => nexus_dsp::CrossfaderCurve::Smooth,
                1 => nexus_dsp::CrossfaderCurve::Sharp,
                _ => nexus_dsp::CrossfaderCurve::Custom(b as f32),
            },
            reverse: c > 0.5,
        },
        49 => Command::SetMaster { value: f },
        50 => Command::SetCueMix { value: f },
        51 => Command::SetHeadphone { value: f },
        52 => Command::SetSplitCue { on },
        53 => Command::SetLimiter { on },
        60 => Command::SetFxKind { unit: deck, slot: a as usize, kind: fx_kind(b as u32) },
        61 => Command::SetFxEnabled { unit: deck, slot: a as usize, on: b > 0.5 },
        70 => Command::SetTestTone { freq: f, level: b as f32 },
        80 => Command::SetSlip { deck, on },
        81 => Command::Brake { deck, seconds: a },
        82 => Command::SetStemMute { ch: deck, stem: (a as usize).min(3), muted: b > 0.5 },
        _ => return,
    };
    send(cmd);
}

fn fx_kind(k: u32) -> nexus_dsp::EffectKind {
    use nexus_dsp::EffectKind::*;
    match k {
        1 => Echo,
        2 => Reverb,
        3 => Filter,
        4 => Flanger,
        5 => Phaser,
        6 => Delay,
        7 => Noise,
        _ => None,
    }
}

/// Renders `n` frames (≤ 4096); returns a pointer to [master_l(n) | master_r(n)].
#[no_mangle]
pub extern "C" fn nx_render(n: usize) -> *const f32 {
    let Some(x) = ctx() else { return std::ptr::null() };
    let n = n.min(4096);
    let (ml, rest) = x.buf.split_at_mut(n);
    let (mr, rest) = rest.split_at_mut(n);
    let (cl, rest) = rest.split_at_mut(n);
    let cr = &mut rest[..n];
    x.engine.render_planar(ml, mr, cl, cr);
    while let Ok(s) = x.h.status.pop() {
        x.status = Some(s);
    }
    while let Ok(e) = x.h.events.pop() {
        if x.events.len() < 256 {
            x.events.push(e);
        }
    }
    while x.h.garbage.pop().is_ok() {}
    x.buf.as_ptr()
}

#[no_mangle]
pub extern "C" fn nx_report_load(elapsed_ms: f64, frames: usize) {
    if let Some(x) = ctx() {
        x.engine.update_load(elapsed_ms / 1000.0, frames);
    }
}

fn event_json(e: &RtEvent) -> serde_json::Value {
    use serde_json::json;
    match *e {
        RtEvent::HotCueSet { deck, load_id, slot, position } => json!({"type": "hotcue_set", "deck": deck, "load_id": load_id, "slot": slot, "position": position}),
        RtEvent::HotCueDeleted { deck, load_id, slot } => json!({"type": "hotcue_deleted", "deck": deck, "load_id": load_id, "slot": slot}),
        RtEvent::CuePointSet { deck, load_id, position } => json!({"type": "cue_set", "deck": deck, "load_id": load_id, "position": position}),
        RtEvent::LoopSet { deck, load_id, start, end } => json!({"type": "loop_set", "deck": deck, "load_id": load_id, "start": start, "end": end}),
        RtEvent::TrackEnded { deck, load_id } => json!({"type": "ended", "deck": deck, "load_id": load_id}),
        RtEvent::Started { deck, load_id } => json!({"type": "started", "deck": deck, "load_id": load_id}),
    }
}

/// Latest status + pending RT events as JSON in the out-buffer.
#[no_mangle]
pub extern "C" fn nx_status_json() -> usize {
    let Some(x) = ctx() else { return 0 };
    let Some(s) = x.status.take() else { return 0 };
    let events: Vec<serde_json::Value> = x.events.drain(..).map(|e| event_json(&e)).collect();
    let mut st = serde_json::to_value(s).unwrap_or(serde_json::Value::Null);
    if let Some(decks) = st.get_mut("decks").and_then(|d| d.as_array_mut()) {
        for d in decks {
            if let Some(hc) = d.get_mut("hot_cues").and_then(|h| h.as_array_mut()) {
                for h in hc.iter_mut() {
                    if h.as_f64().map(|v| v < 0.0).unwrap_or(true) {
                        *h = serde_json::Value::Null;
                    }
                }
            }
        }
    }
    set_out(serde_json::json!({"status": st, "events": events}).to_string())
}

// ---------------------------------------------------------------------------
// Decoding / tags / analysis (Web Worker)
// ---------------------------------------------------------------------------

static mut DEC_L: Vec<f32> = Vec::new();
static mut DEC_R: Vec<f32> = Vec::new();

#[no_mangle]
pub extern "C" fn an_left() -> *const f32 {
    unsafe { (*std::ptr::addr_of!(DEC_L)).as_ptr() }
}
#[no_mangle]
pub extern "C" fn an_right() -> *const f32 {
    unsafe { (*std::ptr::addr_of!(DEC_R)).as_ptr() }
}

unsafe fn bytes<'a>(p: *const u8, n: usize) -> &'a [u8] {
    if p.is_null() || n == 0 {
        &[]
    } else {
        std::slice::from_raw_parts(p, n)
    }
}

/// Decodes an in-memory file. Returns the frame count (0 on error; the error
/// message is in the out-buffer). Output rate = `target_sr` (0 = native).
#[no_mangle]
pub unsafe extern "C" fn an_decode(p: *const u8, n: usize, ext_p: *const u8, ext_n: usize, target_sr: u32) -> usize {
    use symphonia::core::audio::SampleBuffer;
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;
    let data = bytes(p, n).to_vec();
    let ext = String::from_utf8_lossy(bytes(ext_p, ext_n)).to_string();
    let mss = MediaSourceStream::new(Box::new(std::io::Cursor::new(data)), Default::default());
    let mut hint = Hint::new();
    if !ext.is_empty() {
        hint.with_extension(&ext);
    }
    let err = |m: String| {
        set_out(m);
        0usize
    };
    let probed = match symphonia::default::get_probe().format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default()) {
        Ok(p) => p,
        Err(e) => return err(format!("format non pris en charge : {e}")),
    };
    let mut format = probed.format;
    let Some(track) = format.tracks().iter().find(|t| t.codec_params.codec != CODEC_TYPE_NULL).cloned() else { return err("aucune piste audio".into()) };
    let mut dec = match symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()) {
        Ok(d) => d,
        Err(e) => return err(format!("codec non pris en charge : {e}")),
    };
    let (mut l, mut r) = (Vec::new(), Vec::new());
    let mut sr = track.codec_params.sample_rate.unwrap_or(0);
    let mut sbuf: Option<SampleBuffer<f32>> = None;
    let mut errors = 0;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(_) => break,
        };
        if packet.track_id() != track.id {
            continue;
        }
        let decoded = match dec.decode(&packet) {
            Ok(d) => d,
            Err(_) => {
                errors += 1;
                if errors > 200 {
                    break;
                }
                continue;
            }
        };
        let spec = *decoded.spec();
        sr = spec.rate;
        let ch = spec.channels.count();
        let frames = decoded.frames();
        if frames == 0 {
            continue;
        }
        if sbuf.as_ref().map(|b| b.capacity() < frames * ch).unwrap_or(true) {
            sbuf = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
        }
        let b = sbuf.as_mut().unwrap();
        b.copy_interleaved_ref(decoded);
        let s = b.samples();
        for f in 0..frames {
            let lv = s[f * ch];
            l.push(if lv.is_finite() { lv } else { 0.0 });
            let rv = if ch > 1 { s[f * ch + 1] } else { lv };
            r.push(if rv.is_finite() { rv } else { 0.0 });
        }
    }
    if l.is_empty() || sr == 0 {
        return err("fichier illisible ou corrompu".into());
    }
    if target_sr != 0 && target_sr != sr {
        match nexus_media::resample::resample_stereo(&l, &r, sr, target_sr, None) {
            Ok((a, b)) => {
                l = a;
                r = b;
                sr = target_sr;
            }
            Err(e) => return err(format!("rééchantillonnage impossible : {e}")),
        }
    }
    set_out(sr.to_string());
    let frames = l.len();
    *std::ptr::addr_of_mut!(DEC_L) = l;
    *std::ptr::addr_of_mut!(DEC_R) = r;
    frames
}

/// Reads tags from an in-memory file; JSON in the out-buffer.
#[no_mangle]
pub unsafe extern "C" fn an_tags(p: *const u8, n: usize) -> usize {
    use lofty::prelude::*;
    let mut v = serde_json::json!({});
    if let Ok(probe) = lofty::probe::Probe::new(std::io::Cursor::new(bytes(p, n).to_vec())).guess_file_type() {
        if let Ok(tf) = probe.read() {
            v["duration"] = serde_json::json!(tf.properties().duration().as_secs_f64());
            v["bitrate"] = serde_json::json!(tf.properties().audio_bitrate());
            if let Some(t) = tf.primary_tag().or_else(|| tf.first_tag()) {
                let s = |o: Option<std::borrow::Cow<'_, str>>| o.map(|c| c.trim().to_string()).unwrap_or_default();
                v["title"] = s(t.title()).into();
                v["artist"] = s(t.artist()).into();
                v["album"] = s(t.album()).into();
                v["genre"] = s(t.genre()).into();
                v["comment"] = s(t.comment()).into();
                v["year"] = serde_json::json!(t.year());
                if let Some(pic) = t.pictures().first() {
                    if pic.data().len() < 2 * 1024 * 1024 {
                        let mime = pic.mime_type().map(|m| m.as_str().to_string()).unwrap_or_else(|| "image/jpeg".into());
                        v["artwork"] = format!("data:{mime};base64,{}", base64::Engine::encode(&base64::engine::general_purpose::STANDARD, pic.data())).into();
                    }
                }
            }
        }
    }
    set_out(v.to_string())
}

/// Full analysis (BPM, grid, key, transients, loudness, 3-band waveform).
#[no_mangle]
pub unsafe extern "C" fn an_analyze(lp: *const f32, rp: *const f32, n: usize, sr: u32) -> usize {
    let l = std::slice::from_raw_parts(lp, n);
    let r = std::slice::from_raw_parts(rp, n);
    let res = nexus_analysis::analyze(l, r, sr, &nexus_analysis::AnalysisOptions::default());
    let wf = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, res.waveform.to_bytes());
    let mut v = serde_json::to_value(&res).unwrap_or_default();
    v["waveform"] = wf.into();
    set_out(v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engine_renders_through_c_abi() {
        nx_engine_new(48_000);
        let n = 48_000;
        let l = nx_alloc_f32(n);
        let r = nx_alloc_f32(n);
        unsafe {
            for i in 0..n {
                let v = (i as f32 * 0.05).sin() * 0.5;
                *l.add(i) = v;
                *r.add(i) = v;
            }
            nx_load(0, l, r, n, 48_000, 1.0, 1.0, 120.0, 0.0, 0.0, 0.0, 1, std::ptr::null(), 0.0, 0.0);
        }
        nx_cmd(47, 0, 0.0, 0.0, 0.0); // crossfader full A
        let mut peak = 0.0f32;
        for _ in 0..50 {
            let p = nx_render(128);
            let s = unsafe { std::slice::from_raw_parts(p, 256) };
            peak = s.iter().fold(peak, |a, &b| a.max(b.abs()));
        }
        assert!(peak > 0.2, "peak {peak}");
        let len = nx_status_json();
        let js = unsafe { std::str::from_utf8(std::slice::from_raw_parts(nx_out_ptr(), len)).unwrap() };
        assert!(js.contains("\"playing\":true"), "{js}");
    }

    #[test]
    fn decode_tags_and_analyze_from_bytes() {
        let data = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/with_cover.mp3")).unwrap();
        unsafe {
            let frames = an_decode(data.as_ptr(), data.len(), b"mp3".as_ptr(), 3, 48_000);
            assert!(frames > 48_000 * 11, "{frames}");
            let len = an_tags(data.as_ptr(), data.len());
            let js = std::str::from_utf8(std::slice::from_raw_parts(nx_out_ptr(), len)).unwrap().to_string();
            assert!(js.contains("Fixture Loop") && js.contains("data:image/png"), "{js}");
            let len = an_analyze(an_left(), an_right(), frames, 48_000);
            let js = std::str::from_utf8(std::slice::from_raw_parts(nx_out_ptr(), len)).unwrap();
            let v: serde_json::Value = serde_json::from_str(js).unwrap();
            assert_eq!(v["bpm"], 128.0);
            assert_eq!(v["camelot"], "8A");
        }
    }
}
