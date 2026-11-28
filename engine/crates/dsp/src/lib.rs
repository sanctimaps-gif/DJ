//! NEXUS DJ — real-time DSP primitives.
//!
//! Every type in this crate is designed for use inside the audio callback:
//! all memory is allocated at construction time, `process*` methods never
//! allocate, lock, or perform I/O.

pub mod biquad;
pub mod crossfader;
pub mod effects;
pub mod eq;
pub mod filter;
pub mod interp;
pub mod limiter;
pub mod meter;
pub mod smooth;
pub mod stretch;

pub use biquad::Biquad;
pub use crossfader::{CrossfaderCurve, crossfader_gains};
pub use effects::{EffectKind, EffectSlot, EffectParams};
pub use eq::ThreeBandEq;
pub use filter::DjFilter;
pub use limiter::Limiter;
pub use meter::{Meter, MeterReading};
pub use smooth::Smoothed;
pub use stretch::Wsola;

/// Converts decibels to a linear gain factor.
#[inline]
pub fn db_to_gain(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Converts a linear gain factor to decibels (floored at -120 dB).
#[inline]
pub fn gain_to_db(g: f32) -> f32 {
    if g <= 1e-6 { -120.0 } else { 20.0 * g.log10() }
}

/// Flushes denormals / non-finite values to zero. Cheap guard applied to
/// recursive filter states and final outputs.
#[inline]
pub fn sanitize(x: f32) -> f32 {
    if x.is_finite() && x.abs() > 1e-20 { x } else { 0.0 }
}

#[cfg(test)]
pub(crate) mod test_util {
    /// Generates a mono sine of `n` samples.
    pub fn sine(freq: f32, sr: f32, n: usize, amp: f32) -> Vec<f32> {
        (0..n).map(|i| amp * (2.0 * std::f32::consts::PI * freq * i as f32 / sr).sin()).collect()
    }
    /// RMS of a slice (skips the first `skip` samples to ignore transients).
    pub fn rms(x: &[f32], skip: usize) -> f32 {
        let s = &x[skip.min(x.len())..];
        (s.iter().map(|v| v * v).sum::<f32>() / s.len().max(1) as f32).sqrt()
    }
}
