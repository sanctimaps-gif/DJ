use nexus_dsp::stretch::StereoSource;

/// A fully decoded track held in memory (planar stereo, engine sample rate).
pub struct TrackBuffer {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub sample_rate: u32,
    /// Library id (0 if loaded from a raw file path).
    pub track_id: i64,
}

impl TrackBuffer {
    pub fn frames(&self) -> usize {
        self.left.len()
    }
    pub fn duration(&self) -> f64 {
        self.left.len() as f64 / self.sample_rate.max(1) as f64
    }
}

impl StereoSource for TrackBuffer {
    #[inline]
    fn frame(&self, i: i64) -> (f32, f32) {
        if i >= 0 && (i as usize) < self.left.len() {
            let u = i as usize;
            (self.left[u], self.right[u])
        } else {
            (0.0, 0.0)
        }
    }
}

/// Loop-aware view used by the time-stretcher: reads past the loop end wrap
/// back into the loop so overlapping frames stay inside the loop material.
pub struct LoopView<'a> {
    pub track: &'a TrackBuffer,
    pub start: i64,
    pub end: i64,
    pub active: bool,
}

impl StereoSource for LoopView<'_> {
    #[inline]
    fn frame(&self, i: i64) -> (f32, f32) {
        if self.active && self.end > self.start && i >= self.end {
            let len = self.end - self.start;
            let j = self.start + (i - self.start) % len;
            self.track.frame(j)
        } else {
            self.track.frame(i)
        }
    }
}
