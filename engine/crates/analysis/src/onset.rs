//! Onset-strength envelope (log-magnitude spectral flux) and transient picking.

use crate::Stft;

pub const FRAME: usize = 1024;
pub const HOP: usize = 128;

pub struct OnsetEnvelope {
    /// Onset strength per frame (>= 0, detrended).
    pub values: Vec<f32>,
    /// Low-band (< ~200 Hz) onset strength, used to locate kicks.
    pub low: Vec<f32>,
    /// Frames per second.
    pub fps: f64,
    /// Detection latency (s): the flux peaks before the true onset because the
    /// Hann window's steepest slope precedes its centre. Measured ≈ 0.317·N/fs.
    pub latency: f64,
}

/// Decimates to ~22 kHz with a light anti-alias low-pass. Returns (signal, rate).
pub(crate) fn decimate(x: &[f32], sr: u32, target: f32) -> (Vec<f32>, f64) {
    let d = ((sr as f32 / target).round() as usize).max(1);
    if d == 1 {
        return (x.to_vec(), sr as f64);
    }
    let cutoff = (sr as f64 / d as f64) * 0.45;
    let c = nexus_dsp::biquad::Coeffs::lowpass(cutoff, 0.707, sr as f64);
    let mut f1 = nexus_dsp::Biquad::new(c);
    let mut f2 = nexus_dsp::Biquad::new(c);
    let mut out = Vec::with_capacity(x.len() / d + 1);
    for (i, &v) in x.iter().enumerate() {
        let y = f2.process(f1.process(v));
        if i % d == 0 {
            out.push(y);
        }
    }
    (out, sr as f64 / d as f64)
}

/// Subtracts a 0.4 s moving average and half-wave rectifies.
fn detrend(raw: &[f32], fps: f64) -> Vec<f32> {
    let w = ((0.4 * fps) as usize).max(1);
    let mut prefix = vec![0.0f64; raw.len() + 1];
    for (i, &v) in raw.iter().enumerate() {
        prefix[i + 1] = prefix[i] + v as f64;
    }
    (0..raw.len())
        .map(|i| {
            let a = i.saturating_sub(w);
            let b = (i + w + 1).min(raw.len());
            let mean = (prefix[b] - prefix[a]) / (b - a) as f64;
            (raw[i] as f64 - mean).max(0.0) as f32
        })
        .collect()
}

impl OnsetEnvelope {
    pub fn compute(mono: &[f32], sr: u32) -> Self {
        let (x, fs) = decimate(mono, sr, 22_050.0);
        let frames = x.len() / HOP + 1;
        let mut stft = Stft::new(FRAME);
        let nb = FRAME / 2;
        // Only use bins up to ~10 kHz.
        let max_bin = ((10_000.0 / fs * FRAME as f64) as usize).min(nb);
        let low_bin = ((200.0 / fs * FRAME as f64) as usize).max(1);
        let mut mag = vec![0.0f32; FRAME];
        let mut prev = vec![0.0f32; nb];
        let mut raw = Vec::with_capacity(frames);
        let mut raw_low = Vec::with_capacity(frames);
        for f in 0..frames {
            let start = (f * HOP) as i64 - (FRAME / 2) as i64;
            stft.magnitudes(&x, start, &mut mag);
            let mut flux = 0.0f32;
            let mut flux_low = 0.0f32;
            for b in 1..max_bin {
                let v = (1.0 + 1000.0 * mag[b]).ln();
                let d = v - prev[b];
                if d > 0.0 {
                    // Emphasize the kick region.
                    if b < low_bin {
                        flux += 2.0 * d;
                        flux_low += d;
                    } else {
                        flux += d;
                    }
                }
                prev[b] = v;
            }
            raw.push(flux);
            raw_low.push(flux_low);
        }
        let fps = fs / HOP as f64;
        Self { values: detrend(&raw, fps), low: detrend(&raw_low, fps), fps, latency: 0.317 * FRAME as f64 / fs }
    }

    pub fn frame_time(&self, frame: f64) -> f64 {
        frame / self.fps + self.latency
    }
}

/// Peak-picks onsets: local maxima above an adaptive threshold
/// (local mean + 1.5 · local std over ±1 s), minimum spacing 60 ms.
pub fn pick_transients(env: &OnsetEnvelope, max_count: usize) -> Vec<f32> {
    let v = &env.values;
    let n = v.len();
    if n < 3 {
        return vec![];
    }
    let w = env.fps as usize;
    let mut p1 = vec![0.0f64; n + 1];
    let mut p2 = vec![0.0f64; n + 1];
    for i in 0..n {
        p1[i + 1] = p1[i] + v[i] as f64;
        p2[i + 1] = p2[i] + (v[i] as f64) * (v[i] as f64);
    }
    let min_gap = (0.06 * env.fps).ceil() as usize;
    let mut out: Vec<(usize, f32)> = Vec::new();
    for i in 1..n - 1 {
        if v[i] < v[i - 1] || v[i] < v[i + 1] || v[i] <= 0.0 {
            continue;
        }
        let a = i.saturating_sub(w);
        let b = (i + w + 1).min(n);
        let cnt = (b - a) as f64;
        let mean = (p1[b] - p1[a]) / cnt;
        let var = ((p2[b] - p2[a]) / cnt - mean * mean).max(0.0);
        if (v[i] as f64) < mean + 1.5 * var.sqrt() {
            continue;
        }
        if let Some(&(last, lv)) = out.last() {
            if i - last < min_gap {
                if v[i] > lv {
                    out.pop();
                } else {
                    continue;
                }
            }
        }
        out.push((i, v[i]));
    }
    if out.len() > max_count {
        // Keep the strongest, then restore time order.
        out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
        out.truncate(max_count);
        out.sort_by_key(|a| a.0);
    }
    out.into_iter().map(|(i, _)| env.frame_time(i as f64) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transients_on_beats() {
        let sr = 44_100;
        let x = crate::synth::track(sr, 10.0, 120.0, 0.0, &[]);
        let env = OnsetEnvelope::compute(&x, sr);
        let t = pick_transients(&env, 1000);
        // Each kick (every 0.5 s) must have a detected transient within 20 ms.
        for k in 1..19 {
            let beat = k as f32 * 0.5;
            assert!(t.iter().any(|&o| (o - beat).abs() < 0.02), "missing onset at {beat}: {t:?}");
        }
    }
}
