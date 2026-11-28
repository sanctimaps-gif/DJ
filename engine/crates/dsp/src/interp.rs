/// 4-point, 3rd-order Hermite interpolation (x0 = sample before `frac`).
#[inline]
pub fn hermite(xm1: f32, x0: f32, x1: f32, x2: f32, frac: f32) -> f32 {
    let c0 = x0;
    let c1 = 0.5 * (x1 - xm1);
    let c2 = xm1 - 2.5 * x0 + 2.0 * x1 - 0.5 * x2;
    let c3 = 0.5 * (x2 - xm1) + 1.5 * (x0 - x1);
    ((c3 * frac + c2) * frac + c1) * frac + c0
}

/// Reads an interleaved-stereo planar pair at a fractional frame position with
/// Hermite interpolation. Out-of-range frames read as silence.
#[inline]
pub fn read_stereo(left: &[f32], right: &[f32], pos: f64) -> (f32, f32) {
    let n = left.len() as i64;
    let i = pos.floor() as i64;
    let frac = (pos - i as f64) as f32;
    let get = |buf: &[f32], k: i64| -> f32 { if k >= 0 && k < n { buf[k as usize] } else { 0.0 } };
    if i >= 1 && i + 2 < n {
        let iu = i as usize;
        (
            hermite(left[iu - 1], left[iu], left[iu + 1], left[iu + 2], frac),
            hermite(right[iu - 1], right[iu], right[iu + 1], right[iu + 2], frac),
        )
    } else {
        (
            hermite(get(left, i - 1), get(left, i), get(left, i + 1), get(left, i + 2), frac),
            hermite(get(right, i - 1), get(right, i), get(right, i + 1), get(right, i + 2), frac),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_on_integer_positions() {
        let l = [0.0, 1.0, 2.0, 3.0, 4.0];
        let (a, _) = read_stereo(&l, &l, 2.0);
        assert!((a - 2.0).abs() < 1e-6);
        let (b, _) = read_stereo(&l, &l, 2.5);
        assert!((b - 2.5).abs() < 1e-6);
    }

    #[test]
    fn out_of_range_is_silent() {
        let l = [1.0; 8];
        let (a, _) = read_stereo(&l, &l, -10.0);
        let (b, _) = read_stereo(&l, &l, 100.0);
        assert_eq!(a, 0.0);
        assert_eq!(b, 0.0);
    }
}
