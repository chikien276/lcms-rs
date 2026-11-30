//! Testbed port, parametric tone curve oracles (unit `test-parametric-oracles`).
//!
//! C: `testbed/testcms2.c` lines 2882-3153 (`Gamma`, `CIE122`, `IEC61966_3`, `IEC61966_21`, `param_5..8`,
//! `sigmoidal`, `CheckSingleParametric`, `CheckParametricToneCurves`).
//! The oracles evaluate in f64 (libm pow/log10) and cast the result to f32, literally as in C.
//! Comparison against the C library lives in `lcms-diff/tests/testbed_parametric_oracles.rs`.
mod common;

use common::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::math::{log10, pow};

type OracleFn = fn(f32, &[f64]) -> f32;

fn gamma(x: f32, p: &[f64]) -> f32 {
    pow(x as f64, p[0]) as f32
}

fn cie122(x: f32, p: &[f64]) -> f32 {
    let x = x as f64;
    let val = if x >= -p[2] / p[1] {
        let e = p[1] * x + p[2];
        if e > 0.0 {
            pow(e, p[0])
        } else {
            0.0
        }
    } else {
        0.0
    };
    val as f32
}

fn iec61966_3(x: f32, p: &[f64]) -> f32 {
    let x = x as f64;
    let val = if x >= -p[2] / p[1] {
        let e = p[1] * x + p[2];
        if e > 0.0 {
            pow(e, p[0]) + p[3]
        } else {
            0.0
        }
    } else {
        p[3]
    };
    val as f32
}

fn iec61966_21(x: f32, p: &[f64]) -> f32 {
    let x = x as f64;
    let val = if x >= p[4] {
        let e = p[1] * x + p[2];
        if e > 0.0 {
            pow(e, p[0])
        } else {
            0.0
        }
    } else {
        x * p[3]
    };
    val as f32
}

fn param_5(x: f32, p: &[f64]) -> f32 {
    let x = x as f64;
    let val = if x >= p[4] {
        let e = p[1] * x + p[2];
        if e > 0.0 {
            pow(e, p[0]) + p[5]
        } else {
            0.0
        }
    } else {
        x * p[3] + p[6]
    };
    val as f32
}

fn param_6(x: f32, p: &[f64]) -> f32 {
    let e = p[1] * x as f64 + p[2];
    (if e > 0.0 { pow(e, p[0]) + p[3] } else { 0.0 }) as f32
}

fn param_7(x: f32, p: &[f64]) -> f32 {
    (p[1] * log10(p[2] * pow(x as f64, p[0]) + p[3]) + p[4]) as f32
}

fn param_8(x: f32, p: &[f64]) -> f32 {
    (p[0] * pow(p[1], p[2] * x as f64 + p[3]) + p[4]) as f32
}

// C: `1 - x` is evaluated in f32 (x is float, 1 is int).
fn sigmoidal(x: f32, p: &[f64]) -> f32 {
    pow(1.0 - pow((1.0f32 - x) as f64, 1.0 / p[0]), 1.0 / p[0]) as f32
}

/// C: `CheckSingleParametric`.
fn check_single_parametric(h: &mut Harness, name: &str, f: OracleFn, ty: i32, params: &[f64]) -> TestResult {
    let tc = ToneCurve::build_parametric(&h.ctx, ty, params).map_err(|e| format!("{e:?}"))?;
    let tc_1 = ToneCurve::build_parametric(&h.ctx, -ty, params).map_err(|e| format!("{e:?}"))?;
    for i in 0..=1000 {
        let x = i as f32 / 1000.0;
        let y_fn = f(x, params);
        let y_param = tc.eval_f32(x);
        let x_param = tc_1.eval_f32(y_param);
        let y_param2 = f(x_param, params);
        h.is_good_val(name, y_fn as f64, y_param as f64, FIXED_PRECISION_15_16)?;
        h.is_good_val(&format!("Inverse {name}"), y_fn as f64, y_param2 as f64, FIXED_PRECISION_15_16)?;
    }
    Ok(())
}

/// C: `CheckParametricToneCurves`.
#[test]
fn check_parametric_tone_curves() {
    check("Parametric curves", |h| {
        check_single_parametric(h, "Gamma", gamma, 1, &[2.2])?;
        check_single_parametric(h, "CIE122-1966", cie122, 2, &[2.2, 1.5, -0.5])?;
        check_single_parametric(h, "IEC 61966-3", iec61966_3, 3, &[2.2, 1.5, -0.5, 0.3])?;
        check_single_parametric(
            h,
            "IEC 61966-2.1",
            iec61966_21,
            4,
            &[2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045],
        )?;
        check_single_parametric(h, "param_5", param_5, 5, &[2.2, 0.7, 0.2, 0.3, 0.1, 0.5, 0.2])?;
        check_single_parametric(h, "param_6", param_6, 6, &[2.2, 0.7, 0.2, 0.3])?;
        check_single_parametric(h, "param_7", param_7, 7, &[2.2, 0.9, 0.9, 0.02, 0.1])?;
        check_single_parametric(h, "param_8", param_8, 8, &[0.9, 0.9, 1.02, 0.1, 0.2])?;
        check_single_parametric(h, "sigmoidal", sigmoidal, 108, &[1.9])?;
        Ok(())
    });
}
