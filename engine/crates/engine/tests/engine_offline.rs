//! Offline integration tests of the audio graph (no audio device needed):
//! the engine is rendered directly and the output signal is measured.
use nexus_dsp::{EffectKind, EffectParams};
use nexus_engine::rt::*;
use std::sync::Arc;

const SR: u32 = 48_000;

fn sine_track(freq: f32, secs: f32, id: i64) -> Arc<TrackBuffer> {
    let n = (secs * SR as f32) as usize;
    let l: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * freq * i as f32 / SR as f32).sin() * 0.5).collect();
    Arc::new(TrackBuffer { right: l.clone(), left: l, sample_rate: SR, track_id: id })
}

/// Track with a click every beat (to check beat alignment) on top of a tone.
fn click_track(bpm: f64, secs: f32, freq: f32) -> Arc<TrackBuffer> {
    let n = (secs * SR as f32) as usize;
    let period = 60.0 / bpm * SR as f64;
    let mut l: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * freq * i as f32 / SR as f32).sin() * 0.1).collect();
    let mut k = 0.0;
    while (k as usize) < n {
        for j in 0..200 {
            let idx = k as usize + j;
            if idx < n { l[idx] += 0.8 * (1.0 - j as f32 / 200.0); }
        }
        k += period;
    }
    Arc::new(TrackBuffer { right: l.clone(), left: l, sample_rate: SR, track_id: 0 })
}

struct Rig { e: AudioEngine, h: EngineHandles, last: Option<EngineStatus> }

impl Rig {
    fn new() -> Self { let (e, h) = AudioEngine::new(SR); Rig { e, h, last: None } }
    fn send(&mut self, c: Command) { assert!(self.h.commands.push(c).is_ok()); }
    fn load(&mut self, deck: usize, t: Arc<TrackBuffer>, bpm: f64) {
        self.send(Command::Load { deck, track: t, load_id: deck as u64 + 1, timing: TrackTiming { bpm, first_beat: 0.0 },
            cue_point: 0.0, hot_cues: [f64::NAN; NUM_HOT_CUES], saved_loop: None, start_at: 0.0, play: false });
    }
    /// Renders `secs` and returns (master L, cue L).
    fn render(&mut self, secs: f32) -> (Vec<f32>, Vec<f32>) {
        let n = (secs * SR as f32) as usize;
        let (mut ml, mut mr, mut cl, mut cr) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
        for off in (0..n).step_by(512) {
            let e = (off + 512).min(n);
            self.e.render_planar(&mut ml[off..e], &mut mr[off..e], &mut cl[off..e], &mut cr[off..e]);
            self.drain();
        }
        (ml, cl)
    }
    fn drain(&mut self) { while let Ok(s) = self.h.status.pop() { self.last = Some(s); } }
    fn status(&mut self) -> EngineStatus {
        self.drain();
        self.last.expect("status published")
    }
}

/// Amplitude of a frequency component (Goertzel), normalized to sine amplitude.
fn tone(x: &[f32], freq: f32) -> f32 {
    let w = std::f32::consts::TAU * freq / SR as f32;
    let c = 2.0 * w.cos();
    let (mut s1, mut s2) = (0.0f32, 0.0f32);
    for &v in x { let s = v + c * s1 - s2; s2 = s1; s1 = s; }
    let p = s1 * s1 + s2 * s2 - c * s1 * s2;
    2.0 * p.max(0.0).sqrt() / x.len() as f32
}
fn rms(x: &[f32]) -> f32 { (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt() }

#[test]
fn t01_t02_load_both_decks() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 5.0, 11), 120.0);
    r.load(1, sine_track(660.0, 5.0, 22), 125.0);
    r.render(0.05);
    let s = r.status();
    assert!(s.decks[0].loaded && s.decks[1].loaded);
    assert_eq!(s.decks[0].track_id, 11);
    assert_eq!(s.decks[1].track_id, 22);
    assert!((s.decks[0].duration - 5.0).abs() < 1e-3);
    assert!(!s.decks[0].playing);
}

#[test]
fn t03_simultaneous_playback() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 5.0, 1), 120.0);
    r.load(1, sine_track(660.0, 5.0, 2), 120.0);
    r.send(Command::Play { deck: 0, on: true });
    r.send(Command::Play { deck: 1, on: true });
    let (m, _) = r.render(0.5);
    let seg = &m[4800..];
    assert!(tone(seg, 440.0) > 0.15, "deck A not audible: {}", tone(seg, 440.0));
    assert!(tone(seg, 660.0) > 0.15, "deck B not audible: {}", tone(seg, 660.0));
    let s = r.status();
    assert!(s.decks[0].playing && s.decks[1].playing);
    assert!((s.decks[0].position - 0.5).abs() < 0.02);
}

#[test]
fn t04_independent_pause_and_load_does_not_interrupt_other_deck() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 5.0, 1), 120.0);
    r.load(1, sine_track(660.0, 5.0, 2), 120.0);
    r.send(Command::Play { deck: 0, on: true });
    r.send(Command::Play { deck: 1, on: true });
    r.render(0.2);
    r.send(Command::Play { deck: 1, on: false });
    let (m, _) = r.render(0.3);
    assert!(tone(&m[4800..], 440.0) > 0.15);
    assert!(tone(&m[4800..], 660.0) < 0.005, "B should be paused");
    // Load a new track on B while A plays: A continues without a gap.
    r.load(1, sine_track(880.0, 5.0, 3), 120.0);
    let (m, _) = r.render(0.3);
    let min_block = m.chunks(480).map(rms).fold(f32::MAX, f32::min);
    assert!(min_block > 0.15, "deck A was interrupted (block rms {min_block})");
    let s = r.status();
    assert!(s.decks[0].playing && (s.decks[0].position - 0.8).abs() < 0.02);
    // Old buffer returned to the control thread for deallocation.
    r.render(0.01);
    assert!(r.h.garbage.pop().is_ok());
}

#[test]
fn t05_cue_cdj_behaviour() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 10.0, 1), 0.0);
    r.send(Command::SetQuantize { deck: 0, on: false });
    r.send(Command::Seek { deck: 0, pos: 2.0 });
    r.send(Command::Cue { deck: 0, pressed: true }); // paused elsewhere → set cue
    r.send(Command::Cue { deck: 0, pressed: false });
    r.render(0.05);
    assert!((r.status().decks[0].cue_point - 2.0).abs() < 1e-3);
    r.send(Command::Cue { deck: 0, pressed: true }); // at cue → preview while held
    let (m, _) = r.render(0.3);
    assert!(tone(&m[4800..], 440.0) > 0.15, "cue preview silent");
    r.send(Command::Cue { deck: 0, pressed: false }); // release → back to cue
    r.render(0.05);
    let s = r.status();
    assert!(!s.decks[0].playing);
    assert!((s.decks[0].position - 2.0).abs() < 1e-3);
    // Playing + cue → return to cue and stop.
    r.send(Command::Play { deck: 0, on: true });
    r.render(0.5);
    r.send(Command::Cue { deck: 0, pressed: true });
    r.render(0.05);
    let s = r.status();
    assert!(!s.decks[0].playing && (s.decks[0].position - 2.0).abs() < 1e-3);
    // Event for persistence was emitted.
    let mut got = false;
    while let Ok(e) = r.h.events.pop() { if matches!(e, RtEvent::CuePointSet { .. }) { got = true; } }
    assert!(got);
}

#[test]
fn t06_crossfader() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 5.0, 1), 120.0);
    r.load(1, sine_track(660.0, 5.0, 2), 120.0);
    r.send(Command::Play { deck: 0, on: true });
    r.send(Command::Play { deck: 1, on: true });
    r.send(Command::SetCrossfader { value: 0.0 });
    let (m, _) = r.render(0.3);
    assert!(tone(&m[4800..], 440.0) > 0.15 && tone(&m[4800..], 660.0) < 0.002);
    r.send(Command::SetCrossfader { value: 1.0 });
    let (m, _) = r.render(0.3);
    assert!(tone(&m[4800..], 660.0) > 0.15 && tone(&m[4800..], 440.0) < 0.002);
    r.send(Command::SetCrossfader { value: 0.5 });
    let (m, _) = r.render(0.3);
    let (a, b) = (tone(&m[4800..], 440.0), tone(&m[4800..], 660.0));
    assert!((a - b).abs() < 0.01 && a > 0.1, "center: {a} {b}");
    // Sharp curve: both at full level at 0.1.
    r.send(Command::SetCrossfaderCurve { curve: nexus_dsp::CrossfaderCurve::Sharp, reverse: false });
    r.send(Command::SetCrossfader { value: 0.1 });
    let (m, _) = r.render(0.3);
    assert!(tone(&m[4800..], 660.0) > 0.25);
}

#[test]
fn t07_eq_kills_band() {
    let mut r = Rig::new();
    let n = SR as usize * 3;
    let l: Vec<f32> = (0..n).map(|i| {
        let t = i as f32 / SR as f32;
        0.3 * (std::f32::consts::TAU * 60.0 * t).sin() + 0.3 * (std::f32::consts::TAU * 6000.0 * t).sin()
    }).collect();
    r.load(0, Arc::new(TrackBuffer { right: l.clone(), left: l, sample_rate: SR, track_id: 1 }), 120.0);
    r.send(Command::Play { deck: 0, on: true });
    r.send(Command::SetEq { ch: 0, band: EqBand::Low, gain: 0.0 });
    let (m, _) = r.render(0.5);
    let seg = &m[9600..];
    assert!(tone(seg, 60.0) < 0.01, "low not killed: {}", tone(seg, 60.0));
    assert!(tone(seg, 6000.0) > 0.12);
    r.send(Command::SetEq { ch: 0, band: EqBand::Low, gain: 1.0 });
    r.send(Command::SetEq { ch: 0, band: EqBand::High, gain: 0.0 });
    let (m, _) = r.render(0.5);
    let seg = &m[9600..];
    assert!(tone(seg, 6000.0) < 0.01 && tone(seg, 60.0) > 0.12);
}

#[test]
fn t08_t09_gain_and_volume() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 5.0, 1), 120.0);
    r.send(Command::Play { deck: 0, on: true });
    r.send(Command::SetCrossfader { value: 0.0 });
    r.send(Command::SetMaster { value: 0.5 });
    let (m, _) = r.render(0.3);
    let base = tone(&m[4800..], 440.0);
    r.send(Command::SetGain { ch: 0, gain: 0.5 });
    let (m, _) = r.render(0.3);
    let g = tone(&m[4800..], 440.0);
    assert!((g / base - 0.5).abs() < 0.02, "gain ratio {}", g / base);
    r.send(Command::SetGain { ch: 0, gain: 1.0 });
    r.send(Command::SetVolume { ch: 0, value: 0.0 });
    let (m, _) = r.render(0.3);
    assert!(rms(&m[4800..]) < 1e-4, "fader down should be silent");
    r.send(Command::SetVolume { ch: 0, value: 0.5 });
    let (m, _) = r.render(0.3);
    let v = tone(&m[4800..], 440.0);
    assert!((v / base - 0.25).abs() < 0.02, "fader taper {}", v / base);
    let s = r.status();
    assert!(s.decks[0].meter.peak_l > 0.1, "channel VU");
    assert!(s.mixer.master_meter.peak_l > 0.0);
}

#[test]
fn t10_pitch_changes_speed_and_keylock_preserves_pitch() {
    let mut r = Rig::new();
    r.load(0, sine_track(1000.0, 10.0, 1), 120.0);
    r.send(Command::SetCrossfader { value: 0.0 });
    r.send(Command::SetPitch { deck: 0, pitch: 0.08 });
    r.send(Command::Play { deck: 0, on: true });
    let (m, _) = r.render(1.0);
    let seg = &m[9600..];
    assert!(tone(seg, 1080.0) > 0.15, "varispeed should raise pitch: {}", tone(seg, 1080.0));
    let s = r.status();
    assert!((s.decks[0].position - 1.08).abs() < 0.01, "pos {}", s.decks[0].position);
    assert!((s.decks[0].current_bpm - 129.6).abs() < 1e-6);
    // Key lock: tempo stays +8 % but pitch returns to 1 kHz.
    r.send(Command::SetKeylock { deck: 0, on: true });
    let (m, _) = r.render(1.0);
    let seg = &m[9600..];
    assert!(tone(seg, 1000.0) > 0.12, "keylock pitch: {}", tone(seg, 1000.0));
    assert!(tone(seg, 1080.0) < 0.05);
    let s = r.status();
    assert!((s.decks[0].position - 2.16).abs() < 0.06, "keylock tempo pos {}", s.decks[0].position);
    // Key shift +12 semitones at original tempo → 2 kHz.
    r.send(Command::SetPitch { deck: 0, pitch: 0.0 });
    r.send(Command::SetKeyShift { deck: 0, semitones: 12.0 });
    let (m, _) = r.render(1.0);
    assert!(tone(&m[9600..], 2000.0) > 0.1, "key shift: {}", tone(&m[9600..], 2000.0));
    // Pitch bend: temporary speed change.
    r.send(Command::SetKeyShift { deck: 0, semitones: 0.0 });
    r.send(Command::SetKeylock { deck: 0, on: false });
    let p0 = r.status().decks[0].position;
    r.send(Command::PitchBend { deck: 0, amount: 1.0 });
    r.render(1.0);
    let p1 = r.status().decks[0].position;
    assert!((p1 - p0 - 1.04).abs() < 0.01, "bend {}", p1 - p0);
}

#[test]
fn t11_sync_matches_tempo_and_phase() {
    let mut r = Rig::new();
    r.load(0, click_track(128.0, 30.0, 300.0), 128.0);
    r.load(1, click_track(124.0, 30.0, 500.0), 124.0);
    r.send(Command::Play { deck: 0, on: true });
    r.render(1.3);
    r.send(Command::Seek { deck: 1, pos: 3.1 });
    r.send(Command::Play { deck: 1, on: true });
    r.render(0.2);
    r.send(Command::Sync { deck: 1 });
    r.render(2.0);
    let s = r.status();
    assert!((s.decks[1].current_bpm - 128.0).abs() < 0.01, "bpm {}", s.decks[1].current_bpm);
    let pa = s.decks[0].beat_phase.rem_euclid(1.0);
    let pb = s.decks[1].beat_phase.rem_euclid(1.0);
    let d = (pa - pb).abs().min(1.0 - (pa - pb).abs());
    assert!(d < 0.02, "phase diff {d} ({pa} vs {pb})");
    // Sync lock follows the master pitch.
    r.send(Command::SetSyncLock { deck: 1, on: true });
    r.send(Command::SetPitch { deck: 0, pitch: 0.02 });
    r.render(1.0);
    let s = r.status();
    assert!((s.decks[1].current_bpm - 128.0 * 1.02).abs() < 0.01, "follow {}", s.decks[1].current_bpm);
}

#[test]
fn t16_hot_cues() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 20.0, 1), 120.0);
    r.send(Command::SetQuantize { deck: 0, on: false });
    r.send(Command::Seek { deck: 0, pos: 5.25 });
    r.send(Command::HotCue { deck: 0, slot: 2, action: HotCueAction::Press }); // set
    r.render(0.02);
    assert!((r.status().decks[0].hot_cues[2] - 5.25).abs() < 1e-3);
    r.send(Command::Play { deck: 0, on: true });
    r.send(Command::Seek { deck: 0, pos: 12.0 });
    r.render(0.5);
    r.send(Command::HotCue { deck: 0, slot: 2, action: HotCueAction::Press }); // jump
    r.render(0.1);
    let p = r.status().decks[0].position;
    assert!((p - 5.35).abs() < 0.01, "jump pos {p}");
    // Quantized set snaps to the beat grid (120 BPM → 0.5 s).
    r.send(Command::SetQuantize { deck: 0, on: true });
    r.send(Command::Seek { deck: 0, pos: 7.1 });
    r.render(0.01);
    r.send(Command::Play { deck: 0, on: false });
    r.render(0.05);
    r.send(Command::HotCue { deck: 0, slot: 5, action: HotCueAction::Press });
    r.render(0.01);
    let hc = r.status().decks[0].hot_cues[5];
    assert!((hc - 7.0).abs() < 1e-6 || (hc - 7.5).abs() < 1e-6, "quantized {hc}");
    r.send(Command::HotCue { deck: 0, slot: 5, action: HotCueAction::Delete });
    r.render(0.01);
    assert!(r.status().decks[0].hot_cues[5] < 0.0);
    let mut sets = 0;
    while let Ok(e) = r.h.events.pop() { if matches!(e, RtEvent::HotCueSet { .. }) { sets += 1; } }
    assert_eq!(sets, 2);
}

#[test]
fn t17_loops_and_beat_jump() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 30.0, 1), 120.0);
    r.send(Command::Seek { deck: 0, pos: 4.0 });
    r.send(Command::Play { deck: 0, on: true });
    r.send(Command::AutoLoop { deck: 0, beats: 4.0 }); // 2 s loop 4..6
    r.render(5.0);
    let s = r.status();
    assert!(s.decks[0].loop_active);
    assert!((s.decks[0].loop_start - 4.0).abs() < 1e-3 && (s.decks[0].loop_end - 6.0).abs() < 1e-3);
    assert!(s.decks[0].position >= 4.0 && s.decks[0].position < 6.0, "pos {}", s.decks[0].position);
    // Loop is click-free: no sample-to-sample jump larger than the sine slope allows.
    let (m, _) = r.render(2.5);
    let max_step = m.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(max_step < 0.06, "discontinuity {max_step}");
    r.send(Command::LoopScale { deck: 0, factor: 0.5 });
    r.render(0.01);
    assert!((r.status().decks[0].loop_end - 5.0).abs() < 1e-3);
    r.send(Command::LoopToggle { deck: 0 }); // exit
    r.render(2.0);
    assert!(!r.status().decks[0].loop_active);
    // Manual loop in/out.
    r.send(Command::SetQuantize { deck: 0, on: false });
    r.send(Command::Seek { deck: 0, pos: 10.0 });
    r.render(0.01);
    r.send(Command::LoopIn { deck: 0 });
    r.render(0.75);
    r.send(Command::LoopOut { deck: 0 });
    r.render(0.01);
    let s = r.status();
    assert!(s.decks[0].loop_active && (s.decks[0].loop_start - 10.0).abs() < 0.01 && (s.decks[0].loop_end - 10.76).abs() < 0.02);
    r.send(Command::LoopOff { deck: 0 });
    // Beat jump +8 beats = +4 s at 120 BPM.
    let p0 = r.status().decks[0].position;
    r.send(Command::BeatJump { deck: 0, beats: 8.0 });
    r.render(0.1);
    let p1 = r.status().decks[0].position;
    assert!((p1 - p0 - 4.1).abs() < 0.02, "beat jump {}", p1 - p0);
    r.send(Command::BeatJump { deck: 0, beats: -4.0 });
    r.render(0.1);
    let p2 = r.status().decks[0].position;
    assert!((p2 - p1 + 1.9).abs() < 0.02);
}

#[test]
fn t18_effects_alter_signal() {
    for kind in EffectKind::ALL {
        let mut r = Rig::new();
        r.load(0, sine_track(440.0, 20.0, 1), 120.0);
        r.send(Command::SetCrossfader { value: 0.0 });
        r.send(Command::Play { deck: 0, on: true });
        let (dry, _) = r.render(1.0);
        r.send(Command::SetFxKind { unit: 0, slot: 0, kind });
        r.send(Command::SetFxParams { unit: 0, slot: 0, params: EffectParams { wet: 1.0, p1: 0.8, p2: 0.6, beats: 0.25, bpm_sync: true } });
        r.send(Command::SetFxEnabled { unit: 0, slot: 0, on: true });
        let (wet, _) = r.render(1.0);
        let diff: f32 = dry[24_000..].iter().zip(&wet[24_000..]).map(|(a, b)| (a - b).abs()).sum::<f32>() / 24_000.0;
        assert!(diff > 0.005, "{kind:?} did not change the signal ({diff})");
        assert!(wet.iter().all(|v| v.is_finite() && v.abs() <= 1.0), "{kind:?} out of range");
        r.send(Command::SetFxEnabled { unit: 0, slot: 0, on: false });
        r.render(3.0); // let tails decay
        let (after, _) = r.render(0.5);
        let diff2: f32 = after.iter().map(|v| v.abs()).sum::<f32>() / after.len() as f32;
        assert!(diff2 > 0.1, "{kind:?}: dry signal must remain after disabling");
    }
}

#[test]
fn t25_pfl_cue_bus_independent_of_master() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 5.0, 1), 120.0);
    r.load(1, sine_track(660.0, 5.0, 2), 120.0);
    r.send(Command::Play { deck: 0, on: true });
    r.send(Command::Play { deck: 1, on: true });
    r.send(Command::SetVolume { ch: 1, value: 0.0 }); // B not in master
    r.send(Command::SetPfl { ch: 1, on: true });       // ... but in headphones
    r.send(Command::SetCueMix { value: 0.0 });          // cue only
    let (m, c) = r.render(0.5);
    assert!(tone(&m[4800..], 660.0) < 1e-3, "PFL leaked into master");
    assert!(tone(&c[4800..], 660.0) > 0.15, "PFL missing in headphones");
    assert!(tone(&c[4800..], 440.0) < 1e-3, "cue-only mix must not contain master");
    r.send(Command::SetCueMix { value: 1.0 });
    let (_, c) = r.render(0.5);
    assert!(tone(&c[4800..], 440.0) > 0.1, "cue mix → master in headphones");
    // Split cue: left = cue (B), right = master (A).
    r.send(Command::SetSplitCue { on: true });
    let n = 24_000;
    let (mut ml, mut mr, mut cl, mut cr) = (vec![0.0; n], vec![0.0; n], vec![0.0; n], vec![0.0; n]);
    r.e.render_planar(&mut ml, &mut mr, &mut cl, &mut cr);
    r.drain();
    assert!(tone(&cl[4800..], 660.0) > 0.1 && tone(&cl[4800..], 440.0) < 0.01);
    assert!(tone(&cr[4800..], 440.0) > 0.1 && tone(&cr[4800..], 660.0) < 0.01);
}

#[test]
fn routing_to_multichannel_device() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 5.0, 1), 120.0);
    r.load(1, sine_track(660.0, 5.0, 2), 120.0);
    r.send(Command::Play { deck: 0, on: true });
    r.send(Command::Play { deck: 1, on: true });
    r.send(Command::SetVolume { ch: 1, value: 0.0 });
    r.send(Command::SetPfl { ch: 1, on: true });
    let routing = Routing { master: (0, 1), cue: Some((2, 3)) };
    let frames = 24_000;
    let mut out = vec![0.0f32; frames * 4];
    nexus_engine::rt::AudioEngine::render_interleaved(&mut r.e, &mut out, 4, &routing, None);
    let ch = |c: usize| -> Vec<f32> { out.chunks(4).map(|f| f[c]).collect() };
    assert!(tone(&ch(0)[4800..], 440.0) > 0.1 && tone(&ch(0)[4800..], 660.0) < 1e-3);
    assert!(tone(&ch(2)[4800..], 660.0) > 0.1);
}

#[test]
fn master_never_clips_with_hot_input() {
    let mut r = Rig::new();
    let n = SR as usize * 3;
    let l: Vec<f32> = (0..n).map(|i| (std::f32::consts::TAU * 100.0 * i as f32 / SR as f32).sin()).collect();
    let t = Arc::new(TrackBuffer { right: l.clone(), left: l, sample_rate: SR, track_id: 1 });
    r.load(0, t.clone(), 120.0);
    r.load(1, t, 120.0);
    r.send(Command::SetGain { ch: 0, gain: 4.0 });
    r.send(Command::SetGain { ch: 1, gain: 4.0 });
    r.send(Command::SetEq { ch: 0, band: EqBand::Low, gain: 2.0 });
    r.send(Command::SetMaster { value: 1.0 });
    r.send(Command::Play { deck: 0, on: true });
    r.send(Command::Play { deck: 1, on: true });
    let (m, c) = r.render(2.0);
    let peak = m.iter().chain(c.iter()).fold(0.0f32, |a, &b| a.max(b.abs()));
    assert!(peak <= 0.97, "limiter failed: {peak}");
    assert!(r.status().mixer.limiter_gain < 0.5);
}

#[test]
fn vinyl_scratch_moves_playhead_and_produces_audio() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 20.0, 1), 120.0);
    r.send(Command::SetCrossfader { value: 0.0 });
    r.send(Command::Seek { deck: 0, pos: 5.0 });
    r.send(Command::Play { deck: 0, on: true });
    r.render(0.2);
    r.send(Command::JogTouch { deck: 0, touched: true });
    let (m, _) = r.render(0.3); // hand on the record: stops
    assert!(rms(&m[9600..]) < 0.02, "held record must be silent: {}", rms(&m[9600..]));
    let p0 = r.status().decks[0].position;
    // Drag backwards half a turn (0.9 s of audio) over 0.3 s.
    let mut audio = Vec::new();
    for _ in 0..30 {
        r.send(Command::JogMove { deck: 0, revolutions: -0.5 / 30.0 });
        let (m, _) = r.render(0.01);
        audio.extend(m);
    }
    let (m, _) = r.render(0.2);
    audio.extend(m);
    let p1 = r.status().decks[0].position;
    assert!((p1 - (p0 - 0.9)).abs() < 0.05, "scratch moved {} (expected -0.9)", p1 - p0);
    assert!(rms(&audio) > 0.05, "scratch must be audible");
    assert!(r.status().decks[0].scratching);
    r.send(Command::JogTouch { deck: 0, touched: false });
    r.render(0.5);
    let s = r.status();
    assert!(s.decks[0].playing && !s.decks[0].scratching && (s.decks[0].speed - 1.0).abs() < 0.01);
}

#[test]
fn cdj_mode_jog_bends_while_playing_and_scrubs_when_paused() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 20.0, 1), 120.0);
    r.send(Command::SetJogMode { deck: 0, mode: JogMode::Cdj });
    r.send(Command::Play { deck: 0, on: true });
    r.render(0.5);
    let p0 = r.status().decks[0].position;
    for _ in 0..20 {
        r.send(Command::JogMove { deck: 0, revolutions: 0.02 });
        r.render(0.025);
    }
    r.render(1.0);
    let p1 = r.status().decks[0].position;
    let gained = p1 - p0 - 1.5;
    assert!(gained > 0.1, "jog bend should advance the track: {gained}");
    r.send(Command::Play { deck: 0, on: false });
    r.render(0.1);
    let p2 = r.status().decks[0].position;
    r.send(Command::JogMove { deck: 0, revolutions: 0.1 });
    r.render(0.3);
    let p3 = r.status().decks[0].position;
    assert!((p3 - p2 - 0.18).abs() < 0.02, "scrub {}", p3 - p2);
    assert!(!r.status().decks[0].playing);
}

#[test]
fn end_of_track_stops() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 1.0, 1), 120.0);
    r.send(Command::Play { deck: 0, on: true });
    r.render(1.5);
    let s = r.status();
    assert!(!s.decks[0].playing && s.decks[0].end_reached);
    let mut ended = false;
    while let Ok(e) = r.h.events.pop() { if matches!(e, RtEvent::TrackEnded { .. }) { ended = true; } }
    assert!(ended);
    // Reset position (back to start).
    r.send(Command::Seek { deck: 0, pos: 0.0 });
    r.render(0.01);
    assert!(r.status().decks[0].position < 1e-6);
}

#[test]
fn stability_long_random_session() {
    // 10 minutes of audio with random commands every 50 ms: no NaN, no panic,
    // positions stay in range, render time stays far below real time.
    let mut r = Rig::new();
    r.load(0, click_track(126.0, 60.0, 220.0), 126.0);
    r.load(1, click_track(128.0, 60.0, 330.0), 128.0);
    r.send(Command::Play { deck: 0, on: true });
    r.send(Command::Play { deck: 1, on: true });
    let mut seed = 12345u32;
    let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; seed as f32 / u32::MAX as f32 };
    let start = std::time::Instant::now();
    let block = 2_400; // 50 ms
    let blocks = 10 * 60 * 20;
    let (mut ml, mut mr, mut cl, mut cr) = (vec![0.0; block], vec![0.0; block], vec![0.0; block], vec![0.0; block]);
    let mut worst = std::time::Duration::ZERO;
    for b in 0..blocks {
        let d = (rnd() * 2.0) as usize % 2;
        let c = match (rnd() * 16.0) as u32 {
            0 => Command::SetPitch { deck: d, pitch: (rnd() as f64 - 0.5) * 0.16 },
            1 => Command::SetKeylock { deck: d, on: rnd() > 0.5 },
            2 => Command::AutoLoop { deck: d, beats: [0.25, 1.0, 4.0, 8.0][(rnd() * 4.0) as usize % 4] },
            3 => Command::LoopOff { deck: d },
            4 => Command::BeatJump { deck: d, beats: (rnd() as f64 - 0.5) * 32.0 },
            5 => Command::HotCue { deck: d, slot: (rnd() * 8.0) as usize % 8, action: HotCueAction::Press },
            6 => Command::SetEq { ch: d, band: EqBand::Mid, gain: rnd() * 1.9 },
            7 => Command::SetFilter { ch: d, value: rnd() * 2.0 - 1.0 },
            8 => Command::SetCrossfader { value: rnd() },
            9 => Command::SetFxKind { unit: d, slot: 1, kind: EffectKind::ALL[(rnd() * 7.0) as usize % 7] },
            10 => Command::SetFxEnabled { unit: d, slot: 1, on: rnd() > 0.4 },
            11 => Command::JogMove { deck: d, revolutions: (rnd() as f64 - 0.5) * 0.2 },
            12 => Command::Sync { deck: d },
            13 => Command::Play { deck: d, on: rnd() > 0.2 },
            14 => Command::SetKeyShift { deck: d, semitones: ((rnd() - 0.5) * 6.0).round() as f64 },
            _ => Command::Seek { deck: d, pos: rnd() as f64 * 58.0 },
        };
        r.send(c);
        let t0 = std::time::Instant::now();
        r.e.render_planar(&mut ml, &mut mr, &mut cl, &mut cr);
        worst = worst.max(t0.elapsed());
        r.drain();
        assert!(ml.iter().chain(&mr).chain(&cl).chain(&cr).all(|v| v.is_finite() && v.abs() <= 1.0), "bad sample at block {b}");
        if b % 200 == 0 {
            let s = r.status();
            for dk in s.decks.iter() { assert!(dk.position >= 0.0 && dk.position <= dk.duration + 1e-6); }
            while r.h.events.pop().is_ok() {}
        }
    }
    let el = start.elapsed().as_secs_f64();
    eprintln!("10 min rendered in {el:.2}s, worst 50ms block {:?}", worst);
    assert!(el < 120.0, "too slow: {el}s for 600 s of audio");
}

#[test]
fn slip_resumes_where_the_track_would_be() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 30.0, 1), 120.0);
    r.send(Command::SetQuantize { deck: 0, on: false });
    r.send(Command::SetSlip { deck: 0, on: true });
    r.send(Command::Seek { deck: 0, pos: 5.0 });
    r.send(Command::Play { deck: 0, on: true });
    r.render(0.2);
    r.send(Command::AutoLoop { deck: 0, beats: 1.0 }); // 0.5 s loop
    r.render(2.0);
    let s = r.status();
    assert!(s.decks[0].slip_active && s.decks[0].position < 6.0);
    assert!((s.decks[0].slip_position - 7.2).abs() < 0.05, "shadow {}", s.decks[0].slip_position);
    r.send(Command::LoopOff { deck: 0 });
    r.render(0.1);
    let p = r.status().decks[0].position;
    assert!((p - 7.3).abs() < 0.05, "resumed at {p}");
    // Without slip the loop exit continues from inside the loop.
    r.send(Command::SetSlip { deck: 0, on: false });
    r.send(Command::AutoLoop { deck: 0, beats: 1.0 });
    r.render(1.0);
    r.send(Command::LoopOff { deck: 0 });
    r.render(0.05);
    assert!(r.status().decks[0].position < 8.5);
}

#[test]
fn vinyl_brake_slows_down_to_a_stop() {
    let mut r = Rig::new();
    r.load(0, sine_track(440.0, 30.0, 1), 120.0);
    r.send(Command::SetCrossfader { value: 0.0 });
    r.send(Command::Play { deck: 0, on: true });
    r.render(0.5);
    r.send(Command::Brake { deck: 0, seconds: 1.0 });
    r.render(0.3);
    assert!(r.status().decks[0].braking);
    r.render(1.0);
    let s = r.status();
    assert!(!s.decks[0].playing && !s.decks[0].braking);
    assert!(s.decks[0].position > 0.8 && s.decks[0].position < 1.5, "pos {}", s.decks[0].position);
}

#[test]
fn stems_bass_and_vocal_isolation() {
    let mut r = Rig::new();
    let n = SR as usize * 4;
    // "bass" 60 Hz in both channels; "vocal" 1 kHz centred; "inst" 3 kHz left only.
    let l: Vec<f32> = (0..n).map(|i| { let t = i as f32 / SR as f32; 0.2 * (std::f32::consts::TAU * 60.0 * t).sin() + 0.2 * (std::f32::consts::TAU * 1000.0 * t).sin() + 0.2 * (std::f32::consts::TAU * 3000.0 * t).sin() }).collect();
    let rr: Vec<f32> = (0..n).map(|i| { let t = i as f32 / SR as f32; 0.2 * (std::f32::consts::TAU * 60.0 * t).sin() + 0.2 * (std::f32::consts::TAU * 1000.0 * t).sin() - 0.2 * (std::f32::consts::TAU * 3000.0 * t).sin() }).collect();
    r.load(0, Arc::new(TrackBuffer { left: l, right: rr, sample_rate: SR, track_id: 1 }), 120.0);
    r.send(Command::SetCrossfader { value: 0.0 });
    r.send(Command::Play { deck: 0, on: true });
    let (m, _) = r.render(0.5);
    let (b0, v0) = (tone(&m[9600..], 60.0), tone(&m[9600..], 1000.0));
    r.send(Command::SetStemMute { ch: 0, stem: 2, muted: true }); // bass
    let (m, _) = r.render(0.5);
    assert!(tone(&m[9600..], 60.0) < b0 * 0.15, "bass not removed");
    assert!(tone(&m[9600..], 1000.0) > v0 * 0.8, "vocal damaged by bass mute");
    r.send(Command::SetStemMute { ch: 0, stem: 2, muted: false });
    r.send(Command::SetStemMute { ch: 0, stem: 0, muted: true }); // vocal
    let (m, _) = r.render(0.5);
    assert!(tone(&m[9600..], 1000.0) < v0 * 0.35, "centred vocal not reduced: {} vs {v0}", tone(&m[9600..], 1000.0));
}

#[test]
fn recorder_tap_receives_master() {
    let mut r = Rig::new();
    let (tx, mut rx) = rtrb::RingBuffer::<f32>::new(48_000 * 4);
    r.load(0, sine_track(440.0, 5.0, 1), 120.0);
    r.send(Command::SetCrossfader { value: 0.0 });
    r.send(Command::SetRecorder { tap: Some(tx) });
    r.send(Command::Play { deck: 0, on: true });
    let (m, _) = r.render(0.5);
    let mut got = Vec::new();
    while let Ok(v) = rx.pop() { got.push(v); }
    assert_eq!(got.len(), m.len() * 2);
    assert!((got[2000] - m[1000]).abs() < 1e-6);
}
