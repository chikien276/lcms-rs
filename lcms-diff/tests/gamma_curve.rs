//! Differential tests for gamma-curve: tone curve builders, evaluators and accessors against the C
//! reference (public cmsgamma.c API). Bit-exact (same libm, D1).
extern crate lcms_diff;

use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::{CurveSegment, ToneCurve};
use proptest::prelude::*;

#[repr(C)]
#[derive(Clone, Copy)]
struct CSeg {
    x0: f32,
    x1: f32,
    ty: i32,
    params: [f64; 10],
    n_grid: u32,
    sampled: *mut f32,
}

extern "C" {
    fn cmsBuildParametricToneCurve(ctx: *mut c_void, ty: i32, p: *const f64) -> *mut c_void;
    fn cmsBuildSegmentedToneCurve(ctx: *mut c_void, n: u32, s: *const CSeg) -> *mut c_void;
    fn cmsBuildTabulatedToneCurve16(ctx: *mut c_void, n: u32, v: *const u16) -> *mut c_void;
    fn cmsBuildTabulatedToneCurveFloat(ctx: *mut c_void, n: u32, v: *const f32) -> *mut c_void;
    fn cmsBuildGamma(ctx: *mut c_void, g: f64) -> *mut c_void;
    fn cmsDupToneCurve(c: *const c_void) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsEvalToneCurveFloat(c: *const c_void, v: f32) -> f32;
    fn cmsEvalToneCurve16(c: *const c_void, v: u16) -> u16;
    fn cmsGetToneCurveEstimatedTableEntries(c: *const c_void) -> u32;
    fn cmsGetToneCurveEstimatedTable(c: *const c_void) -> *const u16;
    fn cmsGetToneCurveParametricType(c: *const c_void) -> i32;
    fn cmsIsToneCurveMultisegment(c: *const c_void) -> i32;
    fn cmsGetToneCurveSegment(n: i32, c: *const c_void) -> *const CSeg;
}

struct C(*mut c_void);
impl Drop for C {
    fn drop(&mut self) {
        // SAFETY: owned curve pointer.
        unsafe { cmsFreeToneCurve(self.0) }
    }
}

fn same_f(a: f32, b: f32) -> bool {
    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
}

/// Compare everything observable between a Rust curve and a C curve.
fn compare(r: &ToneCurve, c: &C, floats: &[f32]) {
    let cp = c.0 as *const c_void;
    // SAFETY: valid curve pointers; the table has `entries` elements.
    unsafe {
        let n = cmsGetToneCurveEstimatedTableEntries(cp);
        assert_eq!(r.estimated_table_entries(), n);
        let t = core::slice::from_raw_parts(cmsGetToneCurveEstimatedTable(cp), n as usize);
        assert_eq!(r.estimated_table(), t, "table16");
        assert_eq!(r.parametric_type(), cmsGetToneCurveParametricType(cp));
        assert_eq!(r.is_multisegment() as i32, cmsIsToneCurveMultisegment(cp));
        for v in 0..=u16::MAX {
            assert_eq!(r.eval16(v), cmsEvalToneCurve16(cp, v), "eval16 {v}");
        }
        for &f in floats {
            let (a, b) = (r.eval_f32(f), cmsEvalToneCurveFloat(cp, f));
            assert!(same_f(a, b), "eval_f32({f:e}): {a:e} vs {b:e}");
        }
        assert!(cmsGetToneCurveSegment(-1, cp).is_null());
        assert!(r.segment(-1).is_none());
        let mut k = 0;
        loop {
            let s = cmsGetToneCurveSegment(k, cp);
            assert_eq!(s.is_null(), r.segment(k).is_none());
            if s.is_null() {
                break;
            }
            let s = &*s;
            match r.segment(k).unwrap() {
                CurveSegment::Parametric { x0, x1, ty, params } => {
                    assert_eq!((*x0, *x1, *ty), (s.x0, s.x1, s.ty));
                    // C leaves Params[5..] uninitialised for the segments built by cmsBuildTabulatedToneCurveFloat.
                    let n = if *ty == 6 { 5 } else { 10 };
                    assert_eq!(
                        params[..n].iter().map(|f| f.to_bits()).collect::<Vec<_>>(),
                        s.params[..n].iter().map(|f| f.to_bits()).collect::<Vec<_>>()
                    );
                }
                CurveSegment::Sampled { x0, x1, points } => {
                    assert_eq!((*x0, *x1, s.ty), (s.x0, s.x1, 0));
                    assert_eq!(points.len() as u32, s.n_grid);
                    let cp = core::slice::from_raw_parts(s.sampled, points.len());
                    assert_eq!(
                        points.iter().map(|f| f.to_bits()).collect::<Vec<_>>(),
                        cp.iter().map(|f| f.to_bits()).collect::<Vec<_>>()
                    );
                }
            }
            k += 1;
        }
    }
}

fn float_probe() -> Vec<f32> {
    let mut v = vec![
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.5,
        1e-7,
        1.0000001,
        0.9999999,
        2.0,
        -2.0,
        1e22,
        -1e22,
        f32::INFINITY,
        f32::NEG_INFINITY,
        0.0031308,
        0.04045,
    ];
    for i in 0..=1000 {
        v.push(i as f32 / 1000.0);
    }
    v
}

#[test]
fn parametric_all_types() {
    let ctx = Context::new();
    let sets: [[f64; 10]; 4] = [
        [2.2, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045, 0.0, 0.0, 0.0, 0.0, 0.0],
        [1.8, 0.9, 0.1, 0.2, 0.05, 0.01, 0.03, 0.0, 0.0, 0.0],
        [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        [3.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    ];
    let probe = float_probe();
    for ty in [1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6, -6, 7, -7, 8, -8, 108, -108, 109, -109] {
        for p in &sets {
            let r = ToneCurve::build_parametric(&ctx, ty, p).unwrap();
            // SAFETY: `p` has 10 doubles.
            let c = C(unsafe { cmsBuildParametricToneCurve(core::ptr::null_mut(), ty, p.as_ptr()) });
            assert!(!c.0.is_null());
            compare(&r, &c, &probe);
            // dup
            let d = r.dup();
            // SAFETY: valid pointer.
            let cd = C(unsafe { cmsDupToneCurve(c.0) });
            compare(&d, &cd, &probe);
        }
    }
}

#[test]
fn gamma_values() {
    let ctx = Context::new();
    let probe = float_probe();
    for g in [1.0, 1.0005, 1.001, 0.9995, 2.2, 0.45, 1.8, 0.0, -1.0, 4.0] {
        let r = ToneCurve::build_gamma(&ctx, g).unwrap();
        // SAFETY: plain call.
        let c = C(unsafe { cmsBuildGamma(core::ptr::null_mut(), g) });
        compare(&r, &c, &probe);
    }
}

#[test]
fn unknown_type_and_short_params() {
    let ctx = Context::new();
    assert!(ToneCurve::build_parametric(&ctx, 0, &[1.0]).is_err());
    assert!(ToneCurve::build_parametric(&ctx, 77, &[1.0]).is_err());
    assert!(ToneCurve::build_parametric(&ctx, 4, &[1.0]).is_err());
    assert!(ToneCurve::build_tabulated16(&ctx, &[]).is_err());
    assert!(ToneCurve::build_tabulated_f32(&ctx, &[]).is_err());
    assert!(ToneCurve::build_tabulated16(&ctx, &vec![0u16; 32761]).is_err());
    assert!(ToneCurve::build_tabulated16(&ctx, &vec![0u16; 32760]).is_ok());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]
    #[test]
    fn tabulated16(v in prop::collection::vec(any::<u16>(), 1..300)) {
        let ctx = Context::new();
        let r = ToneCurve::build_tabulated16(&ctx, &v).unwrap();
        // SAFETY: valid slice.
        let c = C(unsafe { cmsBuildTabulatedToneCurve16(core::ptr::null_mut(), v.len() as u32, v.as_ptr()) });
        compare(&r, &c, &float_probe());
    }

    #[test]
    fn tabulated_float(v in prop::collection::vec(-0.5f32..1.5, 2..300)) {
        let ctx = Context::new();
        let r = ToneCurve::build_tabulated_f32(&ctx, &v).unwrap();
        // SAFETY: valid slice.
        let c = C(unsafe { cmsBuildTabulatedToneCurveFloat(core::ptr::null_mut(), v.len() as u32, v.as_ptr()) });
        compare(&r, &c, &float_probe());
    }

    #[test]
    fn segmented(pts in prop::collection::vec(0.0f32..1.0, 2..40), g in 0.2f64..4.0, split in 0.1f32..0.9) {
        let ctx = Context::new();
        let mut p = [0.0f64; 10];
        p[0] = g;
        p[1] = 1.0;
        let mut pts = pts;
        let segs = [
            CurveSegment::Parametric { x0: -1e22, x1: split, ty: 4, params: [g, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045, 0.0, 0.0, 0.0, 0.0, 0.0] },
            CurveSegment::Sampled { x0: split, x1: 1.0, points: pts.clone() },
            CurveSegment::Parametric { x0: 1.0, x1: 1e22, ty: 6, params: [1.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
        ];
        let r = ToneCurve::build_segmented(&ctx, &segs).unwrap();
        let cs = [
            CSeg { x0: -1e22, x1: split, ty: 4, params: [g, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045, 0.0, 0.0, 0.0, 0.0, 0.0], n_grid: 0, sampled: core::ptr::null_mut() },
            CSeg { x0: split, x1: 1.0, ty: 0, params: [0.0; 10], n_grid: pts.len() as u32, sampled: pts.as_mut_ptr() },
            CSeg { x0: 1.0, x1: 1e22, ty: 6, params: [1.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], n_grid: 0, sampled: core::ptr::null_mut() },
        ];
        // SAFETY: valid segment array; C copies the sampled points.
        let c = C(unsafe { cmsBuildSegmentedToneCurve(core::ptr::null_mut(), 3, cs.as_ptr()) });
        compare(&r, &c, &float_probe());
        let _ = p;
    }
}
