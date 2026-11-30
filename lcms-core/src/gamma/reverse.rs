//! `ToneCurve::{reverse, reverse_ex, join}` and analysis (monotonic, estimate_gamma, ...).
//! C: cmsgamma.c (unit gamma-reverse-analysis).
use super::parametric::get_parametric_curve_by_type;
use super::{CurveSegment, ToneCurve};
use crate::context::Context;
use crate::error::Result;
use crate::fixed::{quantize_val, quick_saturate_word};
use crate::math::{log, sqrt};
use alloc::vec;

/// C: `MAX_NODES_IN_CURVE`
const MAX_NODES_IN_CURVE: i32 = 4097;

/// C: `GetInterval` (src/cmsgamma.c). Surrounding interval of `in_` in a (possibly non-monotonic)
/// table; -1 when none. The scan direction depends on the overall direction of the table.
fn get_interval(in_: f64, lut: &[u16]) -> i32 {
    // Domain[0] = nEntries - 1
    let dom = lut.len() as i32 - 1;
    // A 1 point table is not allowed
    if dom < 1 {
        return -1;
    }
    let hit = |i: i32| -> bool {
        let y0 = lut[i as usize] as i32;
        let y1 = lut[(i + 1) as usize] as i32;
        if y0 <= y1 {
            in_ >= y0 as f64 && in_ <= y1 as f64
        } else {
            in_ >= y1 as f64 && in_ <= y0 as f64
        }
    };
    if lut[0] < lut[dom as usize] {
        // Table is overall ascending
        let mut i = dom - 1;
        while i >= 0 {
            if hit(i) {
                return i;
            }
            i -= 1;
        }
    } else {
        // Table is overall descending
        for i in 0..dom {
            if hit(i) {
                return i;
            }
        }
    }
    -1
}

impl ToneCurve {
    /// C: `cmsIsToneCurveLinear` (src/cmsgamma.c)
    pub fn is_linear(&self) -> bool {
        let n = self.table16.len();
        for i in 0..n {
            let diff = ((self.table16[i] as i32) - (quantize_val(i as f64, n as u32) as i32)).abs();
            if diff > 0x0f {
                return false;
            }
        }
        true
    }

    /// C: `cmsIsToneCurveDescending` (src/cmsgamma.c)
    // DIVERGENCE(gamma-reverse-analysis): an empty table (UB in C) is reported as not descending.
    pub fn is_descending(&self) -> bool {
        match (self.table16.first(), self.table16.last()) {
            (Some(a), Some(b)) => *a > *b,
            _ => false,
        }
    }

    /// C: `cmsIsToneCurveMonotonic` (src/cmsgamma.c)
    pub fn is_monotonic(&self) -> bool {
        let t = &self.table16;
        let n = t.len();
        if n < 2 {
            return true;
        }
        if self.is_descending() {
            let mut last = t[0] as i32;
            for i in 1..n {
                if (t[i] as i32) - last > 2 {
                    return false;
                }
                last = t[i] as i32;
            }
        } else {
            let mut last = t[n - 1] as i32;
            for i in (0..=(n - 2)).rev() {
                if (t[i] as i32) - last > 2 {
                    return false;
                }
                last = t[i] as i32;
            }
        }
        true
    }

    /// C: `cmsEstimateGamma` (src/cmsgamma.c). Returns -1.0 when no good estimate exists.
    pub fn estimate_gamma(&self, precision: f64) -> f64 {
        let mut sum = 0.0f64;
        let mut sum2 = 0.0f64;
        let mut n = 0.0f64;
        for i in 1..(MAX_NODES_IN_CURVE - 1) {
            let x = (i as f64) / ((MAX_NODES_IN_CURVE - 1) as f64);
            let y = self.eval_f32(x as f32) as f64;
            if y > 0.0 && y < 1.0 && x > 0.07 {
                let gamma = log(y) / log(x);
                sum += gamma;
                sum2 += gamma * gamma;
                n += 1.0;
            }
        }
        // Take a look on SD to see if gamma isn't exponential at all
        if n <= 1.0 {
            return -1.0;
        }
        let std = sqrt((n * sum2 - sum * sum) / (n * (n - 1.0)));
        if std > precision {
            return -1.0;
        }
        sum / n
    }

    /// C: `cmsReverseToneCurve` (src/cmsgamma.c)
    pub fn reverse(&self, ctx: &Context) -> Result<Self> {
        self.reverse_ex(ctx, 4096)
    }

    /// C: `cmsReverseToneCurveEx` (src/cmsgamma.c). `ctx` plays the role of the curve's ContextID.
    pub fn reverse_ex(&self, ctx: &Context, n: u32) -> Result<Self> {
        // Try to reverse it analytically whatever possible
        if self.segments.len() == 1 {
            if let CurveSegment::Parametric { ty, params, .. } = &self.segments[0] {
                if *ty > 0 && get_parametric_curve_by_type(ctx, *ty).is_some() {
                    return Self::build_parametric(ctx, -*ty, params);
                }
            }
        }

        // Nope, reverse the table.
        // Fail like C (NULL) when the output table cannot be built (n == 0 or too big).
        if n == 0 || n > 32760 {
            return Self::build_tabulated16(ctx, &vec![0u16; n.min(32761) as usize]);
        }
        let mut out = vec![0u16; n as usize];

        let ascending = !self.is_descending();
        let t = &self.table16;
        let n_entries = t.len() as u32;
        // Loop-carried (stale) interpolation coefficients, as in C.
        let mut a = 0.0f64;
        let mut b = 0.0f64;
        for i in 0..(n as i32) {
            let y = (i as f64) * 65535.0 / (n.wrapping_sub(1) as f64);
            let j = get_interval(y, t);
            if j >= 0 {
                let x1 = t[j as usize] as f64;
                let x2 = t[(j + 1) as usize] as f64;
                let y1 = ((j as f64) * 65535.0) / (n_entries.wrapping_sub(1) as f64);
                let y2 = (((j + 1) as f64) * 65535.0) / (n_entries.wrapping_sub(1) as f64);
                if x1 == x2 {
                    out[i as usize] = quick_saturate_word(if ascending { y2 } else { y1 });
                    continue;
                } else {
                    a = (y2 - y1) / (x2 - x1);
                    b = y2 - a * x2;
                }
            }
            out[i as usize] = quick_saturate_word(a * y + b);
        }
        Self::build_tabulated16(ctx, &out)
    }

    /// C: `cmsJoinToneCurve` (src/cmsgamma.c): `Y^-1(X(t))`.
    pub fn join(ctx: &Context, x: &Self, y: &Self, n: u32) -> Result<Self> {
        let yrev = y.reverse_ex(ctx, n)?;
        let mut res = vec![0.0f32; n as usize];
        for i in 0..n {
            let t = (i as f32) / (n.wrapping_sub(1) as f32);
            let xv = x.eval_f32(t);
            res[i as usize] = yrev.eval_f32(xv);
        }
        Self::build_tabulated_f32(ctx, &res)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn predicates() {
        let ctx = Context::new();
        let lin = ToneCurve::build_gamma(&ctx, 1.0).unwrap();
        assert!(lin.is_linear() && lin.is_monotonic() && !lin.is_descending());
        let g = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
        assert!(!g.is_linear() && g.is_monotonic());
        let d = ToneCurve::build_tabulated16(&ctx, &[65535, 0]).unwrap();
        assert!(d.is_descending() && d.is_monotonic());
        let e = g.estimate_gamma(0.001);
        assert!((e - 2.2).abs() < 1e-3);
    }

    #[test]
    fn reverse_analytic_and_table() {
        let ctx = Context::new();
        let g = ToneCurve::build_gamma(&ctx, 2.0).unwrap();
        let r = g.reverse(&ctx).unwrap();
        assert_eq!(r.parametric_type(), -1);
        let t = ToneCurve::build_tabulated16(&ctx, &[0, 65535]).unwrap();
        let r = t.reverse_ex(&ctx, 3).unwrap();
        assert_eq!(r.table16(), &[0, 32768, 65535]);
        assert!(t.reverse_ex(&ctx, 0).is_err());
        let j = ToneCurve::join(&ctx, &t, &t, 5).unwrap();
        assert_eq!(j.estimated_table_entries(), 4096);
    }
}
