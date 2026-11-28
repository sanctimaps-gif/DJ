//! MixerEngine: channel strips (gain, 3-band EQ, filter, FX, fader, PFL,
//! meters), crossfader, master bus with limiter, cue/headphone bus.

use super::command::{EqBand, XfAssign};
use super::status::Meter as MeterStatus;
use super::{FX_SLOTS, MAX_BLOCK, NUM_DECKS};
use nexus_dsp::{crossfader_gains, CrossfaderCurve, DjFilter, EffectSlot, Limiter, Meter, Smoothed, ThreeBandEq};

pub struct Channel {
    pub gain: Smoothed,
    pub eq: ThreeBandEq,
    eq_gains: (f32, f32, f32),
    pub filter: DjFilter,
    pub fx: Vec<EffectSlot>,
    pub fader: Smoothed,
    pub fader_value: f32,
    pub pfl: bool,
    pub assign: XfAssign,
    pub meter: Meter,
    xf_gain: Smoothed,
    stems: StemIsolator,
}

/// Approximate stem isolation with classic DSP (no AI model):
/// * vocal  ≈ centre (mid) channel, 250 Hz – 4.5 kHz band
/// * inst   = signal − vocal estimate
/// * bass   ≈ < 150 Hz (Linkwitz-Riley 24 dB/oct)
/// * drums  ≈ transients (fast vs slow envelope)
/// It is *not* an AI stem separation like Rekordbox / Serato stems.
pub struct StemIsolator {
    gains: [Smoothed; 4],
    muted: [bool; 4],
    v_hp: [nexus_dsp::Biquad; 2],
    v_lp: [nexus_dsp::Biquad; 2],
    b_l: [nexus_dsp::Biquad; 2],
    b_r: [nexus_dsp::Biquad; 2],
    env_fast: f32,
    env_slow: f32,
    a_fast: f32,
    r_fast: f32,
    r_slow: f32,
}

impl StemIsolator {
    fn new(sr: f32) -> Self {
        use nexus_dsp::biquad::Coeffs;
        let s = sr as f64;
        let q = std::f64::consts::FRAC_1_SQRT_2;
        let bq = |c| nexus_dsp::Biquad::new(c);
        Self {
            gains: std::array::from_fn(|_| Smoothed::new(1.0, 15.0, sr)),
            muted: [false; 4],
            v_hp: [bq(Coeffs::highpass(250.0, q, s)), bq(Coeffs::highpass(250.0, q, s))],
            v_lp: [bq(Coeffs::lowpass(4_500.0, q, s)), bq(Coeffs::lowpass(4_500.0, q, s))],
            b_l: [bq(Coeffs::highpass(150.0, q, s)), bq(Coeffs::highpass(150.0, q, s))],
            b_r: [bq(Coeffs::highpass(150.0, q, s)), bq(Coeffs::highpass(150.0, q, s))],
            env_fast: 0.0,
            env_slow: 0.0,
            a_fast: 1.0 - (-1.0 / (0.0005 * sr)).exp(),
            r_fast: 1.0 - (-1.0 / (0.015 * sr)).exp(),
            r_slow: 1.0 - (-1.0 / (0.180 * sr)).exp(),
        }
    }

    fn idle(&self) -> bool {
        !self.muted.iter().any(|m| *m) && self.gains.iter().all(|g| g.is_settled())
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.idle() {
            return;
        }
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gv = self.gains[0].next();
            let gi = self.gains[1].next();
            let gb = self.gains[2].next();
            let gd = self.gains[3].next();
            let m = 0.5 * (*l + *r);
            let v0 = self.v_hp[0].process(m);
            let v1 = self.v_hp[1].process(v0);
            let v2 = self.v_lp[0].process(v1);
            let v = self.v_lp[1].process(v2);
            // Bass: crossfade between the full signal and its high-passed version.
            let hl0 = self.b_l[0].process(*l);
            let hl = self.b_l[1].process(hl0);
            let hr0 = self.b_r[0].process(*r);
            let hr = self.b_r[1].process(hr0);
            let xl = gb * *l + (1.0 - gb) * hl;
            let xr = gb * *r + (1.0 - gb) * hr;
            let ol = gv * v + gi * (xl - v);
            let or = gv * v + gi * (xr - v);
            let a = m.abs();
            self.env_fast += (a - self.env_fast) * if a > self.env_fast { self.a_fast } else { self.r_fast };
            self.env_slow += (a - self.env_slow) * self.r_slow;
            let t = ((self.env_fast - self.env_slow) / (self.env_fast + 1e-6)).clamp(0.0, 1.0);
            let dg = 1.0 - (1.0 - gd) * (t * 1.6).min(1.0);
            *l = nexus_dsp::sanitize(ol * dg);
            *r = nexus_dsp::sanitize(or * dg);
        }
    }
}

impl Channel {
    fn new(sr: f32) -> Self {
        Self {
            gain: Smoothed::new(1.0, 10.0, sr),
            eq: ThreeBandEq::new(sr),
            eq_gains: (1.0, 1.0, 1.0),
            filter: DjFilter::new(sr),
            fx: (0..FX_SLOTS).map(|_| EffectSlot::new(sr)).collect(),
            fader: Smoothed::new(1.0, 8.0, sr),
            fader_value: 1.0,
            pfl: false,
            assign: XfAssign::Thru,
            meter: Meter::new(sr),
            xf_gain: Smoothed::new(1.0, 5.0, sr),
            stems: StemIsolator::new(sr),
        }
    }

    pub fn set_stem_mute(&mut self, stem: usize, muted: bool) {
        self.stems.muted[stem] = muted;
        self.stems.gains[stem].set(if muted { 0.0 } else { 1.0 });
    }

    pub fn stem_mutes(&self) -> [bool; 4] {
        self.stems.muted
    }

    pub fn set_eq(&mut self, band: EqBand, g: f32) {
        match band {
            EqBand::Low => self.eq_gains.0 = g,
            EqBand::Mid => self.eq_gains.1 = g,
            EqBand::High => self.eq_gains.2 = g,
        }
        self.eq.set_gains(self.eq_gains.0, self.eq_gains.1, self.eq_gains.2);
    }

    pub fn eq_gains(&self) -> (f32, f32, f32) {
        self.eq_gains
    }

    /// Fader position 0..1 → gain (audio taper ≈ x²; 0.75 ≈ -5 dB).
    pub fn set_fader(&mut self, v: f32) {
        let v = v.clamp(0.0, 1.0);
        self.fader_value = v;
        self.fader.set(v * v);
    }
}

pub struct Mixer {
    sr: f32,
    pub ch: Vec<Channel>,
    pub xf_pos: f32,
    pub xf_curve: CrossfaderCurve,
    pub xf_reverse: bool,
    master: Smoothed,
    pub master_value: f32,
    cue_mix: Smoothed,
    pub cue_mix_value: f32,
    headphone: Smoothed,
    pub headphone_value: f32,
    pub split_cue: bool,
    limiter: Limiter,
    hp_limiter: Limiter,
    pub master_meter: Meter,
    pub cue_meter: Meter,
    last_gr: f32,
    // scratch buffers
    cue_l: Vec<f32>,
    cue_r: Vec<f32>,
    tmp_l: Vec<f32>,
    tmp_r: Vec<f32>,
    test_phase: f32,
    pub test_freq: f32,
    pub test_level: f32,
}

impl Mixer {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate as f32;
        Self {
            sr,
            ch: (0..NUM_DECKS).map(|_| Channel::new(sr)).collect(),
            xf_pos: 0.5,
            xf_curve: CrossfaderCurve::Smooth,
            xf_reverse: false,
            master: Smoothed::new(0.8, 10.0, sr),
            master_value: 0.8,
            cue_mix: Smoothed::new(0.0, 10.0, sr),
            cue_mix_value: 0.0,
            headphone: Smoothed::new(0.8, 10.0, sr),
            headphone_value: 0.8,
            split_cue: false,
            limiter: Limiter::new(sr, -0.3, 1.5, 120.0),
            hp_limiter: Limiter::new(sr, -1.0, 1.5, 120.0),
            master_meter: Meter::new(sr),
            cue_meter: Meter::new(sr),
            last_gr: 1.0,
            cue_l: vec![0.0; MAX_BLOCK],
            cue_r: vec![0.0; MAX_BLOCK],
            tmp_l: vec![0.0; MAX_BLOCK],
            tmp_r: vec![0.0; MAX_BLOCK],
            test_phase: 0.0,
            test_freq: 0.0,
            test_level: 0.0,
        }
    }

    pub fn set_master(&mut self, v: f32) {
        self.master_value = v.clamp(0.0, 1.0);
        let g = self.master_value * self.master_value * 1.25;
        self.master.set(g);
    }
    pub fn set_cue_mix(&mut self, v: f32) {
        self.cue_mix_value = v.clamp(0.0, 1.0);
        self.cue_mix.set(self.cue_mix_value);
    }
    pub fn set_headphone(&mut self, v: f32) {
        self.headphone_value = v.clamp(0.0, 1.0);
        self.headphone.set(self.headphone_value * self.headphone_value * 1.25);
    }
    pub fn set_limiter(&mut self, on: bool) {
        self.limiter.set_enabled(on);
    }
    pub fn take_gain_reduction(&mut self) -> f32 {
        let g = self.limiter.take_gain_reduction();
        self.last_gr = g;
        g
    }

    /// Mixes the decks. `decks[d]` = (left, right) pre-rendered deck audio
    /// (processed in place). Writes master and cue/headphone outputs.
    /// `bpms[d]` = deck tempo for beat-synced FX.
    #[allow(clippy::too_many_arguments)]
    pub fn process(
        &mut self,
        decks: &mut [(&mut [f32], &mut [f32]); NUM_DECKS],
        bpms: [f32; NUM_DECKS],
        master_l: &mut [f32],
        master_r: &mut [f32],
        cue_l_out: &mut [f32],
        cue_r_out: &mut [f32],
    ) {
        let n = master_l.len();
        master_l.iter_mut().for_each(|v| *v = 0.0);
        master_r.iter_mut().for_each(|v| *v = 0.0);
        self.cue_l[..n].iter_mut().for_each(|v| *v = 0.0);
        self.cue_r[..n].iter_mut().for_each(|v| *v = 0.0);
        let (ga, gb) = crossfader_gains(self.xf_pos, self.xf_curve, self.xf_reverse);
        let mut any_pfl = false;

        for (d, (l, r)) in decks.iter_mut().enumerate() {
            let ch = &mut self.ch[d];
            let l = &mut l[..n];
            let r = &mut r[..n];
            // Trim gain
            for (a, b) in l.iter_mut().zip(r.iter_mut()) {
                let g = ch.gain.next();
                *a *= g;
                *b *= g;
            }
            ch.stems.process(l, r);
            ch.eq.process(l, r);
            ch.filter.process(l, r);
            for fx in ch.fx.iter_mut() {
                fx.process(l, r, bpms[d]);
            }
            ch.meter.process(l, r);
            if ch.pfl {
                any_pfl = true;
                for i in 0..n {
                    self.cue_l[i] += l[i];
                    self.cue_r[i] += r[i];
                }
            }
            let xf = match ch.assign {
                XfAssign::A => ga,
                XfAssign::B => gb,
                XfAssign::Thru => 1.0,
            };
            ch.xf_gain.set(xf);
            for i in 0..n {
                let g = ch.fader.next() * ch.xf_gain.next();
                master_l[i] += l[i] * g;
                master_r[i] += r[i] * g;
            }
        }

        // Test tone (device check)
        if self.test_level > 0.0 && self.test_freq > 0.0 {
            let inc = self.test_freq / self.sr;
            for i in 0..n {
                let s = (self.test_phase * std::f32::consts::TAU).sin() * self.test_level;
                self.test_phase = (self.test_phase + inc).fract();
                master_l[i] += s;
                master_r[i] += s;
            }
        }

        for i in 0..n {
            let g = self.master.next();
            master_l[i] *= g;
            master_r[i] *= g;
        }
        self.limiter.process(master_l, master_r);
        self.master_meter.process(master_l, master_r);

        // Headphones: cue bus blended with master.
        let tl = &mut self.tmp_l[..n];
        let tr = &mut self.tmp_r[..n];
        for i in 0..n {
            let mix = self.cue_mix.next();
            let hp = self.headphone.next();
            let (cl, cr) = if any_pfl { (self.cue_l[i], self.cue_r[i]) } else { (0.0, 0.0) };
            // When no PFL is engaged, headphones follow the master mix.
            let cue_amt = if any_pfl { 1.0 - mix } else { 0.0 };
            let mst_amt = if any_pfl { mix } else { 1.0 };
            if self.split_cue {
                tl[i] = 0.5 * (cl + cr) * hp;
                tr[i] = 0.5 * (master_l[i] + master_r[i]) * hp;
            } else {
                tl[i] = (cl * cue_amt + master_l[i] * mst_amt) * hp;
                tr[i] = (cr * cue_amt + master_r[i] * mst_amt) * hp;
            }
        }
        self.hp_limiter.process(tl, tr);
        self.cue_meter.process(tl, tr);
        cue_l_out[..n].copy_from_slice(tl);
        cue_r_out[..n].copy_from_slice(tr);
    }

    pub fn meters(&mut self) -> (MeterStatus, MeterStatus) {
        (self.master_meter.read().into(), self.cue_meter.read().into())
    }
}
