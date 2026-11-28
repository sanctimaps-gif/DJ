//! NEXUS DJ — offline music analysis.
//!
//! * [`tempo`]: onset-strength envelope (spectral flux), autocorrelation with
//!   harmonic comb scoring, fine BPM refinement and beat-grid phase fitting.
//! * [`key`]: chromagram (FFT → pitch classes, spectral-peak emphasis) matched
//!   against Krumhansl–Kessler major/minor profiles; mapped to Camelot/Open Key.
//! * [`onset`]: transient detection.
//! * [`waveform`]: 3-band (low/mid/high) peak waveform for colour rendering.
//!
//! The analysis assumes a constant tempo (typical of electronic dance music).
//! Tracks with strong tempo drift get an averaged BPM; the beat grid can then
//! be corrected manually in the application.

pub mod camelot;
pub mod key;
pub mod onset;
pub mod tempo;
pub mod waveform;

use serde::Serialize;

pub use camelot::{camelot_compatible, Key, Mode};
pub use waveform::Waveform;

#[derive(Clone, Debug, Serialize)]
pub struct AnalysisOptions {
    pub bpm_min: f64,
    pub bpm_max: f64,
    pub waveform_pps: f32,
    pub detect_key: bool,
}

impl Default for AnalysisOptions {
    fn default() -> Self {
        Self { bpm_min: 70.0, bpm_max: 180.0, waveform_pps: 150.0, detect_key: true }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct AnalysisResult {
    pub duration: f64,
    pub bpm: f64,
    pub bpm_confidence: f32,
    /// Time (s) of the first beat of the grid, in [0, 60/bpm).
    pub first_beat: f64,
    pub key: Option<Key>,
    pub key_name: String,
    pub camelot: String,
    pub open_key: String,
    pub key_confidence: f32,
    /// Integrated RMS loudness in dBFS (used for auto-gain).
    pub loudness_db: f32,
    pub peak: f32,
    /// Transient (onset) times in seconds.
    pub transients: Vec<f32>,
    #[serde(skip)]
    pub waveform: Waveform,
}

/// Analyzes a stereo track (planar). `sr` is the sample rate of the data.
pub fn analyze(left: &[f32], right: &[f32], sr: u32, opts: &AnalysisOptions) -> AnalysisResult {
    let n = left.len().min(right.len());
    let mono: Vec<f32> = left[..n].iter().zip(&right[..n]).map(|(l, r)| 0.5 * (l + r)).collect();
    let duration = n as f64 / sr.max(1) as f64;

    let env = onset::OnsetEnvelope::compute(&mono, sr);
    let tempo = tempo::estimate(&env, opts.bpm_min, opts.bpm_max);
    let transients = onset::pick_transients(&env, 4_000);
    let (key, key_conf) = if opts.detect_key { key::detect(&mono, sr) } else { (None, 0.0) };
    let waveform = waveform::Waveform::compute(&mono, sr, opts.waveform_pps);

    let mut sum = 0.0f64;
    let mut peak = 0.0f32;
    for (&l, &r) in left[..n].iter().zip(&right[..n]) {
        sum += (l as f64) * (l as f64) + (r as f64) * (r as f64);
        peak = peak.max(l.abs()).max(r.abs());
    }
    let rms = (sum / (2 * n.max(1)) as f64).sqrt();
    let loudness_db = if rms > 1e-9 { (20.0 * rms.log10()) as f32 } else { -120.0 };

    AnalysisResult {
        duration,
        bpm: tempo.bpm,
        bpm_confidence: tempo.confidence,
        first_beat: tempo.first_beat,
        key_name: key.map(|k| k.name()).unwrap_or_default(),
        camelot: key.map(|k| k.camelot()).unwrap_or_default(),
        open_key: key.map(|k| k.open_key()).unwrap_or_default(),
        key,
        key_confidence: key_conf,
        loudness_db,
        peak,
        transients,
        waveform,
    }
}

/// Shared real-FFT magnitude helper.
pub(crate) struct Stft {
    fft: std::sync::Arc<dyn rustfft::Fft<f32>>,
    window: Vec<f32>,
    buf: Vec<rustfft::num_complex::Complex<f32>>,
    scratch: Vec<rustfft::num_complex::Complex<f32>>,
}

impl Stft {
    pub fn new(n: usize) -> Self {
        let mut planner = rustfft::FftPlanner::new();
        let fft = planner.plan_fft_forward(n);
        let scratch = vec![Default::default(); fft.get_inplace_scratch_len()];
        let window = (0..n).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos()).collect();
        Self { fft, window, buf: vec![Default::default(); n], scratch }
    }

    /// Magnitudes of bins 0..n/2 for the frame starting at `start` (may be
    /// negative / beyond the end: zero padded).
    pub fn magnitudes(&mut self, x: &[f32], start: i64, out: &mut [f32]) {
        let n = self.window.len();
        for i in 0..n {
            let k = start + i as i64;
            let v = if k >= 0 && (k as usize) < x.len() { x[k as usize] } else { 0.0 };
            self.buf[i] = rustfft::num_complex::Complex::new(v * self.window[i], 0.0);
        }
        self.fft.process_with_scratch(&mut self.buf, &mut self.scratch);
        for (o, c) in out.iter_mut().zip(self.buf.iter()) {
            *o = c.norm();
        }
    }
}

#[cfg(test)]
pub(crate) mod synth {
    /// Synthetic electronic track: kick on every beat + off-beat noise hats +
    /// sustained chord tones.
    pub fn track(sr: u32, secs: f32, bpm: f32, first_beat: f32, notes: &[f32]) -> Vec<f32> {
        let n = (sr as f32 * secs) as usize;
        let mut out = vec![0.0f32; n];
        let beat = 60.0 / bpm;
        let mut seed = 1u32;
        let mut t = first_beat;
        while t < secs {
            let s = (t * sr as f32) as usize;
            let mut ph = 0.0f32;
            for i in 0..(0.2 * sr as f32) as usize {
                if s + i >= n {
                    break;
                }
                let tt = i as f32 / sr as f32;
                ph += 2.0 * std::f32::consts::PI * (50.0 + 90.0 * (-tt * 30.0).exp()) / sr as f32;
                out[s + i] += 0.8 * ph.sin() * (-tt * 9.0).exp();
            }
            let hs = ((t + beat / 2.0) * sr as f32) as usize;
            for i in 0..(0.03 * sr as f32) as usize {
                if hs + i >= n {
                    break;
                }
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                let r = seed as f32 / u32::MAX as f32 * 2.0 - 1.0;
                out[hs + i] += 0.1 * r * (-(i as f32) / sr as f32 * 90.0).exp();
            }
            t += beat;
        }
        for (i, o) in out.iter_mut().enumerate() {
            let tt = i as f32 / sr as f32;
            for (k, f) in notes.iter().enumerate() {
                *o += 0.08 * (2.0 * std::f32::consts::PI * f * tt + k as f32).sin();
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_analysis_on_synthetic_track() {
        let sr = 44_100;
        let x = synth::track(sr, 30.0, 124.0, 0.25, &[220.0, 261.63, 329.63, 440.0]);
        let r = analyze(&x, &x, sr, &AnalysisOptions::default());
        assert!((r.bpm - 124.0).abs() < 0.05, "bpm {}", r.bpm);
        assert_eq!(r.camelot, "8A", "key {}", r.key_name);
        assert!((r.duration - 30.0).abs() < 0.01);
        assert!(r.transients.len() > 50);
        assert!(r.loudness_db < 0.0 && r.loudness_db > -40.0);
    }
}
