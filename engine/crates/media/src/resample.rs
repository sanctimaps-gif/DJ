use crate::decode::DecodeError;
use rubato::{Resampler, SincFixedIn, SincInterpolationParameters, SincInterpolationType, WindowFunction};
use std::sync::atomic::{AtomicBool, Ordering};

/// Offline high-quality sinc resampling of planar stereo audio.
pub fn resample_stereo(
    left: &[f32],
    right: &[f32],
    from: u32,
    to: u32,
    cancel: Option<&AtomicBool>,
) -> Result<(Vec<f32>, Vec<f32>), DecodeError> {
    let ratio = to as f64 / from as f64;
    let params = SincInterpolationParameters {
        sinc_len: 128,
        f_cutoff: 0.95,
        interpolation: SincInterpolationType::Cubic,
        oversampling_factor: 256,
        window: WindowFunction::BlackmanHarris2,
    };
    let chunk = 8192;
    let mut rs = SincFixedIn::<f32>::new(ratio, 1.0, params, chunk, 2)
        .map_err(|e| DecodeError::Corrupt(format!("resampler: {e}")))?;
    let expected = (left.len() as f64 * ratio).ceil() as usize;
    let mut out_l = Vec::with_capacity(expected + chunk);
    let mut out_r = Vec::with_capacity(expected + chunk);
    let delay = rs.output_delay();
    let mut pos = 0;
    while pos + chunk <= left.len() {
        if let Some(c) = cancel {
            if c.load(Ordering::Relaxed) {
                return Err(DecodeError::Cancelled);
            }
        }
        let input = [&left[pos..pos + chunk], &right[pos..pos + chunk]];
        let o = rs.process(&input, None).map_err(|e| DecodeError::Corrupt(format!("resampler: {e}")))?;
        out_l.extend_from_slice(&o[0]);
        out_r.extend_from_slice(&o[1]);
        pos += chunk;
    }
    // Tail + flush the filter delay.
    let rest = [&left[pos..], &right[pos..]];
    let o = rs.process_partial(Some(&rest), None).map_err(|e| DecodeError::Corrupt(format!("resampler: {e}")))?;
    out_l.extend_from_slice(&o[0]);
    out_r.extend_from_slice(&o[1]);
    while out_l.len() < expected + delay {
        let o = rs.process_partial::<&[f32]>(None, None).map_err(|e| DecodeError::Corrupt(format!("resampler: {e}")))?;
        if o[0].is_empty() {
            break;
        }
        out_l.extend_from_slice(&o[0]);
        out_r.extend_from_slice(&o[1]);
    }
    // Rubato 0.16 already compensates its sinc delay in the produced frames
    // (verified by the alignment test below), so no extra trimming.
    let _ = delay;
    let start = 0;
    let end = (start + expected).min(out_l.len());
    Ok((out_l[start..end].to_vec(), out_r[start..end].to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resample_keeps_frequency_and_length() {
        let from = 44_100;
        let to = 48_000;
        let n = from as usize * 2;
        let x: Vec<f32> = (0..n).map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / from as f32).sin() * 0.5).collect();
        let (l, _r) = resample_stereo(&x, &x, from, to, None).unwrap();
        let expected = (n as f64 * to as f64 / from as f64).ceil() as usize;
        assert!((l.len() as i64 - expected as i64).abs() <= 2, "{} vs {}", l.len(), expected);
        // Sample-accurate alignment with the ideal 48 kHz sine (no added delay).
        let mut max_diff = 0.0f32;
        for i in 1_000..(l.len() - 1_000) {
            let e = 0.5 * (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / to as f32).sin();
            max_diff = max_diff.max((l[i] - e).abs());
        }
        assert!(max_diff < 0.01, "misaligned / distorted: {max_diff}");
    }
}
