//! RBJ-cookbook biquad filters, transposed direct form II, f64 state.

use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, Default)]
pub struct Coeffs {
    pub b0: f64,
    pub b1: f64,
    pub b2: f64,
    pub a1: f64,
    pub a2: f64,
}

impl Coeffs {
    pub const IDENTITY: Coeffs = Coeffs { b0: 1.0, b1: 0.0, b2: 0.0, a1: 0.0, a2: 0.0 };

    fn norm(b0: f64, b1: f64, b2: f64, a0: f64, a1: f64, a2: f64) -> Self {
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0 }
    }

    fn w0(freq: f64, sr: f64) -> (f64, f64) {
        let f = freq.clamp(1.0, sr * 0.49);
        let w = 2.0 * PI * f / sr;
        (w.cos(), w.sin())
    }

    pub fn lowpass(freq: f64, q: f64, sr: f64) -> Self {
        let (c, s) = Self::w0(freq, sr);
        let alpha = s / (2.0 * q);
        Self::norm((1.0 - c) / 2.0, 1.0 - c, (1.0 - c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
    }

    pub fn highpass(freq: f64, q: f64, sr: f64) -> Self {
        let (c, s) = Self::w0(freq, sr);
        let alpha = s / (2.0 * q);
        Self::norm((1.0 + c) / 2.0, -(1.0 + c), (1.0 + c) / 2.0, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
    }

    pub fn allpass(freq: f64, q: f64, sr: f64) -> Self {
        let (c, s) = Self::w0(freq, sr);
        let alpha = s / (2.0 * q);
        Self::norm(1.0 - alpha, -2.0 * c, 1.0 + alpha, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
    }

    pub fn bandpass(freq: f64, q: f64, sr: f64) -> Self {
        let (c, s) = Self::w0(freq, sr);
        let alpha = s / (2.0 * q);
        Self::norm(alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * c, 1.0 - alpha)
    }

    pub fn peaking(freq: f64, q: f64, gain_db: f64, sr: f64) -> Self {
        let (c, s) = Self::w0(freq, sr);
        let a = 10f64.powf(gain_db / 40.0);
        let alpha = s / (2.0 * q);
        Self::norm(1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a, 1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a)
    }

    /// Magnitude response at `freq` (used by tests and UI curves).
    pub fn magnitude(&self, freq: f64, sr: f64) -> f64 {
        let w = 2.0 * PI * freq / sr;
        let (c1, s1) = (w.cos(), w.sin());
        let (c2, s2) = ((2.0 * w).cos(), (2.0 * w).sin());
        let nr = self.b0 + self.b1 * c1 + self.b2 * c2;
        let ni = -(self.b1 * s1 + self.b2 * s2);
        let dr = 1.0 + self.a1 * c1 + self.a2 * c2;
        let di = -(self.a1 * s1 + self.a2 * s2);
        ((nr * nr + ni * ni) / (dr * dr + di * di)).sqrt()
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Biquad {
    pub c: Coeffs,
    z1: f64,
    z2: f64,
}

impl Default for Biquad {
    fn default() -> Self {
        Self { c: Coeffs::IDENTITY, z1: 0.0, z2: 0.0 }
    }
}

impl Biquad {
    pub fn new(c: Coeffs) -> Self {
        Self { c, z1: 0.0, z2: 0.0 }
    }

    #[inline]
    pub fn process(&mut self, x: f32) -> f32 {
        let x = x as f64;
        let y = self.c.b0 * x + self.z1;
        self.z1 = self.c.b1 * x - self.c.a1 * y + self.z2;
        self.z2 = self.c.b2 * x - self.c.a2 * y;
        if !y.is_finite() {
            self.reset();
            return 0.0;
        }
        y as f32
    }

    pub fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::*;

    #[test]
    fn lowpass_attenuates_high_frequencies() {
        let sr = 48_000.0;
        let mut f = Biquad::new(Coeffs::lowpass(500.0, 0.707, sr as f64));
        let x = sine(8_000.0, sr, 48_000, 1.0);
        let y: Vec<f32> = x.iter().map(|&v| f.process(v)).collect();
        assert!(rms(&y, 1000) < 0.02);
    }

    #[test]
    fn allpass_is_flat() {
        let c = Coeffs::allpass(1000.0, 0.707, 48_000.0);
        for f in [50.0, 500.0, 1000.0, 5000.0, 15000.0] {
            assert!((c.magnitude(f, 48_000.0) - 1.0).abs() < 1e-9);
        }
    }
}
