//! Differential tests for gamma-smooth: smooth2 and cmsSmoothToneCurve.
extern crate lcms_diff;

use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::smooth::smooth2;
use lcms_core::gamma::ToneCurve;
use proptest::prelude::*;

extern "C" {
    fn cmsBuildTabulatedToneCurve16(ctx: *mut c_void, n: u32, v: *const u16) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsGetToneCurveEstimatedTableEntries(c: *const c_void) -> u32;
    fn cmsGetToneCurveEstimatedTable(c: *const c_void) -> *const u16;
    fn cmsSmoothToneCurve(c: *mut c_void, lambda: f64) -> i32;
    fn ref_smooth2(w: *const f32, y: *const f32, z: *mut f32, lambda: f32, m: i32) -> i32;
}

fn check_curve(table: &[u16], lambda: f64) {
    let ctx = Context::new();
    let mut r = ToneCurve::build_tabulated16(&ctx, table).unwrap();
    // SAFETY: valid slice / curve.
    unsafe {
        let c = cmsBuildTabulatedToneCurve16(core::ptr::null_mut(), table.len() as u32, table.as_ptr());
        assert!(!c.is_null());
        let rc = r.smooth(lambda);
        let cc = cmsSmoothToneCurve(c, lambda) != 0;
        assert_eq!(rc, cc, "return, lambda={lambda} n={}", table.len());
        let n = cmsGetToneCurveEstimatedTableEntries(c) as usize;
        let ct = core::slice::from_raw_parts(cmsGetToneCurveEstimatedTable(c), n);
        assert_eq!(r.table16(), ct, "table, lambda={lambda} n={}", table.len());
        cmsFreeToneCurve(c);
    }
}

fn gamma_table(n: usize, g: f64) -> Vec<u16> {
    (0..n).map(|i| (65535.0 * (i as f64 / (n - 1) as f64).powf(g) + 0.5) as u16).collect()
}

const LAMBDAS: [f64; 9] = [0.0, 1e-5, 0.5, 1.0, 10.0, 1000.0, -1.0, -10.0, -1e-5];

#[test]
fn gamma_tables_all_lambdas() {
    for n in [3usize, 4, 5, 16, 256, 1024, 4096, 4097, 4100] {
        let t = gamma_table(n, 2.2);
        for l in LAMBDAS {
            check_curve(&t, l);
        }
    }
}

#[test]
fn degenerate_tables() {
    let n = 256;
    let zeros: Vec<u16> = (0..n).map(|i| if i < 200 { 0 } else { (i * 200) as u16 }).collect();
    let poles: Vec<u16> = (0..n).map(|i| if i < 20 { (i * 100) as u16 } else { 65535 }).collect();
    let nonmono: Vec<u16> = (0..n).map(|i| if i % 2 == 0 { 60000 } else { 100 }).collect();
    for t in [&zeros, &poles, &nonmono] {
        for l in LAMBDAS {
            check_curve(t, l);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]
    #[test]
    fn noisy(table in proptest::collection::vec(any::<u16>(), 1..600), l in prop_oneof![Just(0.5f64), Just(-3.0), 1e-6f64..2000.0, -2000.0f64..-1e-6]) {
        check_curve(&table, l);
    }

    #[test]
    fn noisy_monotone(mut table in proptest::collection::vec(any::<u16>(), 4..300), l in 0.001f64..500.0) {
        table.sort();
        check_curve(&table, l);
        check_curve(&table, -l);
    }

    #[test]
    fn smooth2_direct(y in proptest::collection::vec(0.0f32..65535.0, 4..200), lambda in 0.0f32..1000.0) {
        let m = y.len();
        let mut yy = vec![0.0f32; m + 1];
        let mut w = vec![0.0f32; m + 1];
        for i in 0..m { yy[i + 1] = y[i]; w[i + 1] = 1.0; }
        let mut zr = vec![0.0f32; m + 1];
        let mut zc = vec![0.0f32; m + 1];
        let rr = smooth2(&w, &yy, &mut zr, lambda, m);
        // SAFETY: arrays have m+1 elements.
        let rc = unsafe { ref_smooth2(w.as_ptr(), yy.as_ptr(), zc.as_mut_ptr(), lambda, m as i32) } != 0;
        prop_assert_eq!(rr, rc);
        let a: Vec<u32> = zr.iter().map(|f| f.to_bits()).collect();
        let b: Vec<u32> = zc.iter().map(|f| f.to_bits()).collect();
        prop_assert_eq!(a, b);
    }
}
