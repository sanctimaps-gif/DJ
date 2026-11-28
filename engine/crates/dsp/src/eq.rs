//! Three-band DJ isolator EQ built from Linkwitz-Riley 24 dB/oct crossovers.
//!
//! The signal is split into LOW / MID / HIGH bands which are summed back with
//! independent gains. With all gains at unity the sum is phase-coherent and
//! magnitude-flat (an all-pass), and a gain of zero fully *kills* a band, as
//! on professional DJ mixers.

use crate::biquad::{Biquad, Coeffs};
use crate::smooth::Smoothed;

const Q_BUTTER: f64 = std::f64::consts::FRAC_1_SQRT_2;
pub const DEFAULT_LOW_XOVER: f64 = 250.0;
pub const DEFAULT_HIGH_XOVER: f64 = 2_500.0;
/// Maximum boost accepted for a band (+6 dB).
pub const MAX_BAND_GAIN: f32 = 1.995;

#[derive(Clone, Copy, Debug)]
struct Lr4 {
    a: Biquad,
    b: Biquad,
}

impl Lr4 {
    fn new(c: Coeffs) -> Self {
        Self { a: Biquad::new(c), b: Biquad::new(c) }
    }
    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        self.b.process(self.a.process(x))
    }
    fn reset(&mut self) {
        self.a.reset();
        self.b.reset();
    }
}

#[derive(Clone, Copy, Debug)]
struct Channel {
    lp1: Lr4,
    hp1: Lr4,
    lp2: Lr4,
    hp2: Lr4,
    /// Phase compensation applied to the low band so that it stays aligned
    /// with the (mid + high) split performed at the second crossover.
    ap_low: Biquad,
}

impl Channel {
    fn new(sr: f64, f1: f64, f2: f64) -> Self {
        Self {
            lp1: Lr4::new(Coeffs::lowpass(f1, Q_BUTTER, sr)),
            hp1: Lr4::new(Coeffs::highpass(f1, Q_BUTTER, sr)),
            lp2: Lr4::new(Coeffs::lowpass(f2, Q_BUTTER, sr)),
            hp2: Lr4::new(Coeffs::highpass(f2, Q_BUTTER, sr)),
            ap_low: Biquad::new(Coeffs::allpass(f2, Q_BUTTER, sr)),
        }
    }

    #[inline]
    fn process(&mut self, x: f32, gl: f32, gm: f32, gh: f32) -> f32 {
        let low = self.ap_low.process(self.lp1.process(x));
        let rest = self.hp1.process(x);
        let mid = self.lp2.process(rest);
        let high = self.hp2.process(rest);
        low * gl + mid * gm + high * gh
    }

    fn reset(&mut self) {
        self.lp1.reset();
        self.hp1.reset();
        self.lp2.reset();
        self.hp2.reset();
        self.ap_low.reset();
    }
}

#[derive(Clone, Debug)]
pub struct ThreeBandEq {
    l: Channel,
    r: Channel,
    low: Smoothed,
    mid: Smoothed,
    high: Smoothed,
}

impl ThreeBandEq {
    pub fn new(sample_rate: f32) -> Self {
        Self::with_crossovers(sample_rate, DEFAULT_LOW_XOVER, DEFAULT_HIGH_XOVER)
    }

    pub fn with_crossovers(sample_rate: f32, f1: f64, f2: f64) -> Self {
        let sr = sample_rate as f64;
        Self {
            l: Channel::new(sr, f1, f2),
            r: Channel::new(sr, f1, f2),
            low: Smoothed::new(1.0, 8.0, sample_rate),
            mid: Smoothed::new(1.0, 8.0, sample_rate),
            high: Smoothed::new(1.0, 8.0, sample_rate),
        }
    }

    /// Linear band gains: 0.0 = kill, 1.0 = unity, up to `MAX_BAND_GAIN`.
    pub fn set_gains(&mut self, low: f32, mid: f32, high: f32) {
        self.low.set(low.clamp(0.0, MAX_BAND_GAIN));
        self.mid.set(mid.clamp(0.0, MAX_BAND_GAIN));
        self.high.set(high.clamp(0.0, MAX_BAND_GAIN));
    }

    pub fn is_flat(&self) -> bool {
        self.low.is_settled() && self.mid.is_settled() && self.high.is_settled()
            && self.low.target() == 1.0 && self.mid.target() == 1.0 && self.high.target() == 1.0
    }

    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let gl = self.low.next();
            let gm = self.mid.next();
            let gh = self.high.next();
            *l = self.l.process(*l, gl, gm, gh);
            *r = self.r.process(*r, gl, gm, gh);
        }
    }

    pub fn reset(&mut self) {
        self.l.reset();
        self.r.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::*;

    fn run(eq: &mut ThreeBandEq, freq: f32) -> f32 {
        let sr = 48_000.0;
        let mut l = sine(freq, sr, 24_000, 0.5);
        let mut r = l.clone();
        eq.process(&mut l, &mut r);
        rms(&l, 6_000) / (0.5 / 2f32.sqrt())
    }

    #[test]
    fn flat_at_unity() {
        for f in [40.0, 120.0, 250.0, 800.0, 2_500.0, 6_000.0, 12_000.0] {
            let mut eq = ThreeBandEq::new(48_000.0);
            let g = run(&mut eq, f);
            assert!((g - 1.0).abs() < 0.03, "freq {f}: gain {g}");
        }
    }

    #[test]
    fn kill_low_removes_bass() {
        let mut eq = ThreeBandEq::new(48_000.0);
        eq.set_gains(0.0, 1.0, 1.0);
        let g = run(&mut eq, 50.0);
        assert!(g < 0.05, "bass not killed: {g}");
        let mut eq = ThreeBandEq::new(48_000.0);
        eq.set_gains(0.0, 1.0, 1.0);
        let g = run(&mut eq, 5_000.0);
        assert!(g > 0.9, "high damaged by low kill: {g}");
    }

    #[test]
    fn kill_high_and_mid() {
        let mut eq = ThreeBandEq::new(48_000.0);
        eq.set_gains(1.0, 1.0, 0.0);
        assert!(run(&mut eq, 10_000.0) < 0.05);
        let mut eq = ThreeBandEq::new(48_000.0);
        eq.set_gains(1.0, 0.0, 1.0);
        assert!(run(&mut eq, 800.0) < 0.12);
    }

    #[test]
    fn boost_increases_level() {
        let mut eq = ThreeBandEq::new(48_000.0);
        eq.set_gains(MAX_BAND_GAIN, 1.0, 1.0);
        let g = run(&mut eq, 50.0);
        assert!(g > 1.8, "boost too small: {g}");
    }
}
