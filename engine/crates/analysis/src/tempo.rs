//! BPM estimation and beat-grid fitting.

use crate::onset::OnsetEnvelope;
use rustfft::num_complex::Complex;

#[derive(Clone, Copy, Debug)]
pub struct TempoEstimate {
    pub bpm: f64,
    pub first_beat: f64,
    pub confidence: f32,
}

fn autocorrelation(x: &[f32], max_lag: usize) -> Vec<f32> {
    let n = x.len();
    let size = (2 * n).next_power_of_two();
    let mut planner = rustfft::FftPlanner::<f32>::new();
    let fwd = planner.plan_fft_forward(size);
    let inv = planner.plan_fft_inverse(size);
    let mean = x.iter().sum::<f32>() / n.max(1) as f32;
    let mut buf: Vec<Complex<f32>> = (0..size).map(|i| Complex::new(if i < n { x[i] - mean } else { 0.0 }, 0.0)).collect();
    fwd.process(&mut buf);
    for c in buf.iter_mut() {
        *c = Complex::new(c.norm_sqr(), 0.0);
    }
    inv.process(&mut buf);
    let norm = buf[0].re.max(1e-12);
    (0..=max_lag.min(n - 1)).map(|l| buf[l].re / norm).collect()
}

#[inline]
fn interp(v: &[f32], pos: f64) -> f32 {
    if pos < 0.0 {
        return 0.0;
    }
    let i = pos.floor() as usize;
    if i + 1 >= v.len() {
        return 0.0;
    }
    let f = (pos - i as f64) as f32;
    v[i] * (1.0 - f) + v[i + 1] * f
}

/// Mean onset strength sampled on a beat grid (period `p` frames, phase `phi`).
fn grid_score(env: &[f32], p: f64, phi: f64) -> f64 {
    let mut s = 0.0f64;
    let mut c = 0usize;
    let mut t = phi;
    let n = env.len() as f64;
    while t < n - 1.0 {
        s += interp(env, t) as f64;
        c += 1;
        t += p;
    }
    if c == 0 { 0.0 } else { s / c as f64 }
}

fn best_phase(env: &[f32], p: f64) -> (f64, f64) {
    let mut best = (0.0, f64::MIN);
    let steps = (p * 2.0).ceil() as usize;
    for k in 0..steps {
        let phi = k as f64 * 0.5;
        let s = grid_score(env, p, phi);
        if s > best.1 {
            best = (phi, s);
        }
    }
    // Local refinement.
    let (mut phi0, mut s0) = best;
    let mut step = 0.25;
    while step > 0.01 {
        for cand in [phi0 - step, phi0 + step] {
            let c = cand.rem_euclid(p);
            let s = grid_score(env, p, c);
            if s > s0 {
                s0 = s;
                phi0 = c;
            }
        }
        step *= 0.5;
    }
    (phi0, s0)
}

pub fn estimate(env: &OnsetEnvelope, bpm_min: f64, bpm_max: f64) -> TempoEstimate {
    let fps = env.fps;
    let v = &env.values;
    if v.len() < (fps * 4.0) as usize {
        return TempoEstimate { bpm: 0.0, first_beat: 0.0, confidence: 0.0 };
    }
    let (bpm_min, bpm_max) = (bpm_min.max(40.0), bpm_max.min(250.0).max(bpm_min + 10.0));
    let max_lag = (60.0 * fps / 40.0 * 4.0) as usize + 4;
    let acf = autocorrelation(v, max_lag);

    // Coarse: harmonic comb over the ACF.
    let mut scores = Vec::new();
    let mut bpm = bpm_min;
    while bpm <= bpm_max {
        let lag = 60.0 * fps / bpm;
        let mut s = 0.0f32;
        for k in 1..=4 {
            s += interp(&acf, lag * k as f64) / (k as f32).sqrt();
        }
        // Sub-beat (8th note) periodicity supports the faster metrical level.
        s += 0.5 * interp(&acf, lag * 0.5);
        scores.push((bpm, s));
        bpm += 0.05;
    }
    let (coarse, coarse_score) = scores.iter().cloned().fold((0.0, f32::MIN), |a, b| if b.1 > a.1 { b } else { a });
    let mean_score = scores.iter().map(|s| s.1).sum::<f32>() / scores.len() as f32;
    let max_s = coarse_score.max(1e-6);

    // Fine: maximize beat-grid alignment over ±0.6 BPM.
    let mut best = (coarse, 0.0, f64::MIN);
    let mut b = coarse - 0.6;
    while b <= coarse + 0.6 {
        let p = 60.0 * fps / b;
        let (phi, s) = best_phase(v, p);
        if s > best.2 {
            best = (b, phi, s);
        }
        b += 0.01;
    }
    let (mut bpm, mut phi, _) = best;
    // Snap to integer BPM when very close (most produced music is integer).
    let r = bpm.round();
    if (bpm - r).abs() < 0.04 {
        bpm = r;
        phi = best_phase(v, 60.0 * fps / bpm).0;
    } else {
        bpm = (bpm * 100.0).round() / 100.0;
    }
    // Choose between the on-beat and off-beat phase using the low band only
    // (kicks), since broadband hats on the off-beat can dominate the flux.
    let p = 60.0 * fps / bpm;
    let alt = (phi + p / 2.0).rem_euclid(p);
    if grid_score(&env.low, p, alt) > grid_score(&env.low, p, phi) * 1.1 {
        phi = alt;
    }
    let period_s = 60.0 / bpm;
    let first_beat = env.frame_time(phi).rem_euclid(period_s);
    let confidence = ((max_s - mean_score) / max_s).clamp(0.0, 1.0);
    TempoEstimate { bpm, first_beat, confidence }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onset::OnsetEnvelope;
    use crate::synth;

    fn run(bpm: f32, first: f32) -> TempoEstimate {
        let sr = 44_100;
        let x = synth::track(sr, 40.0, bpm, first, &[]);
        estimate(&OnsetEnvelope::compute(&x, sr), 70.0, 180.0)
    }

    #[test]
    fn detects_common_tempos() {
        for bpm in [85.0, 100.0, 120.0, 124.0, 128.0, 140.0, 174.0] {
            let e = run(bpm, 0.1);
            assert!((e.bpm - bpm as f64).abs() < 0.05, "expected {bpm}, got {}", e.bpm);
        }
    }

    #[test]
    fn detects_fractional_tempo() {
        let e = run(126.5, 0.0);
        assert!((e.bpm - 126.5).abs() < 0.05, "got {}", e.bpm);
    }

    #[test]
    fn beat_grid_phase_is_accurate() {
        for first in [0.3f32, 0.1, 0.0] {
            let e = run(128.0, first);
            let period = 60.0 / 128.0;
            let d = (e.first_beat - first as f64).rem_euclid(period);
            let d = d.min(period - d);
            println!("first {first} got {} signed {}", e.first_beat, (e.first_beat - first as f64 + period/2.0).rem_euclid(period) - period/2.0);
            assert!(d < 0.006, "first beat {first}: got {} (err {d})", e.first_beat);
        }
    }
}
