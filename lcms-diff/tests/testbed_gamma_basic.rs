//! Differential test for the basic gamma testbed checks (unit `test-gamma-basic`).
//! Rust vs C on the exact curves and loops of testcms2.c `CheckGamma*`: bit-exact float/16-bit
//! evaluation, `cmsEstimateGamma`, and the max error that C only prints.
extern crate lcms_diff;

use lcms_core::gamma::ToneCurve;
use lcms_core::math::{floor, pow, powf};
use lcms_core::Context;
use std::ffi::c_void;
use std::ptr::null_mut;

extern "C" {
    fn cmsBuildGamma(ctx: *mut c_void, g: f64) -> *mut c_void;
    fn cmsBuildTabulatedToneCurveFloat(ctx: *mut c_void, n: u32, v: *const f32) -> *mut c_void;
    fn cmsBuildTabulatedToneCurve16(ctx: *mut c_void, n: u32, v: *const u16) -> *mut c_void;
    fn cmsEvalToneCurveFloat(c: *const c_void, v: f32) -> f32;
    fn cmsEvalToneCurve16(c: *const c_void, v: u16) -> u16;
    fn cmsEstimateGamma(c: *const c_void, p: f64) -> f64;
    fn cmsFreeToneCurve(c: *mut c_void);
}

fn float_table(g: f64) -> Vec<f32> {
    (0..=1024).map(|i| powf((i as f64 / 1024.0) as f32, g as f32)).collect()
}
fn word_table(g: f64) -> Vec<u16> {
    (0..=1024).map(|i| floor(pow((i as f64 / 1024.0) as f32 as f64, g) * 65535.0 + 0.5) as u16).collect()
}

fn compare(name: &str, r: &ToneCurve, c: *mut c_void, g: f64, last: i32) {
    assert!(!c.is_null(), "{name}");
    let (mut mr, mut mc) = (0.0f64, 0.0f64);
    for i in 0..=last {
        let x = (i as f64 / 65535.0) as f32;
        let (a, b) = (r.eval_f32(x), unsafe { cmsEvalToneCurveFloat(c, x) });
        assert_eq!(a.to_bits(), b.to_bits(), "{name} x={x}: rust {a} c {b}");
        let val = pow(x as f64, g);
        mr = mr.max((val - a as f64).abs());
        mc = mc.max((val - b as f64).abs());
    }
    assert_eq!(mr.to_bits(), mc.to_bits(), "{name} MaxErr");
    for v in 0..=0xffffu32 {
        let (a, b) = (r.eval16(v as u16), unsafe { cmsEvalToneCurve16(c, v as u16) });
        assert_eq!(a, b, "{name} eval16 {v}");
    }
    let (er, ec) = (r.estimate_gamma(0.001), unsafe { cmsEstimateGamma(c, 0.001) });
    assert_eq!(er.to_bits(), ec.to_bits(), "{name} estimate");
    assert!((er - g).abs() <= 0.001, "{name}: estimate {er} vs {g}");
    unsafe { cmsFreeToneCurve(c) };
}

#[test]
fn gamma_basic_matches_c() {
    let ctx = Context::new();
    for g in [1.0, 1.8, 2.2, 3.0] {
        let r = ToneCurve::build_gamma(&ctx, g).unwrap();
        compare(&format!("gamma {g}"), &r, unsafe { cmsBuildGamma(null_mut(), g) }, g, 0xffff - 1);
    }
    for g in [1.8, 2.2, 3.0] {
        let ft = float_table(g);
        let r = ToneCurve::build_tabulated_f32(&ctx, &ft).unwrap();
        compare(
            &format!("float table {g}"),
            &r,
            unsafe { cmsBuildTabulatedToneCurveFloat(null_mut(), 1025, ft.as_ptr()) },
            g,
            0xffff,
        );
        let wt = word_table(g);
        let r = ToneCurve::build_tabulated16(&ctx, &wt).unwrap();
        compare(
            &format!("word table {g}"),
            &r,
            unsafe { cmsBuildTabulatedToneCurve16(null_mut(), 1025, wt.as_ptr()) },
            g,
            0xffff,
        );
    }
}
