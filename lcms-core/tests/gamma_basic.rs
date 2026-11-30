//! Testbed port, basic gamma checks (unit `test-gamma-basic`).
//!
//! C: `testbed/testcms2.c` lines 2428-2635 (`CheckGammaEstimation`, `CheckGammaCreation16`,
//! `CheckGammaCreationFlt`, `CheckGammaFloat` + 18/22/30, `CheckGammaFloatTable` + 18/22/30 Table,
//! `CheckGammaWordTable` + 18/22/30 TableWord). Differential comparison lives in
//! `lcms-diff/tests/testbed_gamma_basic.rs`.
mod common;

use common::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::math::{floor, pow, powf};

/// C: `CheckGammaEstimation`.
fn check_gamma_estimation(h: &mut Harness, c: &ToneCurve, g: f64) -> TestResult {
    let est = c.estimate_gamma(0.001);
    h.sub_test("Gamma estimation");
    if (est - g).abs() > 0.001 {
        return Err(format!("gamma estimation {est} != {g}"));
    }
    Ok(())
}

/// C: `CheckGammaCreation16`.
#[test]
fn check_gamma_creation16() {
    check("Gamma creation 16 bits", |h| {
        let lin = ToneCurve::build_gamma(&h.ctx, 1.0).unwrap();
        for i in 0..0xffffu32 {
            let input = i as u16;
            let out = lin.eval16(input);
            if input != out {
                return Err(format!("(lin gamma): Must be {input:x}, But is {out:x} : "));
            }
        }
        check_gamma_estimation(h, &lin, 1.0)
    });
}

/// C: `CheckGammaCreationFlt`.
#[test]
fn check_gamma_creation_flt() {
    check("Gamma creation Float", |h| {
        let lin = ToneCurve::build_gamma(&h.ctx, 1.0).unwrap();
        for i in 0..0xffffi32 {
            let input = (i as f64 / 65535.0) as f32;
            let out = lin.eval_f32(input);
            if ((input - out) as f64).abs() > (1.0 / 65535.0) {
                return Err(format!("(lin gamma): Must be {input}, But is {out} : "));
            }
        }
        check_gamma_estimation(h, &lin, 1.0)
    });
}

/// Max error of `curve` against `pow(in, g)` over `0..=last` (C: loop body shared by the float checks).
fn max_err(curve: &ToneCurve, g: f64, last: i32) -> f64 {
    let mut max = 0.0f64;
    for i in 0..=last {
        let input = (i as f64 / 65535.0) as f32;
        let out = curve.eval_f32(input);
        let val = pow(input as f64, g);
        let err = (val - out as f64).abs();
        if err > max {
            max = err;
        }
    }
    max
}

/// C: `CheckGammaFloat`. Note the C loop is `i < 0xffff`.
fn check_gamma_float(h: &mut Harness, g: f64) -> TestResult {
    let curve = ToneCurve::build_gamma(&h.ctx, g).unwrap();
    h.max_err = max_err(&curve, g, 0xffff - 1);
    check_gamma_estimation(h, &curve, g)
}

/// C: the 1025-entry `Values` table of `CheckGammaFloatTable`.
fn float_table(g: f64) -> Vec<f32> {
    (0..=1024)
        .map(|i| {
            let input = (i as f64 / 1024.0) as f32;
            powf(input, g as f32)
        })
        .collect()
}

/// C: the 1025-entry `Values` table of `CheckGammaWordTable`.
fn word_table(g: f64) -> Vec<u16> {
    (0..=1024)
        .map(|i| {
            let input = (i as f64 / 1024.0) as f32;
            floor(pow(input as f64, g) * 65535.0 + 0.5) as u16
        })
        .collect()
}

/// C: `CheckGammaFloatTable`.
fn check_gamma_float_table(h: &mut Harness, g: f64) -> TestResult {
    let curve = ToneCurve::build_tabulated_f32(&h.ctx, &float_table(g)).unwrap();
    h.max_err = max_err(&curve, g, 0xffff);
    check_gamma_estimation(h, &curve, g)
}

/// C: `CheckGammaWordTable`.
fn check_gamma_word_table(h: &mut Harness, g: f64) -> TestResult {
    let curve = ToneCurve::build_tabulated16(&h.ctx, &word_table(g)).unwrap();
    h.max_err = max_err(&curve, g, 0xffff);
    check_gamma_estimation(h, &curve, g)
}

macro_rules! gamma_tests {
    ($($name:ident, $title:expr, $f:ident, $g:expr;)*) => {$(
        #[test]
        fn $name() {
            check($title, |h| $f(h, $g));
        }
    )*};
}

gamma_tests! {
    check_gamma18, "Gamma 1.8", check_gamma_float, 1.8;
    check_gamma22, "Gamma 2.2", check_gamma_float, 2.2;
    check_gamma30, "Gamma 3.0", check_gamma_float, 3.0;
    check_gamma18_table, "Gamma 1.8 table", check_gamma_float_table, 1.8;
    check_gamma22_table, "Gamma 2.2 table", check_gamma_float_table, 2.2;
    check_gamma30_table, "Gamma 3.0 table", check_gamma_float_table, 3.0;
    check_gamma18_table_word, "Gamma 1.8 table word", check_gamma_word_table, 1.8;
    check_gamma22_table_word, "Gamma 2.2 table word", check_gamma_word_table, 2.2;
    check_gamma30_table_word, "Gamma 3.0 table word", check_gamma_word_table, 3.0;
}
