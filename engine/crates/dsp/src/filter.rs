//! Single-knob DJ filter (LPF on the left, HPF on the right) built on a
//! topology-preserving-transform state-variable filter (Cytomic / A. Simper).

use crate::smooth::Smoothed;

#[derive(Clone, Copy, Debug, Default)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct SvfOut {
    pub low: f32,
    pub band: f32,
    pub high: f32,
}

impl Svf {
    /// `g = tan(pi * fc / sr)`, `k = 1 / Q`.
    #[inline]
    pub fn tick(&mut self, x: f32, g: f32, k: f32) -> SvfOut {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = crate::sanitize(2.0 * v1 - self.ic1);
        self.ic2 = crate::sanitize(2.0 * v2 - self.ic2);
        SvfOut { low: v2, band: v1, high: x - k * v1 - v2 }
    }

    pub fn reset(&mut self) {
        self.ic1 = 0.0;
        self.ic2 = 0.0;
    }
}

#[inline]
pub fn svf_g(freq: f32, sr: f32) -> f32 {
    (std::f32::consts::PI * freq.clamp(10.0, sr * 0.45) / sr).tan()
}

const DEAD_ZONE: f32 = 0.02;

/// Knob value in [-1, 1]. 0 = bypass, -1 = LPF fully closed (~40 Hz),
/// +1 = HPF fully open (~12 kHz).
#[derive(Clone, Debug)]
pub struct DjFilter {
    sr: f32,
    l: Svf,
    r: Svf,
    knob: Smoothed,
    wet: Smoothed,
    resonance: f32,
}

impl DjFilter {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sr: sample_rate,
            l: Svf::default(),
            r: Svf::default(),
            knob: Smoothed::new(0.0, 15.0, sample_rate),
            wet: Smoothed::new(0.0, 10.0, sample_rate),
            resonance: 0.3,
        }
    }

    pub fn set(&mut self, knob: f32) {
        let k = knob.clamp(-1.0, 1.0);
        self.knob.set(k);
        self.wet.set(if k.abs() < DEAD_ZONE { 0.0 } else { 1.0 });
    }

    /// 0..1 resonance amount.
    pub fn set_resonance(&mut self, r: f32) {
        self.resonance = r.clamp(0.0, 1.0);
    }

    pub fn is_bypassed(&self) -> bool {
        self.wet.is_settled() && self.wet.target() == 0.0
    }

    fn cutoff(&self, k: f32) -> (f32, bool) {
        if k < 0.0 {
            // LPF: 20 kHz -> 40 Hz, exponential.
            let t = (-k).min(1.0);
            (20_000.0 * (40.0f32 / 20_000.0).powf(t), true)
        } else {
            let t = k.min(1.0);
            (20.0 * (12_000.0f32 / 20.0).powf(t), false)
        }
    }

    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        if self.is_bypassed() {
            return;
        }
        let q = 0.707 + self.resonance * 4.0;
        let k_damp = 1.0 / q;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let knob = self.knob.next();
            let wet = self.wet.next();
            let (fc, is_lp) = self.cutoff(knob);
            let g = svf_g(fc, self.sr);
            let ol = self.l.tick(*l, g, k_damp);
            let or = self.r.tick(*r, g, k_damp);
            let (yl, yr) = if is_lp { (ol.low, or.low) } else { (ol.high, or.high) };
            *l = *l + (yl - *l) * wet;
            *r = *r + (yr - *r) * wet;
        }
        if self.is_bypassed() {
            self.l.reset();
            self.r.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::*;

    #[test]
    fn center_is_bypass() {
        let mut f = DjFilter::new(48_000.0);
        let mut l = sine(5_000.0, 48_000.0, 4_800, 0.5);
        let orig = l.clone();
        let mut r = l.clone();
        f.set(0.0);
        f.process(&mut l, &mut r);
        assert_eq!(l, orig);
    }

    #[test]
    fn lpf_removes_highs_hpf_removes_lows() {
        let mut f = DjFilter::new(48_000.0);
        f.set(-0.8);
        let mut l = sine(8_000.0, 48_000.0, 48_000, 0.5);
        let mut r = l.clone();
        f.process(&mut l, &mut r);
        assert!(rms(&l, 10_000) < 0.02);

        let mut f = DjFilter::new(48_000.0);
        f.set(0.8);
        let mut l = sine(60.0, 48_000.0, 48_000, 0.5);
        let mut r = l.clone();
        f.process(&mut l, &mut r);
        assert!(rms(&l, 10_000) < 0.02);
    }
}
