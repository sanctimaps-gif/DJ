//! DeckEngine — one playback deck: transport, CDJ cue logic, hot cues, loops,
//! beat jump, pitch / tempo (varispeed or key-locked WSOLA), key shift, pitch
//! bend, jog wheel (vinyl scratch / CDJ bend & scrub), sync.

use super::command::{HotCueAction, JogMode, TrackTiming};
use super::status::{DeckStatus, RtEvent};
use super::track::{LoopView, TrackBuffer};
use super::NUM_HOT_CUES;
use nexus_dsp::interp::{hermite, read_stereo};
use nexus_dsp::stretch::Wsola;
use std::sync::Arc;

/// Audio covered by one jog-wheel revolution (33⅓ rpm).
pub const SECONDS_PER_REV: f64 = 1.8;
/// Declick fade length for jumps / start / stop (frames).
const JUMP_FADE: i32 = 64;
const LOOP_XFADE: f64 = 128.0;
const BEND_RANGE: f64 = 0.04;
const EVENT_CAP: usize = 16;

/// Tempo reference published by the other deck for sync.
#[derive(Clone, Copy, Debug)]
pub struct SyncRef {
    pub current_bpm: f64,
    /// Fractional beat position (beats since grid anchor).
    pub beat_pos: f64,
    pub playing: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Path {
    Silent,
    Varispeed,
    Stretch,
}

pub struct Deck {
    pub idx: usize,
    sr: f64,
    track: Option<Arc<TrackBuffer>>,
    load_id: u64,
    pos: f64,
    playing: bool,
    pitch: f64,
    pitch_range: f64,
    bend: f64,
    jog_nudge: f64,
    keylock: bool,
    key_shift: f64,
    jog_mode: JogMode,
    jog_touched: bool,
    scratching: bool,
    scrub_idle: u32,
    scratch_target: f64,
    scratch_speed: f64,
    resume_after_scratch: bool,
    speed: f64,
    /// Frames left of the smooth speed return after a scratch release.
    release_ramp: u32,
    play_gain: f32,
    bpm: f64,
    first_beat: f64,
    cue_point: f64,
    cue_preview: bool,
    hot_cues: [f64; NUM_HOT_CUES],
    hot_preview: Option<usize>,
    loop_active: bool,
    loop_start: f64,
    loop_end: f64,
    loop_in_pending: f64,
    quantize: bool,
    sync_lock: bool,
    end_reached: bool,
    /// SLIP mode: a shadow playhead keeps running during scratch / loops /
    /// held hot cues; playback resumes from it when the action ends.
    slip: bool,
    slip_active: bool,
    slip_pos: f64,
    slip_hot: Option<usize>,
    /// Vinyl brake: frames left / total of the slow-down to a stop.
    brake_left: u32,
    brake_total: u32,
    wsola: Wsola,
    path: Path,
    // key-shift resampler history (stretch path)
    hist_l: [f32; 4],
    hist_r: [f32; 4],
    rs_phase: f64,
    // jump/declick
    jump_target: f64,
    fade_out: i32,
    fade_in: i32,
    events: [Option<RtEvent>; EVENT_CAP],
    ev_len: usize,
    started_event_sent: bool,
    // garbage slot for a replaced track (returned to the control thread)
    pub(crate) garbage: Option<Arc<TrackBuffer>>,
}

impl Deck {
    pub fn new(idx: usize, sample_rate: u32) -> Self {
        Self {
            idx,
            sr: sample_rate as f64,
            track: None,
            load_id: 0,
            pos: 0.0,
            playing: false,
            pitch: 0.0,
            pitch_range: 0.08,
            bend: 0.0,
            jog_nudge: 0.0,
            keylock: false,
            key_shift: 0.0,
            jog_mode: JogMode::Vinyl,
            jog_touched: false,
            scratching: false,
            scrub_idle: 0,
            scratch_target: 0.0,
            scratch_speed: 0.0,
            resume_after_scratch: false,
            speed: 0.0,
            release_ramp: 0,
            play_gain: 0.0,
            bpm: 0.0,
            first_beat: 0.0,
            cue_point: 0.0,
            cue_preview: false,
            hot_cues: [f64::NAN; NUM_HOT_CUES],
            hot_preview: None,
            loop_active: false,
            loop_start: 0.0,
            loop_end: 0.0,
            loop_in_pending: f64::NAN,
            quantize: true,
            sync_lock: false,
            end_reached: false,
            slip: false,
            slip_active: false,
            slip_pos: 0.0,
            slip_hot: None,
            brake_left: 0,
            brake_total: 0,
            wsola: Wsola::new(sample_rate as f32),
            path: Path::Silent,
            hist_l: [0.0; 4],
            hist_r: [0.0; 4],
            rs_phase: 0.0,
            jump_target: f64::NAN,
            fade_out: 0,
            fade_in: 0,
            events: [None; EVENT_CAP],
            ev_len: 0,
            started_event_sent: false,
            garbage: None,
        }
    }

    // ------------------------------------------------------------ helpers
    fn push_event(&mut self, e: RtEvent) {
        if self.ev_len < EVENT_CAP {
            self.events[self.ev_len] = Some(e);
            self.ev_len += 1;
        }
    }

    pub fn drain_events(&mut self, mut f: impl FnMut(RtEvent)) {
        for i in 0..self.ev_len {
            if let Some(e) = self.events[i].take() {
                f(e);
            }
        }
        self.ev_len = 0;
    }

    fn frames(&self) -> f64 {
        self.track.as_ref().map(|t| t.frames() as f64).unwrap_or(0.0)
    }

    pub fn is_loaded(&self) -> bool {
        self.track.is_some()
    }

    pub fn tempo(&self) -> f64 {
        1.0 + self.pitch
    }

    pub fn current_bpm(&self) -> f64 {
        self.bpm * self.tempo()
    }

    fn beat_frames(&self) -> f64 {
        if self.bpm > 0.0 { 60.0 / self.bpm * self.sr } else { 0.5 * self.sr }
    }

    /// Beats since the grid anchor at a frame position.
    fn beat_at(&self, pos: f64) -> f64 {
        if self.bpm <= 0.0 {
            return 0.0;
        }
        (pos / self.sr - self.first_beat) / (60.0 / self.bpm)
    }

    fn snap(&self, pos: f64) -> f64 {
        if !self.quantize || self.bpm <= 0.0 {
            return pos;
        }
        let b = self.beat_at(pos).round();
        ((b * 60.0 / self.bpm + self.first_beat) * self.sr).max(0.0)
    }

    pub fn sync_ref(&self) -> Option<SyncRef> {
        if self.track.is_none() || self.bpm <= 0.0 {
            return None;
        }
        Some(SyncRef { current_bpm: self.current_bpm(), beat_pos: self.beat_at(self.pos), playing: self.playing })
    }

    fn is_audible(&self) -> bool {
        self.play_gain > 0.0 || self.scratching
    }

    /// Jumps to a frame position with a short fade-out / fade-in.
    fn jump(&mut self, target: f64) {
        let t = target.clamp(0.0, self.frames().max(0.0));
        if self.is_audible() {
            self.jump_target = t;
            if self.fade_out <= 0 {
                self.fade_out = JUMP_FADE;
            }
        } else {
            self.apply_jump(t);
        }
    }

    fn apply_jump(&mut self, t: f64) {
        if !self.playing && !self.scratching {
            // Stop + jump (cue release, cue-stop): we're already faded out.
            self.play_gain = 0.0;
        }
        self.pos = t;
        self.scratch_target = t;
        self.wsola.reset(t);
        self.rs_phase = 0.0;
        self.end_reached = false;
        self.jump_target = f64::NAN;
        self.fade_in = JUMP_FADE;
    }

    // ------------------------------------------------------------ commands
    #[allow(clippy::too_many_arguments)]
    pub fn load(
        &mut self,
        track: Arc<TrackBuffer>,
        load_id: u64,
        timing: TrackTiming,
        cue_point: f64,
        hot_cues: [f64; NUM_HOT_CUES],
        saved_loop: Option<(f64, f64)>,
        start_at: f64,
        play: bool,
    ) {
        self.garbage = self.track.take();
        self.track = Some(track);
        self.load_id = load_id;
        self.bpm = timing.bpm.max(0.0);
        self.first_beat = timing.first_beat;
        self.cue_point = cue_point.max(0.0) * self.sr;
        self.hot_cues = hot_cues.map(|h| if h.is_finite() { h * self.sr } else { f64::NAN });
        self.loop_active = false;
        match saved_loop {
            Some((s, e)) if e > s => {
                self.loop_start = s * self.sr;
                self.loop_end = e * self.sr;
            }
            _ => {
                self.loop_start = 0.0;
                self.loop_end = 0.0;
            }
        }
        self.loop_in_pending = f64::NAN;
        self.playing = play;
        self.play_gain = 0.0;
        self.cue_preview = false;
        self.hot_preview = None;
        self.scratching = false;
        self.jog_nudge = 0.0;
        self.end_reached = false;
        self.started_event_sent = false;
        self.fade_out = 0;
        self.apply_jump(start_at.max(0.0) * self.sr);
        self.speed = 0.0;
    }

    pub fn unload(&mut self) {
        self.garbage = self.track.take();
        self.playing = false;
        self.play_gain = 0.0;
        self.pos = 0.0;
        self.bpm = 0.0;
        self.loop_active = false;
        self.hot_cues = [f64::NAN; NUM_HOT_CUES];
        self.load_id = 0;
    }

    pub fn set_playing(&mut self, on: bool) {
        if self.track.is_none() {
            return;
        }
        if on && self.end_reached {
            // Restart from the cue point when play is pressed at the end.
            self.apply_jump(self.cue_point);
        }
        self.playing = on;
        self.cue_preview = false;
        self.hot_preview = None;
        if on && !self.started_event_sent {
            self.started_event_sent = true;
            self.push_event(RtEvent::Started { deck: self.idx, load_id: self.load_id });
        }
    }

    pub fn toggle_play(&mut self) {
        let on = !self.playing;
        self.set_playing(on);
    }

    /// CDJ-style cue button.
    pub fn cue(&mut self, pressed: bool) {
        if self.track.is_none() {
            return;
        }
        if pressed {
            if self.playing && !self.cue_preview {
                self.playing = false;
                self.jump(self.cue_point);
            } else if (self.pos - self.cue_point).abs() > self.sr * 0.005 {
                self.cue_point = self.snap(self.pos);
                self.apply_jump(self.cue_point);
                self.push_event(RtEvent::CuePointSet { deck: self.idx, load_id: self.load_id, position: self.cue_point / self.sr });
            } else {
                self.cue_preview = true;
                self.playing = true;
            }
        } else if self.cue_preview {
            self.cue_preview = false;
            self.playing = false;
            self.jump(self.cue_point);
        }
    }

    pub fn set_cue_point(&mut self, pos: Option<f64>) {
        self.cue_point = match pos {
            Some(p) => (p * self.sr).clamp(0.0, self.frames()),
            None => self.snap(self.pos),
        };
        self.push_event(RtEvent::CuePointSet { deck: self.idx, load_id: self.load_id, position: self.cue_point / self.sr });
    }

    pub fn seek(&mut self, secs: f64) {
        if self.track.is_some() {
            self.jump(secs * self.sr);
        }
    }

    pub fn seek_relative(&mut self, delta_secs: f64) {
        if self.track.is_some() {
            self.jump(self.pos + delta_secs * self.sr);
        }
    }

    pub fn set_pitch(&mut self, pitch: f64) {
        self.pitch = pitch.clamp(-0.5, 1.0);
    }

    pub fn set_pitch_range(&mut self, r: f64) {
        self.pitch_range = r.clamp(0.02, 1.0);
    }

    pub fn pitch_bend(&mut self, amount: f64) {
        self.bend = amount.clamp(-1.0, 1.0) * BEND_RANGE;
    }

    pub fn set_keylock(&mut self, on: bool) {
        self.keylock = on;
    }

    pub fn set_key_shift(&mut self, semis: f64) {
        self.key_shift = semis.clamp(-12.0, 12.0);
    }

    pub fn set_jog_mode(&mut self, m: JogMode) {
        self.jog_mode = m;
    }

    pub fn set_slip(&mut self, on: bool) {
        if !on && self.slip_active {
            self.slip_active = false;
        }
        self.slip = on;
    }

    fn slip_begin(&mut self) {
        if self.slip && self.playing && !self.slip_active {
            self.slip_active = true;
            self.slip_pos = self.pos;
        }
    }

    fn slip_end(&mut self) {
        if self.slip_active {
            self.slip_active = false;
            let p = self.slip_pos;
            self.jump(p);
        }
    }

    /// Vinyl brake: slows down to a stop over `seconds`.
    pub fn brake(&mut self, seconds: f64) {
        if self.playing && self.track.is_some() {
            self.brake_total = (seconds.clamp(0.05, 10.0) * self.sr) as u32;
            self.brake_left = self.brake_total;
        }
    }

    pub fn jog_touch(&mut self, touched: bool) {
        if self.track.is_none() {
            return;
        }
        self.jog_touched = touched;
        if self.jog_mode == JogMode::Vinyl {
            if touched {
                if !self.scratching {
                    self.slip_begin();
                    self.resume_after_scratch = self.playing;
                    self.scratching = true;
                    self.scratch_target = self.pos;
                    self.scratch_speed = if self.playing { self.speed } else { 0.0 };
                }
            } else if self.scratching {
                self.scratching = false;
                self.playing = self.resume_after_scratch;
                self.speed = self.scratch_speed;
                self.release_ramp = (0.08 * self.sr) as u32;
                self.wsola.reset(self.pos);
                if self.slip_active && self.playing {
                    self.slip_end();
                } else {
                    self.slip_active = false;
                }
            }
        }
    }

    pub fn jog_move(&mut self, revs: f64) {
        if self.track.is_none() || !revs.is_finite() {
            return;
        }
        let frames = revs * SECONDS_PER_REV * self.sr;
        if self.scratching {
            self.scratch_target += frames;
            self.scrub_idle = 0;
        } else if self.jog_mode == JogMode::Cdj && !self.playing {
            // Paused CDJ: audible scrub, auto-released when the wheel stops.
            self.scratching = true;
            self.resume_after_scratch = false;
            self.scratch_target = self.pos + frames;
            self.scratch_speed = 0.0;
            self.scrub_idle = 0;
        } else if self.playing {
            // Pitch bend by nudging (both modes when the platter isn't touched).
            self.jog_nudge += frames * 0.35;
        } else {
            self.jump(self.pos + frames);
        }
    }

    pub fn jog_search(&mut self, revs: f64) {
        if self.track.is_some() {
            self.jump(self.pos + revs * 10.0 * self.sr);
        }
    }

    pub fn set_quantize(&mut self, on: bool) {
        self.quantize = on;
    }

    pub fn set_beat_grid(&mut self, bpm: f64, first_beat: f64) {
        self.bpm = bpm.max(0.0);
        self.first_beat = first_beat;
    }

    pub fn sync_to(&mut self, master: Option<SyncRef>) {
        let Some(m) = master else { return };
        if self.bpm <= 0.0 || m.current_bpm <= 0.0 || self.track.is_none() {
            return;
        }
        // Allow half / double tempo matching.
        let mut target = m.current_bpm;
        let mut best = (target / self.bpm).ln().abs();
        for mult in [0.5, 2.0] {
            let d = (m.current_bpm * mult / self.bpm).ln().abs();
            if d < best {
                best = d;
                target = m.current_bpm * mult;
            }
        }
        let ratio = target / m.current_bpm;
        let pitch = target / self.bpm - 1.0;
        while pitch.abs() > self.pitch_range && self.pitch_range < 1.0 {
            self.pitch_range = match self.pitch_range {
                r if r < 0.08 => 0.08,
                r if r < 0.16 => 0.16,
                r if r < 0.5 => 0.5,
                _ => 1.0,
            };
        }
        self.set_pitch(pitch);
        // Phase alignment.
        let master_phase = (m.beat_pos * ratio).rem_euclid(1.0);
        let my_phase = self.beat_at(self.pos).rem_euclid(1.0);
        let mut d = master_phase - my_phase;
        if d > 0.5 {
            d -= 1.0;
        } else if d < -0.5 {
            d += 1.0;
        }
        let delta = d * self.beat_frames();
        if delta.abs() > self.beat_frames() * 0.08 || !self.playing {
            self.jump(self.pos + delta);
        } else {
            self.jog_nudge += delta;
        }
    }

    pub fn set_sync_lock(&mut self, on: bool, master: Option<SyncRef>) {
        self.sync_lock = on;
        if on {
            self.sync_to(master);
        }
    }

    /// Continuous sync: tempo follow + gentle phase correction.
    fn sync_follow(&mut self, m: SyncRef) {
        if self.bpm <= 0.0 || m.current_bpm <= 0.0 {
            return;
        }
        let mut target = m.current_bpm;
        let mut best = (target / self.bpm).ln().abs();
        for mult in [0.5, 2.0] {
            let d = (m.current_bpm * mult / self.bpm).ln().abs();
            if d < best {
                best = d;
                target = m.current_bpm * mult;
            }
        }
        self.pitch = (target / self.bpm - 1.0).clamp(-0.5, 1.0);
        if self.playing && m.playing && !self.scratching && self.jog_nudge.abs() < 1.0 {
            let ratio = target / m.current_bpm;
            let mut d = (m.beat_pos * ratio).rem_euclid(1.0) - self.beat_at(self.pos).rem_euclid(1.0);
            if d > 0.5 {
                d -= 1.0;
            } else if d < -0.5 {
                d += 1.0;
            }
            if d.abs() > 0.004 && d.abs() < 0.25 {
                self.jog_nudge += d * self.beat_frames() * 0.5;
            }
        }
    }

    pub fn hot_cue(&mut self, slot: usize, action: HotCueAction) {
        if slot >= NUM_HOT_CUES || self.track.is_none() {
            return;
        }
        match action {
            HotCueAction::Press => {
                let p = self.hot_cues[slot];
                if p.is_finite() {
                    if !self.playing {
                        self.hot_preview = Some(slot);
                        self.playing = true;
                    } else if self.slip {
                        self.slip_begin();
                        self.slip_hot = Some(slot);
                    }
                    self.jump(p);
                } else {
                    let p = self.snap(self.pos);
                    self.hot_cues[slot] = p;
                    self.push_event(RtEvent::HotCueSet { deck: self.idx, load_id: self.load_id, slot, position: p / self.sr });
                }
            }
            HotCueAction::Release => {
                if self.slip_hot == Some(slot) {
                    self.slip_hot = None;
                    self.slip_end();
                }
                if self.hot_preview == Some(slot) {
                    self.hot_preview = None;
                    self.playing = false;
                    let p = self.hot_cues[slot];
                    if p.is_finite() {
                        self.jump(p);
                    }
                }
            }
            HotCueAction::Set(secs) => {
                self.hot_cues[slot] = (secs * self.sr).clamp(0.0, self.frames());
                self.push_event(RtEvent::HotCueSet { deck: self.idx, load_id: self.load_id, slot, position: self.hot_cues[slot] / self.sr });
            }
            HotCueAction::Delete => {
                self.hot_cues[slot] = f64::NAN;
                self.push_event(RtEvent::HotCueDeleted { deck: self.idx, load_id: self.load_id, slot });
            }
        }
    }

    fn emit_loop(&mut self) {
        self.push_event(RtEvent::LoopSet { deck: self.idx, load_id: self.load_id, start: self.loop_start / self.sr, end: self.loop_end / self.sr });
    }

    pub fn loop_in(&mut self) {
        if self.track.is_some() {
            self.loop_in_pending = self.snap(self.pos);
        }
    }

    pub fn loop_out(&mut self) {
        if self.track.is_none() {
            return;
        }
        let start = if self.loop_in_pending.is_finite() { self.loop_in_pending } else if self.loop_end > self.loop_start { self.loop_start } else { return };
        let end = self.snap(self.pos);
        if end > start + 64.0 {
            self.loop_start = start;
            self.loop_end = end;
            self.slip_begin();
            self.loop_active = true;
            self.loop_in_pending = f64::NAN;
            self.emit_loop();
        }
    }

    pub fn loop_toggle(&mut self) {
        if self.loop_active {
            self.loop_active = false;
            self.slip_end();
        } else if self.loop_end > self.loop_start {
            self.loop_active = true;
            if self.pos > self.loop_end || self.pos < self.loop_start {
                self.jump(self.loop_start);
            }
        }
    }

    pub fn loop_off(&mut self) {
        self.loop_active = false;
        self.slip_end();
    }

    pub fn auto_loop(&mut self, beats: f64) {
        if self.track.is_none() || !(beats > 0.0) {
            return;
        }
        let len = beats * self.beat_frames();
        // Pressing the same loop length again exits the loop.
        if self.loop_active && ((self.loop_end - self.loop_start) - len).abs() < 2.0 {
            self.loop_active = false;
            self.slip_end();
            return;
        }
        let start = if self.quantize && self.bpm > 0.0 {
            // Snap to the beat at or before the playhead (stay in time).
            let b = self.beat_at(self.pos);
            let frac_beats = if beats < 1.0 { beats } else { 1.0 };
            let bs = (b / frac_beats).floor() * frac_beats;
            ((bs * 60.0 / self.bpm + self.first_beat) * self.sr).max(0.0)
        } else {
            self.pos
        };
        self.loop_start = start;
        self.loop_end = (start + len).min(self.frames());
        self.slip_begin();
        self.loop_active = true;
        self.emit_loop();
    }

    pub fn loop_scale(&mut self, factor: f64) {
        if self.loop_end <= self.loop_start || !(factor > 0.0) {
            return;
        }
        let len = ((self.loop_end - self.loop_start) * factor).max(32.0);
        self.loop_end = (self.loop_start + len).min(self.frames());
        if self.loop_active && self.pos >= self.loop_end {
            let l = self.loop_end - self.loop_start;
            let np = self.loop_start + (self.pos - self.loop_start) % l;
            self.jump(np);
        }
        self.emit_loop();
    }

    pub fn set_loop(&mut self, start: f64, end: f64, active: bool) {
        if end > start && self.track.is_some() {
            self.loop_start = (start * self.sr).max(0.0);
            self.loop_end = (end * self.sr).min(self.frames());
            self.loop_active = active;
            if active && (self.pos < self.loop_start || self.pos > self.loop_end) {
                self.jump(self.loop_start);
            }
        }
    }

    pub fn beat_jump(&mut self, beats: f64) {
        if self.track.is_none() {
            return;
        }
        let d = beats * self.beat_frames();
        if self.loop_active && self.pos >= self.loop_start && self.pos <= self.loop_end {
            // Move the loop along with the playhead.
            self.loop_start += d;
            self.loop_end += d;
            if self.loop_start < 0.0 {
                let l = self.loop_end - self.loop_start;
                self.loop_start = 0.0;
                self.loop_end = l;
            }
        }
        self.jump(self.pos + d);
    }

    // ------------------------------------------------------------ rendering
    fn target_speed(&self) -> f64 {
        self.tempo() * (1.0 + self.bend)
    }

    /// Renders `out_l.len()` frames. `master` is the other deck's sync ref.
    pub fn render(&mut self, out_l: &mut [f32], out_r: &mut [f32], master: Option<SyncRef>) {
        let n = out_l.len();
        let Some(track) = self.track.clone() else {
            out_l.iter_mut().for_each(|v| *v = 0.0);
            out_r.iter_mut().for_each(|v| *v = 0.0);
            return;
        };
        if self.sync_lock {
            if let Some(m) = master {
                self.sync_follow(m);
            }
        }
        let frames = track.frames() as f64;
        let sr = self.sr;
        let gain_step = 1.0 / (0.003 * sr as f32); // 3 ms start/stop declick
        let release_coef = 1.0 - (-1.0 / (0.02 * sr)).exp();
        let scratch_coef = 1.0 - (-1.0 / (0.004 * sr)).exp();
        let catchup = 0.012 * sr;

        let want_stretch = (self.keylock && (self.target_speed() - 1.0).abs() > 1e-4) || self.key_shift.abs() > 1e-3;
        let shift_ratio = 2f64.powf(self.key_shift / 12.0);

        for i in 0..n {
            // --- transport gain
            let audible_target = self.playing || self.scratching;
            if audible_target {
                self.play_gain = (self.play_gain + gain_step).min(1.0);
            } else {
                self.play_gain = (self.play_gain - gain_step).max(0.0);
            }

            // --- speed
            let path;
            let spd;
            if self.scratching {
                let desired = ((self.scratch_target - self.pos) / catchup).clamp(-12.0, 12.0);
                self.scratch_speed += (desired - self.scratch_speed) * scratch_coef;
                spd = self.scratch_speed;
                path = Path::Varispeed;
            } else if self.play_gain > 0.0 {
                // Start / stop are instant (declicked by `play_gain`); only a
                // scratch release glides back to the playing speed.
                let mut target = if self.playing { self.target_speed() } else { self.speed };
                if self.brake_left > 0 && self.playing {
                    let f = self.brake_left as f64 / self.brake_total.max(1) as f64;
                    target *= f * f;
                    self.brake_left -= 1;
                    if self.brake_left == 0 {
                        self.playing = false;
                        self.speed = 0.0;
                        target = 0.0;
                    }
                }
                if self.release_ramp > 0 {
                    self.release_ramp -= 1;
                    self.speed += (target - self.speed) * release_coef;
                } else {
                    self.speed = target;
                }
                spd = self.speed;
                path = if want_stretch && self.playing && self.brake_left == 0 && (self.speed - target).abs() < 1e-3 { Path::Stretch } else { Path::Varispeed };
            } else {
                spd = 0.0;
                path = Path::Silent;
            }

            if path != self.path {
                if path == Path::Stretch {
                    self.wsola.reset(self.pos);
                    self.rs_phase = 0.0;
                    self.hist_l = [0.0; 4];
                    self.hist_r = [0.0; 4];
                    self.fade_in = JUMP_FADE;
                }
                self.path = path;
            }

            // --- SLIP shadow playhead keeps advancing in time
            if self.slip_active {
                if self.playing || (self.scratching && self.resume_after_scratch) {
                    self.slip_pos = (self.slip_pos + self.target_speed()).min(frames);
                }
            }

            // --- nudge (jog bend / sync phase correction)
            let mut extra = 0.0;
            if self.jog_nudge.abs() > 0.01 && path != Path::Silent {
                extra = (self.jog_nudge * 0.0015).clamp(-0.4, 0.4);
                self.jog_nudge -= extra;
            } else if path == Path::Silent {
                self.jog_nudge = 0.0;
            }

            // --- sample generation
            let (mut l, mut r) = match path {
                Path::Silent => (0.0, 0.0),
                Path::Varispeed => {
                    let (mut a, mut b) = read_stereo(&track.left, &track.right, self.pos);
                    if self.loop_active && spd > 0.0 {
                        let len = self.loop_end - self.loop_start;
                        let xf = LOOP_XFADE.min(len * 0.25);
                        let from = self.loop_end - xf;
                        if self.pos >= from && self.pos < self.loop_end && xf > 1.0 {
                            let t = ((self.pos - from) / xf) as f32;
                            let (c, d) = read_stereo(&track.left, &track.right, self.pos - len);
                            a = a * (1.0 - t) + c * t;
                            b = b * (1.0 - t) + d * t;
                        }
                    }
                    self.pos += spd + extra;
                    (a, b)
                }
                Path::Stretch => {
                    let tempo = (spd / shift_ratio).max(0.05);
                    let view = LoopView { track: &track, start: self.loop_start as i64, end: self.loop_end as i64, active: self.loop_active };
                    let (a, b);
                    if (shift_ratio - 1.0).abs() < 1e-6 {
                        let s = self.wsola.next(&view, tempo);
                        a = s.0;
                        b = s.1;
                    } else {
                        self.rs_phase += shift_ratio;
                        while self.rs_phase >= 1.0 {
                            let s = self.wsola.next(&view, tempo);
                            self.hist_l.rotate_left(1);
                            self.hist_r.rotate_left(1);
                            self.hist_l[3] = s.0;
                            self.hist_r[3] = s.1;
                            self.rs_phase -= 1.0;
                        }
                        let f = self.rs_phase as f32;
                        a = hermite(self.hist_l[0], self.hist_l[1], self.hist_l[2], self.hist_l[3], f);
                        b = hermite(self.hist_r[0], self.hist_r[1], self.hist_r[2], self.hist_r[3], f);
                    }
                    if extra != 0.0 {
                        self.wsola.shift(extra);
                    }
                    self.pos = self.wsola.position();
                    (a, b)
                }
            };

            // --- loop wrap
            if self.loop_active && self.loop_end > self.loop_start {
                let len = self.loop_end - self.loop_start;
                if self.pos >= self.loop_end {
                    self.pos -= len;
                    if path == Path::Stretch {
                        self.wsola.shift(-len);
                    }
                    self.scratch_target -= if self.scratching { len } else { 0.0 };
                } else if self.pos < self.loop_start && spd < 0.0 && self.pos > self.loop_start - len {
                    // scratching backwards out of the loop start: allowed.
                }
            }

            // --- bounds
            if self.pos < 0.0 {
                self.pos = 0.0;
                if self.scratching {
                    self.scratch_target = self.scratch_target.max(0.0);
                }
            }
            if self.pos >= frames {
                self.pos = frames;
                if self.playing && !self.scratching {
                    self.playing = false;
                    self.end_reached = true;
                    self.push_event(RtEvent::TrackEnded { deck: self.idx, load_id: self.load_id });
                }
            }

            // --- declick envelopes
            let mut env = self.play_gain;
            if self.fade_out > 0 {
                env *= self.fade_out as f32 / JUMP_FADE as f32;
                self.fade_out -= 1;
                if self.fade_out == 0 && self.jump_target.is_finite() {
                    let t = self.jump_target;
                    self.apply_jump(t);
                    if self.path == Path::Stretch {
                        self.path = Path::Silent; // force re-init
                    }
                }
            } else if self.fade_in > 0 {
                env *= 1.0 - self.fade_in as f32 / JUMP_FADE as f32;
                self.fade_in -= 1;
            }
            l *= env;
            r *= env;
            out_l[i] = l;
            out_r[i] = r;
        }

        if self.scratching && !self.jog_touched {
            // CDJ scrub auto-release.
            self.scrub_idle += n as u32;
            if self.scrub_idle as f64 > 0.12 * sr && (self.scratch_target - self.pos).abs() < 4.0 {
                self.scratching = false;
                self.scratch_speed = 0.0;
            }
        }
    }

    pub fn status(&self) -> DeckStatus {
        let sr = self.sr;
        let mut hc = [f64::NAN; NUM_HOT_CUES];
        for (o, h) in hc.iter_mut().zip(self.hot_cues.iter()) {
            *o = if h.is_finite() { h / sr } else { -1.0 };
        }
        DeckStatus {
            loaded: self.track.is_some(),
            load_id: self.load_id,
            track_id: self.track.as_ref().map(|t| t.track_id).unwrap_or(0),
            playing: self.playing,
            position: self.pos / sr,
            duration: self.frames() / sr,
            speed: if self.scratching { self.scratch_speed } else if self.play_gain > 0.0 { self.speed } else { 0.0 },
            pitch: self.pitch,
            pitch_range: self.pitch_range,
            bpm: self.bpm,
            current_bpm: self.current_bpm(),
            first_beat: self.first_beat,
            keylock: self.keylock,
            key_shift: self.key_shift,
            cue_point: self.cue_point / sr,
            loop_active: self.loop_active,
            loop_start: self.loop_start / sr,
            loop_end: self.loop_end / sr,
            loop_in_pending: if self.loop_in_pending.is_finite() { self.loop_in_pending / sr } else { -1.0 },
            hot_cues: hc,
            sync_lock: self.sync_lock,
            quantize: self.quantize,
            jog_touched: self.jog_touched,
            vinyl_mode: self.jog_mode == JogMode::Vinyl,
            scratching: self.scratching,
            end_reached: self.end_reached,
            slip: self.slip,
            slip_active: self.slip_active,
            slip_position: if self.slip_active { self.slip_pos / sr } else { self.pos / sr },
            braking: self.brake_left > 0,
            beat_phase: if self.bpm > 0.0 { self.beat_at(self.pos) } else { 0.0 },
            meter: Default::default(),
        }
    }
}
