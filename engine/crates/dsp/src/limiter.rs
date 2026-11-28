//! Look-ahead brick-wall peak limiter protecting the master output from
//! saturation. Stereo-linked. The look-ahead window plus a box-filtered
//! min-hold envelope guarantees the gain applied to a sample is never higher
//! than the gain required by that sample (no overs), without hard clipping.

#[derive(Clone, Debug)]
pub struct Limiter {
    threshold: f32,
    look: usize,
    // Delay line (stereo), length == look.
    dl: Vec<f32>,
    dr: Vec<f32>,
    // Raw gain history for the min-hold window.
    graw: Vec<f32>,
    // Min-hold output history for the moving average.
    hold: Vec<f32>,
    hold_sum: f64,
    idx: usize,
    release_step: f32,
    released: f32,
    gain_reduction: f32,
    enabled: bool,
}

impl Limiter {
    /// `lookahead_ms` ~1.5 ms; `release_ms` ~120 ms.
    pub fn new(sample_rate: f32, threshold_db: f32, lookahead_ms: f32, release_ms: f32) -> Self {
        let look = ((lookahead_ms * 0.001 * sample_rate).round() as usize).max(4);
        Self {
            threshold: crate::db_to_gain(threshold_db),
            look,
            dl: vec![0.0; look],
            dr: vec![0.0; look],
            graw: vec![1.0; look],
            hold: vec![1.0; look],
            hold_sum: look as f64,
            idx: 0,
            release_step: 1.0 / (release_ms * 0.001 * sample_rate).max(1.0),
            released: 1.0,
            gain_reduction: 1.0,
            enabled: true,
        }
    }

    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
    }

    /// Latency introduced by the limiter, in frames.
    pub fn latency(&self) -> usize {
        self.look - 1
    }

    /// Lowest gain applied since the last call (1.0 = no reduction).
    pub fn take_gain_reduction(&mut self) -> f32 {
        let g = self.gain_reduction;
        self.gain_reduction = 1.0;
        g
    }

    pub fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
        let n = self.look;
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let peak = l.abs().max(r.abs());
            let g = if peak > self.threshold && self.enabled { self.threshold / peak } else { 1.0 };
            let i = self.idx;
            self.graw[i] = g;
            // Min over the last `look` raw gains.
            let mut m = 1.0f32;
            for &v in self.graw.iter() {
                m = m.min(v);
            }
            // Release: recover slowly, attack immediately.
            self.released = (self.released + self.release_step).min(m);
            let h = self.released;
            self.hold_sum += h as f64 - self.hold[i] as f64;
            self.hold[i] = h;
            let gain = (self.hold_sum / n as f64) as f32;

            // Delay line: output the sample written `look - 1` steps ago.
            let out_idx = (i + 1) % n;
            let ol = self.dl[out_idx];
            let or = self.dr[out_idx];
            self.dl[i] = *l;
            self.dr[i] = *r;
            self.idx = out_idx;

            let mut yl = ol * gain;
            let mut yr = or * gain;
            // Safety net — should be unreachable in practice.
            yl = yl.clamp(-1.0, 1.0);
            yr = yr.clamp(-1.0, 1.0);
            *l = crate::sanitize(yl);
            *r = crate::sanitize(yr);
            self.gain_reduction = self.gain_reduction.min(gain);
        }
        // Periodically re-sync the running sum to kill floating drift.
        self.hold_sum = self.hold.iter().map(|&v| v as f64).sum();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::*;

    #[test]
    fn never_exceeds_threshold() {
        let mut lim = Limiter::new(48_000.0, -0.3, 1.5, 100.0);
        let thr = crate::db_to_gain(-0.3) + 1e-4;
        let mut l = sine(100.0, 48_000.0, 48_000, 3.0);
        // Add sharp spikes.
        for i in (0..l.len()).step_by(997) {
            l[i] = 8.0;
        }
        let mut r = l.clone();
        for (cl, cr) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
            lim.process(cl, cr);
        }
        let max = l.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
        assert!(max <= thr, "limiter over: {max}");
    }

    #[test]
    fn transparent_below_threshold() {
        let mut lim = Limiter::new(48_000.0, -0.3, 1.5, 100.0);
        let x = sine(440.0, 48_000.0, 4_800, 0.5);
        let mut l = x.clone();
        let mut r = x.clone();
        lim.process(&mut l, &mut r);
        let d = lim.latency();
        for i in d..x.len() {
            assert!((l[i] - x[i - d]).abs() < 1e-5);
        }
        let _ = rms(&l, 0);
    }
}
