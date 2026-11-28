//! Crossfader curves.
//!
//! The family `g(x) = (1 - x^p)^(1/p)` gives: p = 1 linear, p = 2 a soft dip, large p a scratch "cut". The custom curve maps a 0..1
//! user parameter exponentially onto p in [1, 96].

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CrossfaderCurve {
    /// Constant-power progressive fade (mixing).
    Smooth,
    /// Fast cut (scratching): both decks at full level except at the edges.
    Sharp,
    /// User-defined: 0.0 = linear, 1.0 = sharp cut.
    Custom(f32),
}

impl CrossfaderCurve {
    pub fn exponent(self) -> f32 {
        match self {
            CrossfaderCurve::Smooth => 2.0,
            CrossfaderCurve::Sharp => 96.0,
            CrossfaderCurve::Custom(c) => 96f32.powf(c.clamp(0.0, 1.0)),
        }
    }
}

#[inline]
fn shape(x: f32, p: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    if x >= 1.0 {
        0.0
    } else {
        (1.0 - x.powf(p)).max(0.0).powf(1.0 / p)
    }
}

/// `position` in [0, 1]: 0 = full deck A, 1 = full deck B.
/// Returns (gain_a, gain_b). If `reverse`, A and B are swapped (hamster).
pub fn crossfader_gains(position: f32, curve: CrossfaderCurve, reverse: bool) -> (f32, f32) {
    let x = if reverse { 1.0 - position } else { position }.clamp(0.0, 1.0);
    if curve == CrossfaderCurve::Smooth {
        if x <= 0.0 {
            return (1.0, 0.0);
        }
        if x >= 1.0 {
            return (0.0, 1.0);
        }
        let a = x * std::f32::consts::FRAC_PI_2;
        return (a.cos(), a.sin());
    }
    let p = curve.exponent();
    (shape(x, p), shape(1.0 - x, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extremes_are_exclusive() {
        for curve in [CrossfaderCurve::Smooth, CrossfaderCurve::Sharp, CrossfaderCurve::Custom(0.3)] {
            let (a, b) = crossfader_gains(0.0, curve, false);
            assert_eq!((a, b), (1.0, 0.0));
            let (a, b) = crossfader_gains(1.0, curve, false);
            assert_eq!((a, b), (0.0, 1.0));
        }
    }

    #[test]
    fn smooth_is_constant_power() {
        for i in 0..=20 {
            let (a, b) = crossfader_gains(i as f32 / 20.0, CrossfaderCurve::Smooth, false);
            assert!((a * a + b * b - 1.0).abs() < 1e-4);
        }
    }

    #[test]
    fn sharp_keeps_both_full_in_middle() {
        let (a, b) = crossfader_gains(0.1, CrossfaderCurve::Sharp, false);
        assert!(a > 0.99 && b > 0.95, "{a} {b}");
        let (a, b) = crossfader_gains(0.5, CrossfaderCurve::Sharp, false);
        assert!(a > 0.99 && b > 0.99);
    }

    #[test]
    fn reverse_swaps() {
        let (a, b) = crossfader_gains(0.0, CrossfaderCurve::Smooth, true);
        assert_eq!((a, b), (0.0, 1.0));
    }
}
