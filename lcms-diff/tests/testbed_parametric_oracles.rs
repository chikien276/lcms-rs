//! Differential test for the testbed parametric oracles (unit `test-parametric-oracles`).
//!
//! The oracles are test-local; the library side is compared bit for bit against the C library:
//! `cmsEvalToneCurveFloat` of `cmsBuildParametricToneCurve(+-Type)` for the exact `CheckParametricToneCurves`
//! parameters, on i/1000 and on a dense float grid. The oracle functions (copied from testcms2.c) are also
//! evaluated in C-equivalent f64 to confirm the check passes against the C curve too.
extern crate lcms_diff;

use lcms_core::gamma::ToneCurve;
use lcms_core::math::{log10, pow};
use lcms_core::Context;
use std::ffi::c_void;
use std::ptr::null_mut;

extern "C" {
    fn cmsBuildParametricToneCurve(ctx: *mut c_void, ty: i32, p: *const f64) -> *mut c_void;
    fn cmsEvalToneCurveFloat(c: *const c_void, v: f32) -> f32;
    fn cmsFreeToneCurve(c: *mut c_void);
}

type F = fn(f32, &[f64]) -> f32;
fn gamma(x: f32, p: &[f64]) -> f32 {
    pow(x as f64, p[0]) as f32
}
fn cie122(x: f32, p: &[f64]) -> f32 {
    let x = x as f64;
    (if x >= -p[2] / p[1] {
        let e = p[1] * x + p[2];
        if e > 0.0 {
            pow(e, p[0])
        } else {
            0.0
        }
    } else {
        0.0
    }) as f32
}
fn iec3(x: f32, p: &[f64]) -> f32 {
    let x = x as f64;
    (if x >= -p[2] / p[1] {
        let e = p[1] * x + p[2];
        if e > 0.0 {
            pow(e, p[0]) + p[3]
        } else {
            0.0
        }
    } else {
        p[3]
    }) as f32
}
fn iec21(x: f32, p: &[f64]) -> f32 {
    let x = x as f64;
    (if x >= p[4] {
        let e = p[1] * x + p[2];
        if e > 0.0 {
            pow(e, p[0])
        } else {
            0.0
        }
    } else {
        x * p[3]
    }) as f32
}
fn p5(x: f32, p: &[f64]) -> f32 {
    let x = x as f64;
    (if x >= p[4] {
        let e = p[1] * x + p[2];
        if e > 0.0 {
            pow(e, p[0]) + p[5]
        } else {
            0.0
        }
    } else {
        x * p[3] + p[6]
    }) as f32
}
fn p6(x: f32, p: &[f64]) -> f32 {
    let e = p[1] * x as f64 + p[2];
    (if e > 0.0 { pow(e, p[0]) + p[3] } else { 0.0 }) as f32
}
fn p7(x: f32, p: &[f64]) -> f32 {
    (p[1] * log10(p[2] * pow(x as f64, p[0]) + p[3]) + p[4]) as f32
}
fn p8(x: f32, p: &[f64]) -> f32 {
    (p[0] * pow(p[1], p[2] * x as f64 + p[3]) + p[4]) as f32
}
fn sig(x: f32, p: &[f64]) -> f32 {
    pow(1.0 - pow((1.0f32 - x) as f64, 1.0 / p[0]), 1.0 / p[0]) as f32
}

fn cases() -> Vec<(&'static str, F, i32, Vec<f64>)> {
    vec![
        ("Gamma", gamma, 1, vec![2.2]),
        ("CIE122", cie122, 2, vec![2.2, 1.5, -0.5]),
        ("IEC3", iec3, 3, vec![2.2, 1.5, -0.5, 0.3]),
        ("IEC21", iec21, 4, vec![2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045]),
        ("p5", p5, 5, vec![2.2, 0.7, 0.2, 0.3, 0.1, 0.5, 0.2]),
        ("p6", p6, 6, vec![2.2, 0.7, 0.2, 0.3]),
        ("p7", p7, 7, vec![2.2, 0.9, 0.9, 0.02, 0.1]),
        ("p8", p8, 8, vec![0.9, 0.9, 1.02, 0.1, 0.2]),
        ("sigmoidal", sig, 108, vec![1.9]),
    ]
}

#[test]
fn parametric_curves_match_c_bit_exact() {
    let ctx = Context::new();
    for (name, f, ty, p) in cases() {
        let mut pp = [0.0f64; 10];
        pp[..p.len()].copy_from_slice(&p);
        for sign in [1, -1] {
            let rc = ToneCurve::build_parametric(&ctx, sign * ty, &p).unwrap();
            let cc = unsafe { cmsBuildParametricToneCurve(null_mut(), sign * ty, pp.as_ptr()) };
            assert!(!cc.is_null(), "{name}");
            let mut xs: Vec<f32> = (0..=1000).map(|i| i as f32 / 1000.0).collect();
            xs.extend((0..=65535u32).map(|i| i as f32 / 65535.0));
            xs.extend([-0.5, 1.5, 0.0, 1.0]);
            for &x in &xs {
                let r = rc.eval_f32(x);
                let c = unsafe { cmsEvalToneCurveFloat(cc, x) };
                assert_eq!(r.to_bits(), c.to_bits(), "{name} sign {sign} x={x}: rust {r} c {c}");
            }
            if sign == 1 {
                // Oracle vs C curve, then inverse round trip as in CheckSingleParametric.
                let cinv = unsafe { cmsBuildParametricToneCurve(null_mut(), -ty, pp.as_ptr()) };
                for i in 0..=1000 {
                    let x = i as f32 / 1000.0;
                    let y_fn = f(x, &p);
                    let y = unsafe { cmsEvalToneCurveFloat(cc, x) };
                    let xi = unsafe { cmsEvalToneCurveFloat(cinv, y) };
                    let y2 = f(xi, &p);
                    let tol = 1.0 / 65535.0;
                    assert!((y_fn as f64 - y as f64).abs() <= tol, "{name} fwd x={x}");
                    assert!((y_fn as f64 - y2 as f64).abs() <= tol, "{name} inv x={x}");
                }
                unsafe { cmsFreeToneCurve(cinv) };
            }
            unsafe { cmsFreeToneCurve(cc) };
        }
    }
}
