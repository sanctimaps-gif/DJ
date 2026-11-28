//! DJ effects. Every effect instance is pre-allocated inside an
//! [`EffectSlot`]; switching effect type in the audio thread is a simple
//! index change (no allocation).
//!
//! Effect families:
//! * "send" effects (Echo, Delay, Reverb): `out = dry + wet * fx(in)`; when the
//!   effect is switched off only its *input* is closed so tails ring out
//!   naturally (like a hardware FX return).
//! * "insert" effects (Filter, Flanger, Phaser, Noise): `out = lerp(dry, fx, wet)`.

use crate::filter::{svf_g, Svf};
use crate::smooth::Smoothed;
use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum EffectKind {
    None = 0,
    Echo = 1,
    Reverb = 2,
    Filter = 3,
    Flanger = 4,
    Phaser = 5,
    Delay = 6,
    Noise = 7,
}

impl EffectKind {
    pub const ALL: [EffectKind; 7] = [
        EffectKind::Echo,
        EffectKind::Reverb,
        EffectKind::Filter,
        EffectKind::Flanger,
        EffectKind::Phaser,
        EffectKind::Delay,
        EffectKind::Noise,
    ];

    pub fn from_name(s: &str) -> Option<Self> {
        Some(match s.to_ascii_lowercase().as_str() {
            "none" | "" => EffectKind::None,
            "echo" => EffectKind::Echo,
            "reverb" => EffectKind::Reverb,
            "filter" => EffectKind::Filter,
            "flanger" => EffectKind::Flanger,
            "phaser" => EffectKind::Phaser,
            "delay" => EffectKind::Delay,
            "noise" => EffectKind::Noise,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            EffectKind::None => "none",
            EffectKind::Echo => "echo",
            EffectKind::Reverb => "reverb",
            EffectKind::Filter => "filter",
            EffectKind::Flanger => "flanger",
            EffectKind::Phaser => "phaser",
            EffectKind::Delay => "delay",
            EffectKind::Noise => "noise",
        }
    }

    pub fn is_send(self) -> bool {
        matches!(self, EffectKind::Echo | EffectKind::Delay | EffectKind::Reverb)
    }
}

/// User parameters for one slot. All values are normalized 0..1 except
/// `beats` (beat fraction for tempo-synced effects, e.g. 0.25, 0.5, 1, 2…).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectParams {
    pub wet: f32,
    /// Main intensity (feedback / room size / depth / level, depending on effect).
    pub p1: f32,
    /// Secondary parameter (damping / resonance / color …).
    pub p2: f32,
    pub beats: f32,
    /// When false, time-based effects ignore BPM and use `beats * 500 ms`.
    pub bpm_sync: bool,
}

impl Default for EffectParams {
    fn default() -> Self {
        Self { wet: 0.5, p1: 0.5, p2: 0.5, beats: 0.5, bpm_sync: true }
    }
}

// ---------------------------------------------------------------------------
// Delay line helper
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
struct DelayLine {
    buf: Vec<f32>,
    w: usize,
}

impl DelayLine {
    fn new(len: usize) -> Self {
        Self { buf: vec![0.0; len.max(4)], w: 0 }
    }
    #[inline]
    fn push(&mut self, x: f32) {
        self.buf[self.w] = x;
        self.w = (self.w + 1) % self.buf.len();
    }
    /// Fractional read `d` samples in the past (d >= 1).
    #[inline]
    fn read(&self, d: f32) -> f32 {
        let n = self.buf.len();
        let d = d.clamp(1.0, (n - 2) as f32);
        let di = d.floor() as usize;
        let frac = d - di as f32;
        let i0 = (self.w + n - di) % n;
        let i1 = (self.w + n - di - 1) % n;
        self.buf[i0] * (1.0 - frac) + self.buf[i1] * frac
    }
    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
    }
}

fn beat_seconds(p: &EffectParams, bpm: f32) -> f32 {
    let beats = p.beats.clamp(1.0 / 32.0, 32.0);
    if p.bpm_sync && bpm > 20.0 {
        beats * 60.0 / bpm
    } else {
        beats * 0.5
    }
}

// ---------------------------------------------------------------------------
// Echo: feedback delay with high damping in the loop (tape-like).
// ---------------------------------------------------------------------------
#[derive(Clone, Debug)]
struct Echo {
    l: DelayLine,
    r: DelayLine,
    time: Smoothed,
    lp_l: f32,
    lp_r: f32,
}

impl Echo {
    fn new(sr: f32) -> Self {
        let n = (sr * 4.1) as usize;
        Self { l: DelayLine::new(n), r: DelayLine::new(n), time: Smoothed::new(sr * 0.25, 60.0, sr), lp_l: 0.0, lp_r: 0.0 }
    }
    #[inline]
    fn tick(&mut self, xl: f32, xr: f32, p: &EffectParams, sr: f32, bpm: f32) -> (f32, f32) {
        self.time.set((beat_seconds(p, bpm) * sr).min(sr * 4.0));
        let d = self.time.next();
        let fb = p.p1.clamp(0.0, 1.0) * 0.92;
        let damp = 0.15 + p.p2.clamp(0.0, 1.0) * 0.8;
        let yl = self.l.read(d);
        let yr = self.r.read(d);
        self.lp_l = crate::sanitize(self.lp_l + (yl - self.lp_l) * (1.0 - damp * 0.9));
        self.lp_r = crate::sanitize(self.lp_r + (yr - self.lp_r) * (1.0 - damp * 0.9));
        self.l.push(xl + self.lp_l * fb);
        self.r.push(xr + self.lp_r * fb);
        (yl, yr)
    }
    fn clear(&mut self) {
        self.l.clear();
        self.r.clear();
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }
}

// ---------------------------------------------------------------------------
// Delay: clean stereo ping-pong delay.
// ---------------------------------------------------------------------------
#[derive(Clone, Debug)]
struct PingPong {
    l: DelayLine,
    r: DelayLine,
    time: Smoothed,
}

impl PingPong {
    fn new(sr: f32) -> Self {
        let n = (sr * 4.1) as usize;
        Self { l: DelayLine::new(n), r: DelayLine::new(n), time: Smoothed::new(sr * 0.25, 60.0, sr) }
    }
    #[inline]
    fn tick(&mut self, xl: f32, xr: f32, p: &EffectParams, sr: f32, bpm: f32) -> (f32, f32) {
        self.time.set((beat_seconds(p, bpm) * sr).min(sr * 4.0));
        let d = self.time.next();
        let fb = p.p1.clamp(0.0, 1.0) * 0.9;
        // p2 = stereo width of the ping-pong (0 = mono delay, 1 = full ping-pong)
        let width = p.p2.clamp(0.0, 1.0);
        let yl = self.l.read(d);
        let yr = self.r.read(d);
        let mono = 0.5 * (xl + xr);
        let in_l = mono * (1.0 - 0.5 * width) + xl * 0.0;
        let in_r = mono * (0.5 * (1.0 - width));
        self.l.push(crate::sanitize(in_l + yr * fb));
        self.r.push(crate::sanitize(in_r + yl * fb));
        (yl, yr)
    }
    fn clear(&mut self) {
        self.l.clear();
        self.r.clear();
    }
}

// ---------------------------------------------------------------------------
// Reverb: Freeverb (Jezar) — 8 parallel combs + 4 series allpasses / channel.
// ---------------------------------------------------------------------------
#[derive(Clone, Debug)]
struct Comb {
    buf: Vec<f32>,
    i: usize,
    store: f32,
}
impl Comb {
    fn new(n: usize) -> Self {
        Self { buf: vec![0.0; n.max(1)], i: 0, store: 0.0 }
    }
    #[inline]
    fn tick(&mut self, x: f32, fb: f32, damp: f32) -> f32 {
        let y = self.buf[self.i];
        self.store = crate::sanitize(y * (1.0 - damp) + self.store * damp);
        self.buf[self.i] = x + self.store * fb;
        self.i = (self.i + 1) % self.buf.len();
        y
    }
    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
        self.store = 0.0;
    }
}
#[derive(Clone, Debug)]
struct Allpass {
    buf: Vec<f32>,
    i: usize,
}
impl Allpass {
    fn new(n: usize) -> Self {
        Self { buf: vec![0.0; n.max(1)], i: 0 }
    }
    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let b = self.buf[self.i];
        let y = -x + b;
        self.buf[self.i] = crate::sanitize(x + b * 0.5);
        self.i = (self.i + 1) % self.buf.len();
        y
    }
    fn clear(&mut self) {
        self.buf.iter_mut().for_each(|v| *v = 0.0);
    }
}

#[derive(Clone, Debug)]
struct Reverb {
    cl: Vec<Comb>,
    cr: Vec<Comb>,
    al: Vec<Allpass>,
    ar: Vec<Allpass>,
}

impl Reverb {
    fn new(sr: f32) -> Self {
        const COMBS: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
        const APS: [usize; 4] = [556, 441, 341, 225];
        const SPREAD: usize = 23;
        let s = sr / 44_100.0;
        let sc = |n: usize| ((n as f32) * s) as usize;
        Self {
            cl: COMBS.iter().map(|&n| Comb::new(sc(n))).collect(),
            cr: COMBS.iter().map(|&n| Comb::new(sc(n + SPREAD))).collect(),
            al: APS.iter().map(|&n| Allpass::new(sc(n))).collect(),
            ar: APS.iter().map(|&n| Allpass::new(sc(n + SPREAD))).collect(),
        }
    }
    #[inline]
    fn tick(&mut self, xl: f32, xr: f32, p: &EffectParams) -> (f32, f32) {
        let room = 0.7 + p.p1.clamp(0.0, 1.0) * 0.28;
        let damp = p.p2.clamp(0.0, 1.0) * 0.4;
        let input = (xl + xr) * 0.015;
        let mut ol = 0.0;
        let mut or = 0.0;
        for c in self.cl.iter_mut() {
            ol += c.tick(input, room, damp);
        }
        for c in self.cr.iter_mut() {
            or += c.tick(input, room, damp);
        }
        for a in self.al.iter_mut() {
            ol = a.tick(ol);
        }
        for a in self.ar.iter_mut() {
            or = a.tick(or);
        }
        (ol * 3.0, or * 3.0)
    }
    fn clear(&mut self) {
        self.cl.iter_mut().chain(self.cr.iter_mut()).for_each(|c| c.clear());
        self.al.iter_mut().chain(self.ar.iter_mut()).for_each(|a| a.clear());
    }
}

// ---------------------------------------------------------------------------
// LFO
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, Debug, Default)]
struct Lfo {
    phase: f32,
}
impl Lfo {
    /// Returns a sine in [0, 1], period = `period_s` seconds.
    #[inline]
    fn tick(&mut self, period_s: f32, sr: f32) -> f32 {
        self.phase += 1.0 / (period_s.max(0.01) * sr);
        if self.phase >= 1.0 {
            self.phase -= 1.0;
        }
        0.5 - 0.5 * (2.0 * PI * self.phase).cos()
    }
}

// ---------------------------------------------------------------------------
// Filter FX: resonant low-pass sweep with optional beat-synced LFO.
// ---------------------------------------------------------------------------
#[derive(Clone, Debug)]
struct AutoFilter {
    l: Svf,
    r: Svf,
    lfo: Lfo,
    cut: Smoothed,
}
impl AutoFilter {
    fn new(sr: f32) -> Self {
        Self { l: Svf::default(), r: Svf::default(), lfo: Lfo::default(), cut: Smoothed::new(0.5, 20.0, sr) }
    }
    #[inline]
    fn tick(&mut self, xl: f32, xr: f32, p: &EffectParams, sr: f32, bpm: f32) -> (f32, f32) {
        self.cut.set(p.p1.clamp(0.0, 1.0));
        let base = self.cut.next();
        // LFO modulation depth fixed at 0.35 of the range, period = beats.
        let lfo = self.lfo.tick(beat_seconds(p, bpm) * 4.0, sr);
        let pos = (base * 0.75 + lfo * 0.25).clamp(0.0, 1.0);
        let fc = 80.0 * (16_000.0f32 / 80.0).powf(pos);
        let g = svf_g(fc, sr);
        let k = 1.0 / (0.707 + p.p2.clamp(0.0, 1.0) * 6.0);
        (self.l.tick(xl, g, k).low, self.r.tick(xr, g, k).low)
    }
    fn clear(&mut self) {
        self.l.reset();
        self.r.reset();
    }
}

// ---------------------------------------------------------------------------
// Flanger
// ---------------------------------------------------------------------------
#[derive(Clone, Debug)]
struct Flanger {
    l: DelayLine,
    r: DelayLine,
    lfo: Lfo,
    fb_l: f32,
    fb_r: f32,
}
impl Flanger {
    fn new(sr: f32) -> Self {
        let n = (sr * 0.02) as usize + 8;
        Self { l: DelayLine::new(n), r: DelayLine::new(n), lfo: Lfo::default(), fb_l: 0.0, fb_r: 0.0 }
    }
    #[inline]
    fn tick(&mut self, xl: f32, xr: f32, p: &EffectParams, sr: f32, bpm: f32) -> (f32, f32) {
        let m = self.lfo.tick(beat_seconds(p, bpm) * 8.0, sr);
        let depth = p.p1.clamp(0.0, 1.0);
        let d_ms = 0.6 + m * depth * 7.0;
        let d = d_ms * 0.001 * sr;
        let fb = p.p2.clamp(0.0, 1.0) * 0.85;
        self.l.push(crate::sanitize(xl + self.fb_l * fb));
        self.r.push(crate::sanitize(xr + self.fb_r * fb));
        let yl = self.l.read(d);
        let yr = self.r.read(d * 1.07);
        self.fb_l = yl;
        self.fb_r = yr;
        (0.5 * (xl + yl), 0.5 * (xr + yr))
    }
    fn clear(&mut self) {
        self.l.clear();
        self.r.clear();
        self.fb_l = 0.0;
        self.fb_r = 0.0;
    }
}

// ---------------------------------------------------------------------------
// Phaser: 6 first-order all-pass stages swept by an LFO.
// ---------------------------------------------------------------------------
#[derive(Clone, Debug)]
struct Phaser {
    zl: [f32; 6],
    zr: [f32; 6],
    lfo: Lfo,
    fb_l: f32,
    fb_r: f32,
}
impl Phaser {
    fn new() -> Self {
        Self { zl: [0.0; 6], zr: [0.0; 6], lfo: Lfo::default(), fb_l: 0.0, fb_r: 0.0 }
    }
    #[inline]
    fn stages(z: &mut [f32; 6], x: f32, a: f32) -> f32 {
        let mut y = x;
        for s in z.iter_mut() {
            let out = -a * y + *s;
            *s = crate::sanitize(y + a * out);
            y = out;
        }
        y
    }
    #[inline]
    fn tick(&mut self, xl: f32, xr: f32, p: &EffectParams, sr: f32, bpm: f32) -> (f32, f32) {
        let m = self.lfo.tick(beat_seconds(p, bpm) * 8.0, sr);
        let depth = p.p1.clamp(0.0, 1.0);
        let fc = 200.0 * (1.0 + m * depth * 20.0);
        let t = (PI * fc / sr).tan();
        let a = (1.0 - t) / (1.0 + t);
        let fb = p.p2.clamp(0.0, 1.0) * 0.7;
        let yl = Self::stages(&mut self.zl, xl + self.fb_l * fb, a);
        let yr = Self::stages(&mut self.zr, xr + self.fb_r * fb, a);
        self.fb_l = yl;
        self.fb_r = yr;
        (0.5 * (xl + yl), 0.5 * (xr + yr))
    }
    fn clear(&mut self) {
        self.zl = [0.0; 6];
        self.zr = [0.0; 6];
        self.fb_l = 0.0;
        self.fb_r = 0.0;
    }
}

// ---------------------------------------------------------------------------
// Noise: filtered white noise riser/sweep layered over the signal.
// ---------------------------------------------------------------------------
#[derive(Clone, Debug)]
struct Noise {
    seed: u32,
    l: Svf,
    r: Svf,
    color: Smoothed,
}
impl Noise {
    fn new(sr: f32) -> Self {
        Self { seed: 0x1234_5678, l: Svf::default(), r: Svf::default(), color: Smoothed::new(0.5, 30.0, sr) }
    }
    #[inline]
    fn rnd(&mut self) -> f32 {
        // xorshift32
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }
    #[inline]
    fn tick(&mut self, xl: f32, xr: f32, p: &EffectParams, sr: f32) -> (f32, f32) {
        self.color.set(p.p2.clamp(0.0, 1.0));
        let fc = 150.0 * (12_000.0f32 / 150.0).powf(self.color.next());
        let g = svf_g(fc, sr);
        let level = p.p1.clamp(0.0, 1.0) * 0.35;
        let nl = self.rnd();
        let nr = self.rnd();
        let bl = self.l.tick(nl, g, 0.7).band;
        let br = self.r.tick(nr, g, 0.7).band;
        (xl + bl * level, xr + br * level)
    }
    fn clear(&mut self) {
        self.l.reset();
        self.r.reset();
    }
}

// ---------------------------------------------------------------------------
// Slot
// ---------------------------------------------------------------------------

/// One effect slot with all effect types pre-allocated.
#[derive(Clone, Debug)]
pub struct EffectSlot {
    sr: f32,
    kind: EffectKind,
    enabled: bool,
    params: EffectParams,
    input_gate: Smoothed,
    mix: Smoothed,
    tail_energy: f32,
    echo: Echo,
    delay: PingPong,
    reverb: Reverb,
    filter: AutoFilter,
    flanger: Flanger,
    phaser: Phaser,
    noise: Noise,
}

impl EffectSlot {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sr: sample_rate,
            kind: EffectKind::None,
            enabled: false,
            params: EffectParams::default(),
            input_gate: Smoothed::new(0.0, 5.0, sample_rate),
            mix: Smoothed::new(0.0, 10.0, sample_rate),
            tail_energy: 0.0,
            echo: Echo::new(sample_rate),
            delay: PingPong::new(sample_rate),
            reverb: Reverb::new(sample_rate),
            filter: AutoFilter::new(sample_rate),
            flanger: Flanger::new(sample_rate),
            phaser: Phaser::new(),
            noise: Noise::new(sample_rate),
        }
    }

    pub fn kind(&self) -> EffectKind {
        self.kind
    }
    pub fn enabled(&self) -> bool {
        self.enabled
    }
    pub fn params(&self) -> EffectParams {
        self.params
    }

    pub fn set_kind(&mut self, kind: EffectKind) {
        if kind != self.kind {
            self.kind = kind;
            self.clear_all();
            self.mix.reset(0.0);
            self.input_gate.reset(0.0);
            self.apply_targets();
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
        self.apply_targets();
    }

    pub fn set_params(&mut self, p: EffectParams) {
        self.params = p;
        self.apply_targets();
    }

    fn apply_targets(&mut self) {
        let on = self.enabled && self.kind != EffectKind::None;
        let wet = self.params.wet.clamp(0.0, 1.0);
        if self.kind.is_send() {
            self.input_gate.set(if on { 1.0 } else { 0.0 });
            self.mix.set(wet);
        } else {
            self.input_gate.set(1.0);
            self.mix.set(if on { wet } else { 0.0 });
        }
    }

    fn clear_all(&mut self) {
        self.echo.clear();
        self.delay.clear();
        self.reverb.clear();
        self.filter.clear();
        self.flanger.clear();
        self.phaser.clear();
        self.noise.clear();
        self.tail_energy = 0.0;
    }

    /// True if the slot currently produces no audible change.
    pub fn is_idle(&self) -> bool {
        if self.kind == EffectKind::None {
            return true;
        }
        if self.kind.is_send() {
            !self.enabled && self.input_gate.is_settled() && self.tail_energy < 1e-9
        } else {
            self.mix.is_settled() && self.mix.target() == 0.0
        }
    }

    /// Processes a block in place. `bpm` is the current deck tempo (0 if unknown).
    pub fn process(&mut self, left: &mut [f32], right: &mut [f32], bpm: f32) {
        if self.is_idle() {
            return;
        }
        let sr = self.sr;
        let p = self.params;
        let send = self.kind.is_send();
        let mut energy = 0.0f32;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gate = self.input_gate.next();
            let mix = self.mix.next();
            let (dl, dr) = (*l, *r);
            let (il, ir) = (dl * gate, dr * gate);
            let (wl, wr) = match self.kind {
                EffectKind::Echo => self.echo.tick(il, ir, &p, sr, bpm),
                EffectKind::Delay => self.delay.tick(il, ir, &p, sr, bpm),
                EffectKind::Reverb => self.reverb.tick(il, ir, &p),
                EffectKind::Filter => self.filter.tick(il, ir, &p, sr, bpm),
                EffectKind::Flanger => self.flanger.tick(il, ir, &p, sr, bpm),
                EffectKind::Phaser => self.phaser.tick(il, ir, &p, sr, bpm),
                EffectKind::Noise => self.noise.tick(il, ir, &p, sr),
                EffectKind::None => (dl, dr),
            };
            if send {
                energy += wl * wl + wr * wr;
                *l = dl + wl * mix;
                *r = dr + wr * mix;
            } else {
                *l = dl + (wl - dl) * mix;
                *r = dr + (wr - dr) * mix;
            }
        }
        if send {
            self.tail_energy = energy / left.len().max(1) as f32;
            if !self.enabled && self.tail_energy < 1e-9 && self.input_gate.is_settled() {
                self.clear_all();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::*;

    fn impulse_response(kind: EffectKind, n: usize) -> Vec<f32> {
        let mut s = EffectSlot::new(48_000.0);
        s.set_kind(kind);
        s.set_params(EffectParams { wet: 1.0, p1: 0.6, p2: 0.5, beats: 0.25, bpm_sync: true });
        s.set_enabled(true);
        // Let smoothers settle.
        let mut z = vec![0.0; 48_000];
        let mut z2 = z.clone();
        s.process(&mut z, &mut z2, 120.0);
        let mut l = vec![0.0; n];
        l[0] = 1.0;
        let mut r = l.clone();
        for (cl, cr) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
            s.process(cl, cr, 120.0);
        }
        l
    }

    #[test]
    fn echo_repeats_at_beat_time() {
        // 1/4 beat at 120 BPM = 125 ms = 6000 samples.
        let ir = impulse_response(EffectKind::Echo, 20_000);
        let around: f32 = ir[5_990..6_010].iter().map(|v| v.abs()).sum();
        assert!(around > 0.3, "no echo at 125ms: {around}");
        let before: f32 = ir[100..5_900].iter().map(|v| v.abs()).sum();
        assert!(before < 0.05);
    }

    #[test]
    fn reverb_produces_tail() {
        let ir = impulse_response(EffectKind::Reverb, 48_000);
        assert!(rms(&ir[4_000..24_000], 0) > 1e-4);
    }

    #[test]
    fn all_effects_are_stable_and_finite() {
        for kind in EffectKind::ALL {
            let mut s = EffectSlot::new(48_000.0);
            s.set_kind(kind);
            s.set_params(EffectParams { wet: 1.0, p1: 1.0, p2: 1.0, beats: 1.0, bpm_sync: true });
            s.set_enabled(true);
            let mut l = sine(220.0, 48_000.0, 96_000, 0.9);
            let mut r = l.clone();
            for (cl, cr) in l.chunks_mut(512).zip(r.chunks_mut(512)) {
                s.process(cl, cr, 128.0);
            }
            let max = l.iter().chain(r.iter()).fold(0.0f32, |a, &b| a.max(b.abs()));
            assert!(l.iter().all(|v| v.is_finite()), "{kind:?} produced NaN");
            assert!(max < 8.0, "{kind:?} unstable: {max}");
        }
    }

    #[test]
    fn disabled_insert_is_bypass() {
        let mut s = EffectSlot::new(48_000.0);
        s.set_kind(EffectKind::Phaser);
        s.set_enabled(false);
        let mut l = sine(440.0, 48_000.0, 1024, 0.5);
        let orig = l.clone();
        let mut r = l.clone();
        s.process(&mut l, &mut r, 120.0);
        assert_eq!(l, orig);
    }

    #[test]
    fn echo_tail_rings_out_after_disable() {
        let mut s = EffectSlot::new(48_000.0);
        s.set_kind(EffectKind::Echo);
        s.set_params(EffectParams { wet: 1.0, p1: 0.7, p2: 0.2, beats: 0.25, bpm_sync: true });
        s.set_enabled(true);
        let mut l = sine(440.0, 48_000.0, 4_800, 0.5);
        let mut r = l.clone();
        s.process(&mut l, &mut r, 120.0);
        s.set_enabled(false);
        let mut l = vec![0.0; 12_000];
        let mut r = l.clone();
        s.process(&mut l, &mut r, 120.0);
        assert!(rms(&l, 0) > 1e-3, "tail should continue after disabling");
    }
}
