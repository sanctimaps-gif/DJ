//! Audio level meter: peak (with ballistic decay), RMS and clip detection.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeterReading {
    /// Peak level (linear), per channel.
    pub peak_l: f32,
    pub peak_r: f32,
    /// RMS level (linear), per channel.
    pub rms_l: f32,
    pub rms_r: f32,
    /// True if any sample reached >= 0 dBFS since the last `take_clip`.
    pub clip: bool,
}

#[derive(Clone, Debug)]
pub struct Meter {
    peak_l: f32,
    peak_r: f32,
    ms_l: f32,
    ms_r: f32,
    decay: f32,
    rms_coef: f32,
    clip: bool,
}

pub const CLIP_THRESHOLD: f32 = 0.999;

impl Meter {
    pub fn new(sample_rate: f32) -> Self {
        // Peak falls ~20 dB/s; RMS integrates over ~300 ms.
        let decay = 10f32.powf(-20.0 / 20.0 / sample_rate);
        let rms_coef = (-1.0 / (0.3 * sample_rate)).exp();
        Self { peak_l: 0.0, peak_r: 0.0, ms_l: 0.0, ms_r: 0.0, decay, rms_coef, clip: false }
    }

    pub fn process(&mut self, left: &[f32], right: &[f32]) {
        let n = left.len() as i32;
        let decay_block = self.decay.powi(n);
        let mut pl = 0.0f32;
        let mut pr = 0.0f32;
        for (&l, &r) in left.iter().zip(right.iter()) {
            let al = l.abs();
            let ar = r.abs();
            pl = pl.max(al);
            pr = pr.max(ar);
            self.ms_l = l * l + (self.ms_l - l * l) * self.rms_coef;
            self.ms_r = r * r + (self.ms_r - r * r) * self.rms_coef;
        }
        if pl >= CLIP_THRESHOLD || pr >= CLIP_THRESHOLD {
            self.clip = true;
        }
        self.peak_l = (self.peak_l * decay_block).max(pl);
        self.peak_r = (self.peak_r * decay_block).max(pr);
        self.ms_l = crate::sanitize(self.ms_l);
        self.ms_r = crate::sanitize(self.ms_r);
    }

    /// Returns the current reading and clears the clip latch.
    pub fn read(&mut self) -> MeterReading {
        let r = MeterReading {
            peak_l: self.peak_l,
            peak_r: self.peak_r,
            rms_l: self.ms_l.sqrt(),
            rms_r: self.ms_r.sqrt(),
            clip: self.clip,
        };
        self.clip = false;
        r
    }

    pub fn reset(&mut self) {
        self.peak_l = 0.0;
        self.peak_r = 0.0;
        self.ms_l = 0.0;
        self.ms_r = 0.0;
        self.clip = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::*;

    #[test]
    fn measures_sine() {
        let mut m = Meter::new(48_000.0);
        let x = sine(1_000.0, 48_000.0, 48_000, 0.5);
        for c in x.chunks(256) {
            m.process(c, c);
        }
        let r = m.read();
        assert!((r.peak_l - 0.5).abs() < 0.01);
        assert!((r.rms_l - 0.3536).abs() < 0.02);
        assert!(!r.clip);
    }

    #[test]
    fn detects_clip() {
        let mut m = Meter::new(48_000.0);
        m.process(&[1.2], &[0.0]);
        assert!(m.read().clip);
        assert!(!m.read().clip, "clip latch must clear after read");
    }
}
