//! `ToneCurve::smooth`. C: `cmsSmoothToneCurve`, `smooth2` (src/cmsgamma.c).
//!
//! All arithmetic is `f32` with the C association order (arrays are 1-based, index 0 unused).
use super::ToneCurve;
use crate::fixed::{quick_saturate_word, MATRIX_DET_TOLERANCE};
use alloc::vec;

/// C: `MAX_NODES_IN_CURVE` (lcms2_internal.h)
const MAX_NODES_IN_CURVE: usize = 4097;

/// C: `smooth2` (src/cmsgamma.c). Eilers 2nd-difference smoother. `w`, `y`, `z` are 1-based
/// (length >= m + 1). Returns false when `m < 4` or `lambda < MATRIX_DET_TOLERANCE`.
#[doc(hidden)]
pub fn smooth2(w: &[f32], y: &[f32], z: &mut [f32], lambda: f32, m: usize) -> bool {
    if m < 4 || (lambda as f64) < MATRIX_DET_TOLERANCE {
        return false;
    }
    let mut c = vec![0.0f32; m + 2];
    let mut d = vec![0.0f32; m + 2];
    let mut e = vec![0.0f32; m + 2];

    d[1] = w[1] + lambda;
    c[1] = -2.0f32 * lambda / d[1];
    e[1] = lambda / d[1];
    z[1] = w[1] * y[1];
    d[2] = w[2] + 5.0f32 * lambda - d[1] * c[1] * c[1];
    c[2] = (-4.0f32 * lambda - d[1] * c[1] * e[1]) / d[2];
    e[2] = lambda / d[2];
    z[2] = w[2] * y[2] - c[1] * z[1];

    let mut i = 3;
    while i < m - 1 {
        let i1 = i - 1;
        let i2 = i - 2;
        d[i] = w[i] + 6.0f32 * lambda - c[i1] * c[i1] * d[i1] - e[i2] * e[i2] * d[i2];
        c[i] = (-4.0f32 * lambda - d[i1] * c[i1] * e[i1]) / d[i];
        e[i] = lambda / d[i];
        z[i] = w[i] * y[i] - c[i1] * z[i1] - e[i2] * z[i2];
        i += 1;
    }

    let mut i1 = m - 2;
    let mut i2 = m - 3;

    d[m - 1] = w[m - 1] + 5.0f32 * lambda - c[i1] * c[i1] * d[i1] - e[i2] * e[i2] * d[i2];
    c[m - 1] = (-2.0f32 * lambda - d[i1] * c[i1] * e[i1]) / d[m - 1];
    z[m - 1] = w[m - 1] * y[m - 1] - c[i1] * z[i1] - e[i2] * z[i2];
    i1 = m - 1;
    i2 = m - 2;

    d[m] = w[m] + lambda - c[i1] * c[i1] * d[i1] - e[i2] * e[i2] * d[i2];
    z[m] = (w[m] * y[m] - c[i1] * z[i1] - e[i2] * z[i2]) / d[m];
    z[m - 1] = z[m - 1] / d[m - 1] - c[m - 1] * z[m];

    let mut i = m - 2;
    while i >= 1 {
        z[i] = z[i] / d[i] - c[i] * z[i + 1] - e[i] * z[i + 2];
        i -= 1;
    }
    true
}

impl ToneCurve {
    /// C: `cmsSmoothToneCurve` (src/cmsgamma.c). Smooths the 16-bit table in place; the segment
    /// descriptions are not updated (same as C). A negative `lambda` skips the sanity checks.
    // DIVERGENCE(gamma-smooth): the C error log messages are not emitted because `ToneCurve` carries
    // no context (the `smooth(&mut self, f64) -> bool` signature of PLAN 3.6 has none); return values
    // and table contents are identical.
    pub fn smooth(&mut self, lambda: f64) -> bool {
        let mut lambda = lambda;
        let mut success = true;
        let mut not_check = false;

        if self.is_linear() {
            return true; // Only non-linear curves need smoothing
        }
        let n_items = self.table16.len();
        if n_items >= MAX_NODES_IN_CURVE {
            return false; // Too many points
        }

        let mut w = vec![0.0f32; n_items + 1];
        let mut y = vec![0.0f32; n_items + 1];
        let mut z = vec![0.0f32; n_items + 1];
        for i in 0..n_items {
            y[i + 1] = self.table16[i] as f32;
            w[i + 1] = 1.0;
        }

        if lambda < 0.0 {
            not_check = true;
            lambda = -lambda;
        }

        if smooth2(&w, &y, &mut z, lambda as f32, n_items) {
            let mut zeros = 0usize;
            let mut poles = 0usize;
            let mut i = n_items;
            while i > 1 {
                if (z[i] as f64) == 0.0 {
                    zeros += 1;
                }
                if (z[i] as f64) >= 65535.0 {
                    poles += 1;
                }
                if z[i] < z[i - 1] {
                    // Non-Monotonic
                    success = not_check;
                    break;
                }
                i -= 1;
            }
            if success && zeros > n_items / 3 {
                success = not_check; // mostly zeros
            }
            if success && poles > n_items / 3 {
                success = not_check; // mostly poles
            }
            if success {
                let t = self.table16_mut();
                for i in 0..n_items {
                    t[i] = quick_saturate_word(z[i + 1] as f64);
                }
            }
        } else {
            success = false; // smooth2 failed
        }
        success
    }
}

#[cfg(test)]
mod tests {
    use crate::context::Context;
    use crate::gamma::ToneCurve;

    #[test]
    fn linear_is_noop_true() {
        let mut c = ToneCurve::build_gamma(&Context::new(), 1.0).unwrap();
        assert!(c.smooth(1.0));
    }

    #[test]
    fn small_and_tiny_lambda_fail() {
        let ctx = Context::new();
        let mut c = ToneCurve::build_tabulated16(&ctx, &[0, 100, 30000, 65535]).unwrap();
        assert!(c.smooth(1e-5) == false);
        let mut c = ToneCurve::build_tabulated16(&ctx, &[0, 40000, 65535]).unwrap();
        assert!(!c.smooth(1.0));
    }

    #[test]
    fn smooths_gamma() {
        let ctx = Context::new();
        // Zigzag noise on a ramp: smoothing succeeds and the result is monotonic.
        let t: alloc::vec::Vec<u16> =
            (0..256u32).map(|i| (i * 256 + if i % 2 == 0 { 0 } else { 40 }).min(65535) as u16).collect();
        let mut c = ToneCurve::build_tabulated16(&ctx, &t).unwrap();
        assert!(c.smooth(1.0));
        assert!(c.is_monotonic());
        assert_ne!(c.table16(), &t[..]);
    }
}
