//! Three-band peak waveform (low / mid / high) for frequency-coloured display.

use nexus_dsp::biquad::{Biquad, Coeffs};
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
pub struct Waveform {
    pub points_per_second: f32,
    /// Peaks 0..255 per point.
    pub peak: Vec<u8>,
    pub low: Vec<u8>,
    pub mid: Vec<u8>,
    pub high: Vec<u8>,
}

#[inline]
fn q(v: f32) -> u8 {
    // Mild compression so quiet details stay visible.
    (v.clamp(0.0, 1.0).powf(0.8) * 255.0).round() as u8
}

impl Waveform {
    pub fn compute(mono: &[f32], sr: u32, pps: f32) -> Self {
        let sr_f = sr as f64;
        let bucket = ((sr as f32 / pps).round() as usize).max(1);
        let mut lp = [Biquad::new(Coeffs::lowpass(200.0, 0.707, sr_f)), Biquad::new(Coeffs::lowpass(200.0, 0.707, sr_f))];
        let mut hp = [Biquad::new(Coeffs::highpass(2_500.0, 0.707, sr_f)), Biquad::new(Coeffs::highpass(2_500.0, 0.707, sr_f))];
        let mut bp_h = Biquad::new(Coeffs::highpass(200.0, 0.707, sr_f));
        let mut bp_l = Biquad::new(Coeffs::lowpass(2_500.0, 0.707, sr_f));
        let points = mono.len().div_ceil(bucket);
        let mut w = Waveform {
            points_per_second: sr as f32 / bucket as f32,
            peak: Vec::with_capacity(points),
            low: Vec::with_capacity(points),
            mid: Vec::with_capacity(points),
            high: Vec::with_capacity(points),
        };
        for chunk in mono.chunks(bucket) {
            let (mut p, mut l, mut m, mut h) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
            for &x in chunk {
                p = p.max(x.abs());
                let a = lp[0].process(x);
                l = l.max(lp[1].process(a).abs());
                let b = hp[0].process(x);
                h = h.max(hp[1].process(b).abs());
                m = m.max(bp_l.process(bp_h.process(x)).abs());
            }
            w.peak.push(q(p));
            w.low.push(q(l));
            w.mid.push(q(m));
            w.high.push(q(h));
        }
        w
    }

    pub fn len(&self) -> usize {
        self.peak.len()
    }

    pub fn is_empty(&self) -> bool {
        self.peak.is_empty()
    }

    /// Compact binary serialization: header (magic, version, pps, count) +
    /// four u8 planes. Used for the on-disk cache and IPC (base64).
    pub fn to_bytes(&self) -> Vec<u8> {
        let n = self.len();
        let mut out = Vec::with_capacity(16 + n * 4);
        out.extend_from_slice(b"NXWF");
        out.extend_from_slice(&1u32.to_le_bytes());
        out.extend_from_slice(&self.points_per_second.to_le_bytes());
        out.extend_from_slice(&(n as u32).to_le_bytes());
        out.extend_from_slice(&self.peak);
        out.extend_from_slice(&self.low);
        out.extend_from_slice(&self.mid);
        out.extend_from_slice(&self.high);
        out
    }

    pub fn from_bytes(b: &[u8]) -> Option<Self> {
        if b.len() < 16 || &b[0..4] != b"NXWF" {
            return None;
        }
        let pps = f32::from_le_bytes(b[8..12].try_into().ok()?);
        let n = u32::from_le_bytes(b[12..16].try_into().ok()?) as usize;
        if b.len() != 16 + 4 * n {
            return None;
        }
        let p = &b[16..];
        Some(Self {
            points_per_second: pps,
            peak: p[0..n].to_vec(),
            low: p[n..2 * n].to_vec(),
            mid: p[2 * n..3 * n].to_vec(),
            high: p[3 * n..4 * n].to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bands_follow_content() {
        let sr = 44_100;
        let mut x: Vec<f32> = (0..sr).map(|i| (2.0 * std::f32::consts::PI * 60.0 * i as f32 / sr as f32).sin() * 0.8).collect();
        x.extend((0..sr).map(|i| (2.0 * std::f32::consts::PI * 8_000.0 * i as f32 / sr as f32).sin() * 0.8));
        let w = Waveform::compute(&x, sr as u32, 100.0);
        assert_eq!(w.len(), 200);
        assert!(w.low[50] > 150 && w.high[50] < 30, "low part: {} {}", w.low[50], w.high[50]);
        assert!(w.high[150] > 150 && w.low[150] < 30, "high part: {} {}", w.low[150], w.high[150]);
    }

    #[test]
    fn roundtrip_bytes() {
        let x: Vec<f32> = (0..10_000).map(|i| (i as f32 * 0.01).sin()).collect();
        let w = Waveform::compute(&x, 44_100, 150.0);
        assert_eq!(Waveform::from_bytes(&w.to_bytes()), Some(w));
    }
}
