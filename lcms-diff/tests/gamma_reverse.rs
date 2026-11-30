//! Differential tests for gamma-reverse-analysis: predicates, estimate_gamma, reverse, join.
extern crate lcms_diff;

use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use proptest::prelude::*;

extern "C" {
    fn cmsBuildParametricToneCurve(ctx: *mut c_void, ty: i32, p: *const f64) -> *mut c_void;
    fn cmsBuildTabulatedToneCurve16(ctx: *mut c_void, n: u32, v: *const u16) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsGetToneCurveEstimatedTableEntries(c: *const c_void) -> u32;
    fn cmsGetToneCurveEstimatedTable(c: *const c_void) -> *const u16;
    fn cmsGetToneCurveParametricType(c: *const c_void) -> i32;
    fn cmsIsToneCurveLinear(c: *const c_void) -> i32;
    fn cmsIsToneCurveMonotonic(c: *const c_void) -> i32;
    fn cmsIsToneCurveDescending(c: *const c_void) -> i32;
    fn cmsEstimateGamma(c: *const c_void, p: f64) -> f64;
    fn cmsReverseToneCurve(c: *const c_void) -> *mut c_void;
    fn cmsReverseToneCurveEx(n: u32, c: *const c_void) -> *mut c_void;
    fn cmsJoinToneCurve(ctx: *mut c_void, x: *const c_void, y: *const c_void, n: u32) -> *mut c_void;
}

struct C(*mut c_void);
impl Drop for C {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: owned curve pointer.
            unsafe { cmsFreeToneCurve(self.0) }
        }
    }
}

fn c_tab(v: &[u16]) -> C {
    // SAFETY: valid slice.
    C(unsafe { cmsBuildTabulatedToneCurve16(core::ptr::null_mut(), v.len() as u32, v.as_ptr()) })
}

fn c_table(c: &C) -> Vec<u16> {
    // SAFETY: valid curve.
    unsafe {
        let n = cmsGetToneCurveEstimatedTableEntries(c.0);
        core::slice::from_raw_parts(cmsGetToneCurveEstimatedTable(c.0), n as usize).to_vec()
    }
}

fn check_preds(r: &ToneCurve, c: &C) {
    // SAFETY: valid curve.
    unsafe {
        assert_eq!(r.is_linear() as i32, cmsIsToneCurveLinear(c.0));
        assert_eq!(r.is_monotonic() as i32, cmsIsToneCurveMonotonic(c.0));
        assert_eq!(r.is_descending() as i32, cmsIsToneCurveDescending(c.0));
        for p in [0.001, 0.01, 0.1, 1e9] {
            assert_eq!(r.estimate_gamma(p).to_bits(), cmsEstimateGamma(c.0, p).to_bits());
        }
    }
}

fn check_reverse(ctx: &Context, r: &ToneCurve, c: &C, n: u32) {
    let rr = r.reverse_ex(ctx, n);
    // SAFETY: valid curve.
    let cr = C(unsafe { cmsReverseToneCurveEx(n, c.0) });
    match rr {
        Err(_) => assert!(cr.0.is_null()),
        Ok(rr) => {
            assert!(!cr.0.is_null());
            assert_eq!(rr.estimated_table(), &c_table(&cr)[..], "reverse n={n}");
            // SAFETY: valid curve.
            assert_eq!(rr.parametric_type(), unsafe { cmsGetToneCurveParametricType(cr.0) });
        }
    }
}

fn check_join(ctx: &Context, x: &ToneCurve, cx: &C, y: &ToneCurve, cy: &C, n: u32) {
    let rj = ToneCurve::join(ctx, x, y, n);
    // SAFETY: valid curves.
    let cj = C(unsafe { cmsJoinToneCurve(core::ptr::null_mut(), cx.0, cy.0, n) });
    match rj {
        Err(_) => assert!(cj.0.is_null()),
        Ok(rj) => {
            assert_eq!(rj.estimated_table(), &c_table(&cj)[..], "join n={n}");
        }
    }
}

#[test]
fn analytic_and_gamma() {
    let ctx = Context::new();
    let sets: [[f64; 10]; 3] = [
        [2.2, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045, 0.0, 0.0, 0.0, 0.0, 0.0],
        [1.8, 0.9, 0.1, 0.2, 0.05, 0.01, 0.03, 0.0, 0.0, 0.0],
        [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    ];
    for ty in [1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6, -6, 7, -7, 8, -8, 108, -108, 109, -109] {
        for p in &sets {
            let r = ToneCurve::build_parametric(&ctx, ty, p).unwrap();
            // SAFETY: 10 doubles.
            let c = C(unsafe { cmsBuildParametricToneCurve(core::ptr::null_mut(), ty, p.as_ptr()) });
            check_preds(&r, &c);
            for n in [0, 1, 2, 3, 256, 4096] {
                check_reverse(&ctx, &r, &c, n);
            }
            // default reverse
            if let Ok(rr) = r.reverse(&ctx) {
                // SAFETY: valid curve.
                let cr = C(unsafe { cmsReverseToneCurve(c.0) });
                assert_eq!(rr.estimated_table(), &c_table(&cr)[..]);
            }
        }
    }
}

#[test]
fn joins() {
    let ctx = Context::new();
    let mk = |ty: i32, g: f64| {
        let p = [g, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045, 0.0, 0.0, 0.0, 0.0, 0.0];
        let r = ToneCurve::build_parametric(&ctx, ty, &p).unwrap();
        // SAFETY: 10 doubles.
        let c = C(unsafe { cmsBuildParametricToneCurve(core::ptr::null_mut(), ty, p.as_ptr()) });
        (r, c)
    };
    let cs = [mk(1, 2.2), mk(4, 2.4), mk(1, 1.0), mk(-1, 2.2), mk(1, 0.45)];
    let tab: Vec<u16> = (0..64).map(|i| ((i * i * 65535) / (63 * 63)) as u16).collect();
    let tr = ToneCurve::build_tabulated16(&ctx, &tab).unwrap();
    let tc = c_tab(&tab);
    for (x, cx) in cs.iter().map(|(a, b)| (a, b)).chain(core::iter::once((&tr, &tc))) {
        for (y, cy) in cs.iter().map(|(a, b)| (a, b)).chain(core::iter::once((&tr, &tc))) {
            for n in [2, 256, 1025, 4096] {
                check_join(&ctx, x, cx, y, cy, n);
            }
        }
    }
}

#[test]
fn crafted_tables() {
    let ctx = Context::new();
    let tables: Vec<Vec<u16>> = vec![
        vec![0],
        vec![5],
        vec![0, 65535],
        vec![65535, 0],
        vec![7, 7],
        vec![0, 0, 0, 65535],
        vec![0, 65535, 65535, 65535],
        vec![100, 100, 100, 60000, 60000],
        vec![65535, 65535, 0, 0],
        vec![0, 30000, 20000, 65535],
        vec![0, 2, 1, 65535],
        vec![0, 3, 0, 65535],
        vec![1000, 2000, 3000],
        vec![40000, 20000, 30000, 0],
    ];
    for t in &tables {
        let r = ToneCurve::build_tabulated16(&ctx, t).unwrap();
        let c = c_tab(t);
        check_preds(&r, &c);
        for n in [1, 2, 3, 5, 256, 4096] {
            check_reverse(&ctx, &r, &c, n);
        }
    }
}

#[test]
fn linear_diff_edges() {
    let ctx = Context::new();
    for off in [0i32, 14, 15, 16, 17] {
        let t: Vec<u16> = (0..256)
            .map(|i| ((i * 65535 / 255) as i32 + if i == 100 { off } else { 0 }).clamp(0, 65535) as u16)
            .collect();
        let r = ToneCurve::build_tabulated16(&ctx, &t).unwrap();
        check_preds(&r, &c_tab(&t));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]
    #[test]
    fn random_tables(t in prop::collection::vec(any::<u16>(), 1..80), n in prop::sample::select(vec![1u32, 2, 3, 17, 256, 1025])) {
        let ctx = Context::new();
        let r = ToneCurve::build_tabulated16(&ctx, &t).unwrap();
        let c = c_tab(&t);
        check_preds(&r, &c);
        check_reverse(&ctx, &r, &c, n);
    }

    #[test]
    fn random_monotonic(mut t in prop::collection::vec(any::<u16>(), 2..300), desc in any::<bool>(), ripple in 0u16..4) {
        t.sort();
        if desc { t.reverse(); }
        for (i, v) in t.iter_mut().enumerate() {
            if i % 7 == 3 { *v = v.saturating_add(ripple); }
        }
        let ctx = Context::new();
        let r = ToneCurve::build_tabulated16(&ctx, &t).unwrap();
        let c = c_tab(&t);
        check_preds(&r, &c);
        check_reverse(&ctx, &r, &c, 4096);
        check_join(&ctx, &r, &c, &r, &c, 64);
    }
}
