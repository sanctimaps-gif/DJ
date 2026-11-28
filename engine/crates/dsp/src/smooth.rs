/// One-pole parameter smoother used to avoid zipper noise when a control
/// (fader, knob, EQ) changes. Real-time safe.
#[derive(Clone, Copy, Debug)]
pub struct Smoothed {
    current: f32,
    target: f32,
    coef: f32,
}

impl Smoothed {
    /// `time_ms` is the approximate time to reach ~63% of a step.
    pub fn new(value: f32, time_ms: f32, sample_rate: f32) -> Self {
        let mut s = Self { current: value, target: value, coef: 0.0 };
        s.set_time(time_ms, sample_rate);
        s
    }

    pub fn set_time(&mut self, time_ms: f32, sample_rate: f32) {
        let samples = (time_ms * 0.001 * sample_rate).max(1.0);
        self.coef = (-1.0 / samples).exp();
    }

    #[inline]
    pub fn set(&mut self, target: f32) {
        self.target = target;
    }

    /// Jumps immediately to the value (no ramp).
    #[inline]
    pub fn reset(&mut self, value: f32) {
        self.target = value;
        self.current = value;
    }

    #[inline]
    pub fn target(&self) -> f32 {
        self.target
    }

    #[inline]
    pub fn current(&self) -> f32 {
        self.current
    }

    #[inline]
    pub fn next(&mut self) -> f32 {
        let next = self.target + (self.current - self.target) * self.coef;
        // Snap when converged, or when f32 rounding stalls the approach.
        if next == self.current || (next - self.target).abs() < 1e-6 {
            self.current = self.target;
        } else {
            self.current = next;
        }
        self.current
    }

    #[inline]
    pub fn is_settled(&self) -> bool {
        self.current == self.target
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converges_to_target() {
        let mut s = Smoothed::new(0.0, 5.0, 48_000.0);
        s.set(1.0);
        for _ in 0..48_000 {
            s.next();
        }
        assert!((s.current() - 1.0).abs() < 1e-6);
        assert!(s.is_settled());
    }

    #[test]
    fn ramps_gradually() {
        let mut s = Smoothed::new(0.0, 10.0, 48_000.0);
        s.set(1.0);
        let first = s.next();
        assert!(first > 0.0 && first < 0.01, "first step must be small, got {first}");
    }
}
