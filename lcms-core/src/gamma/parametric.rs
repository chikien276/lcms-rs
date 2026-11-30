//! Built-in parametric curve types (static `ParametricCurves` impl) and the plugin-chain lookup.
//! C: cmsgamma.c (`DefaultEvalParametricFn`, sigmoid helpers, `DefaultCurves`, `IsInSet`,
//! `GetParametricCurveByType`). The plugin registry glue (`_cmsRegisterParametricCurvesPlugin`,
//! `DupPluginCurvesList`, `_cmsAllocCurvesPluginChunk`) lives in `Context` (`Context::register`,
//! `Clone`, `unregister_plugins`): list order is newest first, `nFunctions` capped to 20.
use super::{ParamEval, ParametricCurves};
use crate::context::Context;
use crate::fixed::MATRIX_DET_TOLERANCE;
use crate::math::{exp, fabs, log, log10, pow};
use alloc::sync::Arc;

/// C: `MINUS_INF` (`-1E22F`, a float constant promoted to double when used).
pub const MINUS_INF: f32 = -1E22_f32;
/// C: `PLUS_INF` (`+1E22F`).
pub const PLUS_INF: f32 = 1E22_f32;

/// C: `DefaultCurves` function ids and parameter counts.
pub static DEFAULT_CURVE_TYPES: [(i32, u32); 10] =
    [(1, 1), (2, 3), (3, 4), (4, 5), (5, 7), (6, 4), (7, 5), (8, 5), (108, 1), (109, 1)];

/// The built-in collection (C: `DefaultCurves`).
#[derive(Clone, Copy, Debug, Default)]
pub struct DefaultCurves;

impl ParametricCurves for DefaultCurves {
    fn types(&self) -> &[(i32, u32)] {
        &DEFAULT_CURVE_TYPES
    }
    fn eval(&self, ty: i32, params: &[f64; 10], r: f64) -> f64 {
        default_eval_parametric_fn(ty, params, r)
    }
}

/// C: `sigmoid_base` (src/cmsgamma.c)
#[inline]
pub fn sigmoid_base(k: f64, t: f64) -> f64 {
    (1.0 / (1.0 + exp(-k * t))) - 0.5
}

/// C: `inverted_sigmoid_base` (src/cmsgamma.c)
#[inline]
pub fn inverted_sigmoid_base(k: f64, t: f64) -> f64 {
    -log((1.0 / (t + 0.5)) - 1.0) / k
}

/// C: `sigmoid_factory` (src/cmsgamma.c)
#[inline]
pub fn sigmoid_factory(k: f64, t: f64) -> f64 {
    let correction = 0.5 / sigmoid_base(k, 1.0);
    correction * sigmoid_base(k, 2.0 * t - 1.0) + 0.5
}

/// C: `inverse_sigmoid_factory` (src/cmsgamma.c)
#[inline]
pub fn inverse_sigmoid_factory(k: f64, t: f64) -> f64 {
    let correction = 0.5 / sigmoid_base(k, 1.0);
    (inverted_sigmoid_base(k, (t - 0.5) / correction) + 1.0) / 2.0
}

/// C: `DefaultEvalParametricFn` (src/cmsgamma.c). Unknown types return 0.
pub fn default_eval_parametric_fn(ty: i32, p: &[f64; 10], r: f64) -> f64 {
    let tol = MATRIX_DET_TOLERANCE;
    let e: f64;
    let disc: f64;
    let val: f64;
    match ty {
        1 => {
            if r < 0.0 {
                val = if fabs(p[0] - 1.0) < tol { r } else { 0.0 };
            } else {
                val = pow(r, p[0]);
            }
        }
        -1 => {
            if r < 0.0 {
                val = if fabs(p[0] - 1.0) < tol { r } else { 0.0 };
            } else if fabs(p[0]) < tol {
                val = PLUS_INF as f64;
            } else {
                val = pow(r, 1.0 / p[0]);
            }
        }
        2 => {
            if fabs(p[1]) < tol {
                val = 0.0;
            } else {
                disc = -p[2] / p[1];
                if r >= disc {
                    e = p[1] * r + p[2];
                    val = if e > 0.0 { pow(e, p[0]) } else { 0.0 };
                } else {
                    val = 0.0;
                }
            }
        }
        -2 => {
            if fabs(p[0]) < tol || fabs(p[1]) < tol {
                val = 0.0;
            } else {
                let mut v = if r < 0.0 { 0.0 } else { (pow(r, 1.0 / p[0]) - p[2]) / p[1] };
                if v < 0.0 {
                    v = 0.0;
                }
                val = v;
            }
        }
        3 => {
            if fabs(p[1]) < tol {
                val = 0.0;
            } else {
                let mut d = -p[2] / p[1];
                if d < 0.0 {
                    d = 0.0;
                }
                if r >= d {
                    e = p[1] * r + p[2];
                    val = if e > 0.0 { pow(e, p[0]) + p[3] } else { 0.0 };
                } else {
                    val = p[3];
                }
            }
        }
        -3 => {
            if fabs(p[0]) < tol || fabs(p[1]) < tol {
                val = 0.0;
            } else if r >= p[3] {
                e = r - p[3];
                val = if e > 0.0 { (pow(e, 1.0 / p[0]) - p[2]) / p[1] } else { 0.0 };
            } else {
                val = -p[2] / p[1];
            }
        }
        4 => {
            if r >= p[4] {
                e = p[1] * r + p[2];
                val = if e > 0.0 { pow(e, p[0]) } else { 0.0 };
            } else {
                val = r * p[3];
            }
        }
        -4 => {
            e = p[1] * p[4] + p[2];
            disc = if e < 0.0 { 0.0 } else { pow(e, p[0]) };
            if r >= disc {
                if fabs(p[0]) < tol || fabs(p[1]) < tol {
                    val = 0.0;
                } else {
                    val = (pow(r, 1.0 / p[0]) - p[2]) / p[1];
                }
            } else if fabs(p[3]) < tol {
                val = 0.0;
            } else {
                val = r / p[3];
            }
        }
        5 => {
            if r >= p[4] {
                e = p[1] * r + p[2];
                val = if e > 0.0 { pow(e, p[0]) + p[5] } else { p[5] };
            } else {
                val = r * p[3] + p[6];
            }
        }
        -5 => {
            disc = p[3] * p[4] + p[6];
            if r >= disc {
                e = r - p[5];
                if e < 0.0 {
                    val = 0.0;
                } else if fabs(p[0]) < tol || fabs(p[1]) < tol {
                    val = 0.0;
                } else {
                    val = (pow(e, 1.0 / p[0]) - p[2]) / p[1];
                }
            } else if fabs(p[3]) < tol {
                val = 0.0;
            } else {
                val = (r - p[6]) / p[3];
            }
        }
        6 => {
            e = p[1] * r + p[2];
            if p[0] == 1.0 {
                val = e + p[3];
            } else if e < 0.0 {
                val = p[3];
            } else {
                val = pow(e, p[0]) + p[3];
            }
        }
        -6 => {
            if fabs(p[0]) < tol || fabs(p[1]) < tol {
                val = 0.0;
            } else {
                e = r - p[3];
                val = if e < 0.0 { 0.0 } else { (pow(e, 1.0 / p[0]) - p[2]) / p[1] };
            }
        }
        7 => {
            e = p[2] * pow(r, p[0]) + p[3];
            val = if e <= 0.0 { p[4] } else { p[1] * log10(e) + p[4] };
        }
        -7 => {
            if fabs(p[0]) < tol || fabs(p[1]) < tol || fabs(p[2]) < tol {
                val = 0.0;
            } else {
                val = pow((pow(10.0, (r - p[4]) / p[1]) - p[3]) / p[2], 1.0 / p[0]);
            }
        }
        8 => {
            val = p[0] * pow(p[1], p[2] * r + p[3]) + p[4];
        }
        -8 => {
            disc = r - p[4];
            if disc < 0.0 {
                val = 0.0;
            } else if fabs(p[0]) < tol || fabs(p[2]) < tol {
                val = 0.0;
            } else {
                val = (log(disc / p[0]) / log(p[1]) - p[3]) / p[2];
            }
        }
        108 => {
            if fabs(p[0]) < tol {
                val = 0.0;
            } else {
                val = pow(1.0 - pow(1.0 - r, 1.0 / p[0]), 1.0 / p[0]);
            }
        }
        -108 => {
            val = 1.0 - pow(1.0 - pow(r, p[0]), p[0]);
        }
        109 => val = sigmoid_factory(p[0], r),
        -109 => val = inverse_sigmoid_factory(p[0], r),
        _ => return 0.0,
    }
    val
}

/// C: `IsInSet`: position of `abs(ty)` in the collection's type list.
pub fn is_in_set(ty: i32, c: &dyn ParametricCurves) -> Option<usize> {
    let a = ty.wrapping_abs();
    c.types().iter().position(|&(t, _)| a == t)
}

/// C: `GetParametricCurveByType`: plug-in collections first (newest first), then the built-ins.
/// Returns the collection and the index of the type within it (index gives the parameter count).
pub fn get_parametric_curve_by_type(ctx: &Context, ty: i32) -> Option<(ParamEval, usize)> {
    for c in ctx.curve_plugins() {
        if let Some(i) = is_in_set(ty, c.as_ref()) {
            return Some((c.clone(), i));
        }
    }
    let d = DefaultCurves;
    is_in_set(ty, &d).map(|i| (Arc::new(d) as ParamEval, i))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Plugin;

    fn p(v: &[f64]) -> [f64; 10] {
        let mut a = [0.0; 10];
        a[..v.len()].copy_from_slice(v);
        a
    }

    #[test]
    fn basics() {
        assert_eq!(default_eval_parametric_fn(1, &p(&[2.0]), 0.5), 0.25);
        assert_eq!(default_eval_parametric_fn(1, &p(&[1.0]), -3.0), -3.0);
        assert_eq!(default_eval_parametric_fn(1, &p(&[2.0]), -3.0), 0.0);
        assert_eq!(default_eval_parametric_fn(-1, &p(&[0.0]), 0.5), PLUS_INF as f64);
        assert_eq!(default_eval_parametric_fn(77, &p(&[1.0]), 0.5), 0.0);
        let s = default_eval_parametric_fn(109, &p(&[2.0]), 0.5);
        assert!((s - 0.5).abs() < 1e-12);
    }

    #[test]
    fn lookup_order() {
        struct Over;
        impl ParametricCurves for Over {
            fn types(&self) -> &[(i32, u32)] {
                &[(1, 1), (500, 2)]
            }
            fn eval(&self, _: i32, _: &[f64; 10], _: f64) -> f64 {
                42.0
            }
        }
        let mut ctx = Context::new();
        let (c, i) = get_parametric_curve_by_type(&ctx, -4).unwrap();
        assert_eq!(i, 3);
        assert_eq!(c.types().len(), 10);
        assert!(get_parametric_curve_by_type(&ctx, 500).is_none());
        ctx.register(Plugin::ParametricCurves(Arc::new(Over))).unwrap();
        let (c, i) = get_parametric_curve_by_type(&ctx, -1).unwrap();
        assert_eq!((i, c.eval(1, &p(&[]), 0.0)), (0, 42.0));
        let (_, i) = get_parametric_curve_by_type(&ctx, 500).unwrap();
        assert_eq!(i, 1);
        let (c, _) = get_parametric_curve_by_type(&ctx, 2).unwrap();
        assert_eq!(c.types().len(), 10);
        assert_eq!(is_in_set(109, &DefaultCurves), Some(9));
        assert_eq!(is_in_set(0, &DefaultCurves), None);
    }
}
