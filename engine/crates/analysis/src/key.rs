//! Key detection from a long-term chromagram.

use crate::camelot::{Key, Mode};
use crate::onset::decimate;
use crate::Stft;

// Krumhansl–Kessler key profiles.
const MAJOR: [f32; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR: [f32; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];

const N: usize = 8192;
const HOP: usize = 4096;

fn pearson(a: &[f32; 12], b: &[f32; 12]) -> f32 {
    let ma = a.iter().sum::<f32>() / 12.0;
    let mb = b.iter().sum::<f32>() / 12.0;
    let mut num = 0.0;
    let mut da = 0.0;
    let mut db = 0.0;
    for i in 0..12 {
        let x = a[i] - ma;
        let y = b[i] - mb;
        num += x * y;
        da += x * x;
        db += y * y;
    }
    num / (da * db).sqrt().max(1e-12)
}

/// Long-term chroma vector (index 0 = C).
pub fn chroma(mono: &[f32], sr: u32) -> [f32; 12] {
    let (x, fs) = decimate(mono, sr, 11_025.0);
    let mut stft = Stft::new(N);
    let mut mag = vec![0.0f32; N];
    let nb = N / 2;
    // Pre-compute bin -> (pitch class, weight) for 55 Hz .. 2 kHz.
    let mut map: Vec<(usize, u8, f32)> = Vec::new();
    for b in 1..nb {
        let f = b as f64 * fs / N as f64;
        if !(52.0..=2_100.0).contains(&f) {
            continue;
        }
        let midi = 69.0 + 12.0 * (f / 440.0).log2();
        let nearest = midi.round();
        let dev = (midi - nearest).abs();
        let w = (1.0 - 2.0 * dev).max(0.0) as f32;
        if w > 0.0 {
            map.push((b, (nearest as i64).rem_euclid(12) as u8, w));
        }
    }
    let mut total = [0.0f32; 12];
    let mut prefix = vec![0.0f32; nb + 1];
    let mut start = 0usize;
    while start + N <= x.len().max(N) {
        stft.magnitudes(&x, start as i64, &mut mag);
        // Spectral peak emphasis: subtract a local mean (±8 bins).
        for b in 0..nb {
            prefix[b + 1] = prefix[b] + mag[b];
        }
        let mut frame = [0.0f32; 12];
        for &(b, pc, w) in &map {
            let a = b.saturating_sub(8);
            let e = (b + 9).min(nb);
            let local = (prefix[e] - prefix[a]) / (e - a) as f32;
            let v = (mag[b] - local).max(0.0);
            frame[pc as usize] += v * w;
        }
        let m = frame.iter().cloned().fold(0.0, f32::max);
        if m > 1e-6 {
            for i in 0..12 {
                total[i] += frame[i] / m;
            }
        }
        start += HOP;
        if x.len() < N {
            break;
        }
    }
    total
}

/// Returns the detected key and a confidence (0..1, margin between the best
/// and second-best candidate).
pub fn detect(mono: &[f32], sr: u32) -> (Option<Key>, f32) {
    let c = chroma(mono, sr);
    if c.iter().sum::<f32>() <= 1e-6 {
        return (None, 0.0);
    }
    let mut scores: Vec<(Key, f32)> = Vec::with_capacity(24);
    for tonic in 0..12u8 {
        for (mode, prof) in [(Mode::Major, &MAJOR), (Mode::Minor, &MINOR)] {
            let mut rot = [0.0f32; 12];
            for i in 0..12 {
                rot[(i + tonic as usize) % 12] = prof[i];
            }
            scores.push((Key::new(tonic, mode), pearson(&c, &rot)));
        }
    }
    scores.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
    let conf = (scores[0].1 - scores[1].1).clamp(0.0, 1.0) * 4.0;
    (Some(scores[0].0), conf.min(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tones(notes: &[f32], secs: f32, sr: u32) -> Vec<f32> {
        let n = (secs * sr as f32) as usize;
        (0..n)
            .map(|i| {
                let t = i as f32 / sr as f32;
                notes.iter().enumerate().map(|(k, f)| (2.0 * std::f32::consts::PI * f * t + k as f32).sin() * 0.1).sum()
            })
            .collect()
    }

    #[test]
    fn a_minor_triad() {
        let x = tones(&[110.0, 220.0, 261.63, 329.63, 440.0], 10.0, 44_100);
        assert_eq!(detect(&x, 44_100).0.unwrap().camelot(), "8A");
    }

    #[test]
    fn c_major_triad() {
        let x = tones(&[130.81, 261.63, 329.63, 392.0, 523.25], 10.0, 44_100);
        assert_eq!(detect(&x, 44_100).0.unwrap().camelot(), "8B");
    }

    #[test]
    fn f_sharp_minor_scale_progression() {
        // F#m: F#, A, C# (+ B minor iv and C#m v chord tones).
        let mut x = tones(&[92.5, 185.0, 220.0, 277.18], 6.0, 48_000);
        x.extend(tones(&[123.47, 246.94, 293.66, 369.99], 3.0, 48_000));
        x.extend(tones(&[92.5, 185.0, 220.0, 277.18, 369.99], 6.0, 48_000));
        assert_eq!(detect(&x, 48_000).0.unwrap().camelot(), "11A");
    }

    #[test]
    fn silence_has_no_key() {
        let x = vec![0.0; 44_100 * 3];
        assert!(detect(&x, 44_100).0.is_none());
    }
}
