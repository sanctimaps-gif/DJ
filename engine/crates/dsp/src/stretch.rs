//! WSOLA (Waveform-Similarity Overlap-Add) time-stretcher.
//!
//! Used for **key-lock / master tempo**: it changes playback tempo while
//! preserving pitch. Combined with a resampler it also gives an independent
//! pitch shift (key change). The source is random-access (whole decoded track
//! in memory) so there is no input buffering: each synthesis frame reads its
//! analysis frame directly at the position picked by the similarity search.
//!
//! Real-time safe: every buffer is allocated in `new`.
//! Pure Rust implementation, no third-party licence constraints.

/// Random-access stereo source. `frame` may be out of range (return silence).
pub trait StereoSource {
    fn frame(&self, i: i64) -> (f32, f32);
    #[inline]
    fn mono(&self, i: i64) -> f32 {
        let (l, r) = self.frame(i);
        0.5 * (l + r)
    }
}

pub struct Wsola {
    n: usize,
    hop: usize,
    search: i64,
    window: Vec<f32>,
    acc_l: Vec<f32>,
    acc_r: Vec<f32>,
    out_idx: usize,
    /// Ideal analysis position (source frames) of the current synthesis frame.
    frame_ideal: f64,
    /// Next ideal analysis position.
    next_ideal: f64,
    prev_start: i64,
    fresh: bool,
    tempo_of_frame: f64,
}

impl Wsola {
    pub fn new(sample_rate: f32) -> Self {
        let n = if sample_rate > 60_000.0 { 4096 } else { 2048 };
        let hop = n / 2;
        let window = (0..n)
            .map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / n as f32).cos())
            .collect();
        Self {
            n,
            hop,
            search: (n / 4) as i64,
            window,
            acc_l: vec![0.0; n],
            acc_r: vec![0.0; n],
            out_idx: hop,
            frame_ideal: 0.0,
            next_ideal: 0.0,
            prev_start: 0,
            fresh: true,
            tempo_of_frame: 1.0,
        }
    }

    /// Restarts synthesis at source position `pos` (frames).
    pub fn reset(&mut self, pos: f64) {
        self.acc_l.iter_mut().for_each(|v| *v = 0.0);
        self.acc_r.iter_mut().for_each(|v| *v = 0.0);
        self.out_idx = self.hop; // forces a new frame on next call
        self.frame_ideal = pos;
        self.next_ideal = pos;
        self.fresh = true;
    }

    /// Source position corresponding to the next output sample.
    pub fn position(&self) -> f64 {
        if self.out_idx >= self.hop {
            self.next_ideal
        } else {
            self.frame_ideal + self.out_idx as f64 * self.tempo_of_frame
        }
    }

    /// Shifts the analysis positions by `delta` frames (used for seamless
    /// loop wrapping: the overlap continues from equivalent material).
    pub fn shift(&mut self, delta: f64) {
        self.frame_ideal += delta;
        self.next_ideal += delta;
        self.prev_start += delta.round() as i64;
    }

    fn best_offset<S: StereoSource>(&self, src: &S, ideal: i64, target: i64) -> i64 {
        let len = (self.n / 2) as i64;
        let corr = |cand: i64, stride: i64| -> f32 {
            let mut c = 0.0f32;
            let mut e = 1e-9f32;
            let mut k = 0;
            while k < len {
                let a = src.mono(cand + k);
                c += a * src.mono(target + k);
                e += a * a;
                k += stride;
            }
            c / e.sqrt()
        };
        let mut best = ideal;
        let mut best_c = f32::MIN;
        let mut cand = ideal - self.search;
        while cand <= ideal + self.search {
            let c = corr(cand, 4);
            if c > best_c {
                best_c = c;
                best = cand;
            }
            cand += 4;
        }
        let coarse = best;
        for cand in (coarse - 3)..=(coarse + 3) {
            let c = corr(cand, 2);
            if c > best_c {
                best_c = c;
                best = cand;
            }
        }
        best
    }

    fn synth_frame<S: StereoSource>(&mut self, src: &S, tempo: f64) {
        // Shift accumulator by one hop.
        let (n, hop) = (self.n, self.hop);
        self.acc_l.copy_within(hop..n, 0);
        self.acc_r.copy_within(hop..n, 0);
        self.acc_l[n - hop..].iter_mut().for_each(|v| *v = 0.0);
        self.acc_r[n - hop..].iter_mut().for_each(|v| *v = 0.0);

        let ideal = self.next_ideal.round() as i64;
        let start = if self.fresh {
            ideal
        } else {
            let target = self.prev_start + hop as i64;
            self.best_offset(src, ideal, target)
        };
        for i in 0..n {
            let (l, r) = src.frame(start + i as i64);
            let w = self.window[i];
            self.acc_l[i] += l * w;
            self.acc_r[i] += r * w;
        }
        self.frame_ideal = self.next_ideal;
        self.tempo_of_frame = tempo;
        self.next_ideal += hop as f64 * tempo;
        self.prev_start = start;
        self.out_idx = 0;
        if self.fresh {
            // First frame: its rising half is output alone (natural fade-in).
            self.fresh = false;
        }
    }

    /// Produces the next stereo output sample. `tempo` > 0 (1.0 = original).
    #[inline]
    pub fn next<S: StereoSource>(&mut self, src: &S, tempo: f64) -> (f32, f32) {
        if self.out_idx >= self.hop {
            self.synth_frame(src, tempo.clamp(0.05, 4.0));
        }
        let i = self.out_idx;
        self.out_idx += 1;
        (self.acc_l[i], self.acc_r[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Sine {
        freq: f32,
        sr: f32,
        len: i64,
    }
    impl StereoSource for Sine {
        fn frame(&self, i: i64) -> (f32, f32) {
            if i < 0 || i >= self.len {
                return (0.0, 0.0);
            }
            let v = (2.0 * std::f32::consts::PI * self.freq * i as f32 / self.sr).sin() * 0.5;
            (v, v)
        }
    }

    fn zero_crossing_freq(x: &[f32], sr: f32) -> f32 {
        let mut zc = 0;
        for w in x.windows(2) {
            if w[0] <= 0.0 && w[1] > 0.0 {
                zc += 1;
            }
        }
        zc as f32 * sr / x.len() as f32
    }

    #[test]
    fn preserves_pitch_while_changing_tempo() {
        let sr = 44_100.0;
        let src = Sine { freq: 440.0, sr, len: 44_100 * 20 };
        for tempo in [0.8, 1.0, 1.25] {
            let mut w = Wsola::new(sr);
            w.reset(0.0);
            let out: Vec<f32> = (0..44_100 * 2).map(|_| w.next(&src, tempo).0).collect();
            let f = zero_crossing_freq(&out[4_096..], sr);
            assert!((f - 440.0).abs() < 6.0, "tempo {tempo}: freq {f}");
            // Position advanced by tempo * elapsed.
            let expected = tempo * out.len() as f64;
            assert!((w.position() - expected).abs() < 2_048.0, "pos {} vs {}", w.position(), expected);
        }
    }

    #[test]
    fn level_is_stable() {
        let sr = 44_100.0;
        let src = Sine { freq: 300.0, sr, len: 44_100 * 20 };
        let mut w = Wsola::new(sr);
        w.reset(0.0);
        let out: Vec<f32> = (0..44_100 * 3).map(|_| w.next(&src, 1.1).0).collect();
        let s = &out[8_192..];
        let rms = (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt();
        assert!((rms - 0.3536).abs() < 0.04, "rms {rms}");
    }
}
