//! AudioEngine: owns the decks and the mixer, consumes commands, renders
//! audio in fixed sub-blocks and publishes status snapshots.

use super::command::{Command, HotCueAction};
use super::deck::Deck;
use super::mixer::Mixer;
use super::status::{EngineStatus, MixerStatus, RtEvent};
use super::track::TrackBuffer;
use super::NUM_DECKS;
use std::sync::Arc;

/// Internal processing block (frames).
pub const MAX_BLOCK: usize = 256;

/// Control-side ends of the lock-free queues.
pub struct EngineHandles {
    pub commands: rtrb::Producer<Command>,
    pub status: rtrb::Consumer<EngineStatus>,
    pub events: rtrb::Consumer<RtEvent>,
    pub garbage: rtrb::Consumer<Arc<TrackBuffer>>,
}

/// Physical output routing (0-based device channel indices).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Routing {
    pub master: (usize, usize),
    pub cue: Option<(usize, usize)>,
}

impl Default for Routing {
    fn default() -> Self {
        Self { master: (0, 1), cue: None }
    }
}

pub struct AudioEngine {
    sr: u32,
    pub decks: [Deck; NUM_DECKS],
    pub mixer: Mixer,
    cmd_rx: rtrb::Consumer<Command>,
    status_tx: rtrb::Producer<EngineStatus>,
    events_tx: rtrb::Producer<RtEvent>,
    garbage_tx: rtrb::Producer<Arc<TrackBuffer>>,
    deck_l: [Vec<f32>; NUM_DECKS],
    deck_r: [Vec<f32>; NUM_DECKS],
    master_l: Vec<f32>,
    master_r: Vec<f32>,
    cue_l: Vec<f32>,
    cue_r: Vec<f32>,
    frames_rendered: u64,
    since_status: usize,
    status_every: usize,
    pub dsp_load: f32,
    dsp_load_max: f32,
    recorder: Option<rtrb::Producer<f32>>,
    rec_dropped: u64,
}

impl AudioEngine {
    pub fn new(sample_rate: u32) -> (Self, EngineHandles) {
        let (ctx, crx) = rtrb::RingBuffer::new(4096);
        let (stx, srx) = rtrb::RingBuffer::new(64);
        let (etx, erx) = rtrb::RingBuffer::new(256);
        let (gtx, grx) = rtrb::RingBuffer::new(16);
        let e = Self {
            sr: sample_rate,
            decks: [Deck::new(0, sample_rate), Deck::new(1, sample_rate)],
            mixer: Mixer::new(sample_rate),
            cmd_rx: crx,
            status_tx: stx,
            events_tx: etx,
            garbage_tx: gtx,
            deck_l: [vec![0.0; MAX_BLOCK], vec![0.0; MAX_BLOCK]],
            deck_r: [vec![0.0; MAX_BLOCK], vec![0.0; MAX_BLOCK]],
            master_l: vec![0.0; MAX_BLOCK],
            master_r: vec![0.0; MAX_BLOCK],
            cue_l: vec![0.0; MAX_BLOCK],
            cue_r: vec![0.0; MAX_BLOCK],
            frames_rendered: 0,
            since_status: 0,
            status_every: (sample_rate / 100) as usize,
            dsp_load: 0.0,
            dsp_load_max: 0.0,
            recorder: None,
            rec_dropped: 0,
        };
        // Default crossfader assignment: deck A left, deck B right.
        let mut e = e;
        e.mixer.ch[0].assign = super::command::XfAssign::A;
        e.mixer.ch[1].assign = super::command::XfAssign::B;
        (e, EngineHandles { commands: ctx, status: srx, events: erx, garbage: grx })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sr
    }

    fn other(d: usize) -> usize {
        1 - d
    }

    fn handle(&mut self, c: Command) {
        use Command::*;
        let ok = |d: usize| d < NUM_DECKS;
        match c {
            Load { deck, track, load_id, timing, cue_point, hot_cues, saved_loop, start_at, play } if ok(deck) => {
                self.decks[deck].load(track, load_id, timing, cue_point, hot_cues, saved_loop, start_at, play)
            }
            Unload { deck } if ok(deck) => self.decks[deck].unload(),
            Play { deck, on } if ok(deck) => {
                if on && self.decks[deck].status().sync_lock {
                    let m = self.decks[Self::other(deck)].sync_ref();
                    self.decks[deck].set_playing(true);
                    self.decks[deck].sync_to(m);
                } else {
                    self.decks[deck].set_playing(on)
                }
            }
            TogglePlay { deck } if ok(deck) => self.decks[deck].toggle_play(),
            Cue { deck, pressed } if ok(deck) => self.decks[deck].cue(pressed),
            SetCuePoint { deck, pos } if ok(deck) => self.decks[deck].set_cue_point(pos),
            Seek { deck, pos } if ok(deck) => self.decks[deck].seek(pos),
            SeekRelative { deck, delta } if ok(deck) => self.decks[deck].seek_relative(delta),
            SetPitch { deck, pitch } if ok(deck) => self.decks[deck].set_pitch(pitch),
            SetPitchRange { deck, range } if ok(deck) => self.decks[deck].set_pitch_range(range),
            PitchBend { deck, amount } if ok(deck) => self.decks[deck].pitch_bend(amount),
            SetKeylock { deck, on } if ok(deck) => self.decks[deck].set_keylock(on),
            SetKeyShift { deck, semitones } if ok(deck) => self.decks[deck].set_key_shift(semitones),
            JogTouch { deck, touched } if ok(deck) => self.decks[deck].jog_touch(touched),
            JogMove { deck, revolutions } if ok(deck) => self.decks[deck].jog_move(revolutions),
            JogSearch { deck, revolutions } if ok(deck) => self.decks[deck].jog_search(revolutions),
            SetJogMode { deck, mode } if ok(deck) => self.decks[deck].set_jog_mode(mode),
            Sync { deck } if ok(deck) => {
                let m = self.decks[Self::other(deck)].sync_ref();
                self.decks[deck].sync_to(m)
            }
            SetSyncLock { deck, on } if ok(deck) => {
                let m = self.decks[Self::other(deck)].sync_ref();
                self.decks[deck].set_sync_lock(on, m);
                if on {
                    // Only one follower at a time.
                    let o = Self::other(deck);
                    self.decks[o].set_sync_lock(false, None);
                }
            }
            SetQuantize { deck, on } if ok(deck) => self.decks[deck].set_quantize(on),
            HotCue { deck, slot, action } if ok(deck) => self.decks[deck].hot_cue(slot, action),
            LoopIn { deck } if ok(deck) => self.decks[deck].loop_in(),
            LoopOut { deck } if ok(deck) => self.decks[deck].loop_out(),
            LoopToggle { deck } if ok(deck) => self.decks[deck].loop_toggle(),
            AutoLoop { deck, beats } if ok(deck) => self.decks[deck].auto_loop(beats),
            LoopScale { deck, factor } if ok(deck) => self.decks[deck].loop_scale(factor),
            SetLoop { deck, start, end, active } if ok(deck) => self.decks[deck].set_loop(start, end, active),
            LoopOff { deck } if ok(deck) => self.decks[deck].loop_off(),
            BeatJump { deck, beats } if ok(deck) => self.decks[deck].beat_jump(beats),
            SetBeatGrid { deck, bpm, first_beat } if ok(deck) => self.decks[deck].set_beat_grid(bpm, first_beat),
            SetSlip { deck, on } if ok(deck) => self.decks[deck].set_slip(on),
            Brake { deck, seconds } if ok(deck) => self.decks[deck].brake(seconds),
            SetStemMute { ch, stem, muted } if ok(ch) && stem < 4 => self.mixer.ch[ch].set_stem_mute(stem, muted),
            SetRecorder { tap } => {
                self.recorder = tap;
                self.rec_dropped = 0;
            }

            SetGain { ch, gain } if ok(ch) => self.mixer.ch[ch].gain.set(gain.clamp(0.0, 4.0)),
            SetEq { ch, band, gain } if ok(ch) => self.mixer.ch[ch].set_eq(band, gain),
            SetFilter { ch, value } if ok(ch) => self.mixer.ch[ch].filter.set(value),
            SetFilterResonance { ch, value } if ok(ch) => self.mixer.ch[ch].filter.set_resonance(value),
            SetVolume { ch, value } if ok(ch) => self.mixer.ch[ch].set_fader(value),
            SetPfl { ch, on } if ok(ch) => self.mixer.ch[ch].pfl = on,
            SetXfAssign { ch, assign } if ok(ch) => self.mixer.ch[ch].assign = assign,
            SetCrossfader { value } => self.mixer.xf_pos = value.clamp(0.0, 1.0),
            SetCrossfaderCurve { curve, reverse } => {
                self.mixer.xf_curve = curve;
                self.mixer.xf_reverse = reverse;
            }
            SetMaster { value } => self.mixer.set_master(value),
            SetCueMix { value } => self.mixer.set_cue_mix(value),
            SetHeadphone { value } => self.mixer.set_headphone(value),
            SetSplitCue { on } => self.mixer.split_cue = on,
            SetLimiter { on } => self.mixer.set_limiter(on),
            SetFxKind { unit, slot, kind } if ok(unit) && slot < super::FX_SLOTS => self.mixer.ch[unit].fx[slot].set_kind(kind),
            SetFxEnabled { unit, slot, on } if ok(unit) && slot < super::FX_SLOTS => self.mixer.ch[unit].fx[slot].set_enabled(on),
            SetFxParams { unit, slot, params } if ok(unit) && slot < super::FX_SLOTS => self.mixer.ch[unit].fx[slot].set_params(params),
            SetTestTone { freq, level } => {
                self.mixer.test_freq = freq.clamp(0.0, 20_000.0);
                self.mixer.test_level = level.clamp(0.0, 0.5);
            }
            other => {
                // Out-of-range deck index: dropped (validated upstream too).
                drop_in_place_safe(other);
            }
        }
    }

    pub fn process_commands(&mut self) {
        while let Ok(c) = self.cmd_rx.pop() {
            self.handle(c);
        }
        for d in self.decks.iter_mut() {
            if let Some(g) = d.garbage.take() {
                if let Err(rtrb::PushError::Full(g)) = self.garbage_tx.push(g) {
                    d.garbage = Some(g); // retry next cycle; never free in RT
                }
            }
        }
    }

    fn render_block(&mut self, n: usize) {
        let refs = [self.decks[0].sync_ref(), self.decks[1].sync_ref()];
        for d in 0..NUM_DECKS {
            let (l, r) = (&mut self.deck_l[d][..n], &mut self.deck_r[d][..n]);
            self.decks[d].render(l, r, refs[1 - d]);
        }
        let bpms = [self.decks[0].current_bpm() as f32, self.decks[1].current_bpm() as f32];
        let (dl0, dl1) = self.deck_l.split_at_mut(1);
        let (dr0, dr1) = self.deck_r.split_at_mut(1);
        let mut decks = [(&mut dl0[0][..n], &mut dr0[0][..n]), (&mut dl1[0][..n], &mut dr1[0][..n])];
        self.mixer.process(&mut decks, bpms, &mut self.master_l[..n], &mut self.master_r[..n], &mut self.cue_l[..n], &mut self.cue_r[..n]);
        if let Some(rec) = self.recorder.as_mut() {
            if rec.slots() >= 2 * n {
                for i in 0..n {
                    let _ = rec.push(self.master_l[i]);
                    let _ = rec.push(self.master_r[i]);
                }
            } else {
                self.rec_dropped += n as u64;
            }
        }
        for d in self.decks.iter_mut() {
            let etx = &mut self.events_tx;
            d.drain_events(|e| {
                let _ = etx.push(e);
            });
        }
        self.frames_rendered += n as u64;
        self.since_status += n;
        if self.since_status >= self.status_every {
            self.since_status = 0;
            self.publish_status();
        }
    }

    fn publish_status(&mut self) {
        if self.status_tx.is_full() {
            return;
        }
        let mut decks = [self.decks[0].status(), self.decks[1].status()];
        for (d, st) in decks.iter_mut().enumerate() {
            st.meter = self.mixer.ch[d].meter.read().into();
        }
        let (mm, cm) = self.mixer.meters();
        let gr = self.mixer.take_gain_reduction();
        let st = EngineStatus {
            decks,
            mixer: MixerStatus {
                crossfader: self.mixer.xf_pos,
                master: self.mixer.master_value,
                cue_mix: self.mixer.cue_mix_value,
                headphone: self.mixer.headphone_value,
                master_meter: mm,
                cue_meter: cm,
                limiter_gain: gr,
                pfl: [self.mixer.ch[0].pfl, self.mixer.ch[1].pfl],
            },
            dsp_load: self.dsp_load,
            dsp_load_max: self.dsp_load_max,
            frames_rendered: self.frames_rendered,
            sample_rate: self.sr,
        };
        self.dsp_load_max = 0.0;
        let _ = self.status_tx.push(st);
    }

    /// Planar render (offline tests / null device). All slices same length.
    pub fn render_planar(&mut self, ml: &mut [f32], mr: &mut [f32], cl: &mut [f32], cr: &mut [f32]) {
        self.process_commands();
        let total = ml.len();
        let mut off = 0;
        while off < total {
            let n = (total - off).min(MAX_BLOCK);
            self.render_block(n);
            ml[off..off + n].copy_from_slice(&self.master_l[..n]);
            mr[off..off + n].copy_from_slice(&self.master_r[..n]);
            cl[off..off + n].copy_from_slice(&self.cue_l[..n]);
            cr[off..off + n].copy_from_slice(&self.cue_r[..n]);
            off += n;
        }
    }

    /// Interleaved render for a device with `channels` channels. If a
    /// `cue_sink` is given, the headphone signal is pushed there (secondary
    /// device) instead of being written to `routing.cue`.
    pub fn render_interleaved<T: FromF32>(
        &mut self,
        out: &mut [T],
        channels: usize,
        routing: &Routing,
        mut cue_sink: Option<&mut rtrb::Producer<[f32; 2]>>,
    ) {
        self.process_commands();
        let frames = out.len() / channels.max(1);
        for v in out.iter_mut() {
            *v = T::from_f32(0.0);
        }
        let mut off = 0;
        while off < frames {
            let n = (frames - off).min(MAX_BLOCK);
            self.render_block(n);
            for i in 0..n {
                let base = (off + i) * channels;
                let (m0, m1) = routing.master;
                if m0 < channels {
                    out[base + m0] = T::from_f32(self.master_l[i]);
                }
                if m1 < channels {
                    out[base + m1] = T::from_f32(self.master_r[i]);
                }
                if let Some((c0, c1)) = routing.cue {
                    if c0 < channels {
                        out[base + c0] = T::from_f32(self.cue_l[i]);
                    }
                    if c1 < channels {
                        out[base + c1] = T::from_f32(self.cue_r[i]);
                    }
                }
                if let Some(sink) = cue_sink.as_deref_mut() {
                    let _ = sink.push([self.cue_l[i], self.cue_r[i]]);
                }
            }
            off += n;
        }
    }

    pub fn update_load(&mut self, elapsed_s: f64, frames: usize) {
        let budget = frames as f64 / self.sr as f64;
        if budget > 0.0 {
            let l = (elapsed_s / budget) as f32;
            self.dsp_load = self.dsp_load * 0.95 + l * 0.05;
            self.dsp_load_max = self.dsp_load_max.max(l);
        }
    }

    /// Convenience for tests: direct hot-cue press (bypasses the queue).
    pub fn press_hot_cue(&mut self, deck: usize, slot: usize) {
        self.decks[deck].hot_cue(slot, HotCueAction::Press);
    }
}

/// Drops a command outside of the hot path. Arc<TrackBuffer> inside a
/// rejected Load would be freed here; Load is validated upstream so this
/// cannot happen in practice, but we never want a silent leak.
#[inline(never)]
fn drop_in_place_safe(c: Command) {
    drop(c);
}

/// Sample conversion for device formats.
pub trait FromF32: Copy {
    fn from_f32(v: f32) -> Self;
}
impl FromF32 for f32 {
    #[inline]
    fn from_f32(v: f32) -> Self {
        v
    }
}
impl FromF32 for i16 {
    #[inline]
    fn from_f32(v: f32) -> Self {
        (v.clamp(-1.0, 1.0) * 32767.0) as i16
    }
}
impl FromF32 for i32 {
    #[inline]
    fn from_f32(v: f32) -> Self {
        (v.clamp(-1.0, 1.0) as f64 * 2147483647.0) as i32
    }
}
impl FromF32 for u16 {
    #[inline]
    fn from_f32(v: f32) -> Self {
        ((v.clamp(-1.0, 1.0) * 32767.0) as i32 + 32768) as u16
    }
}
