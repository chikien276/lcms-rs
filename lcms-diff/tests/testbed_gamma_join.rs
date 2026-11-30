//! Differential test for the testbed join checks (unit `test-gamma-join`).
//!
//! Runs every step of testcms2.c 2641-2875 in both the C library and the Rust port and compares the
//! intermediate tables bit for bit (reverse, join, combine tables), plus each check's verdict.
extern crate lcms_diff;

use core::ffi::c_void;
use lcms_core::fixed::quantize_val;
use lcms_core::gamma::ToneCurve;
use lcms_core::Context;
use std::ptr::null_mut;

extern "C" {
    fn cmsBuildGamma(ctx: *mut c_void, g: f64) -> *mut c_void;
    fn cmsBuildParametricToneCurve(ctx: *mut c_void, ty: i32, p: *const f64) -> *mut c_void;
    fn cmsBuildTabulatedToneCurve16(ctx: *mut c_void, n: u32, v: *const u16) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsGetToneCurveEstimatedTableEntries(c: *const c_void) -> u32;
    fn cmsGetToneCurveEstimatedTable(c: *const c_void) -> *const u16;
    fn cmsIsToneCurveLinear(c: *const c_void) -> i32;
    fn cmsReverseToneCurve(c: *const c_void) -> *mut c_void;
    fn cmsJoinToneCurve(ctx: *mut c_void, x: *const c_void, y: *const c_void, n: u32) -> *mut c_void;
    fn cmsEvalToneCurve16(c: *const c_void, v: u16) -> u16;
    fn cmsEvalToneCurveFloat(c: *const c_void, v: f32) -> f32;
    fn _cmsQuantizeVal(i: f64, n: u32) -> u16;
    fn ref_BuildFakedDescending() -> *mut c_void;
}

struct C(*mut c_void);
impl Drop for C {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: owned curve.
            unsafe { cmsFreeToneCurve(self.0) }
        }
    }
}
impl C {
    fn table(&self) -> Vec<u16> {
        // SAFETY: the table pointer is valid for `n` entries while the curve lives.
        unsafe {
            let n = cmsGetToneCurveEstimatedTableEntries(self.0) as usize;
            core::slice::from_raw_parts(cmsGetToneCurveEstimatedTable(self.0), n).to_vec()
        }
    }
    fn linear(&self) -> bool {
        // SAFETY: valid curve.
        unsafe { cmsIsToneCurveLinear(self.0) != 0 }
    }
    fn rev(&self) -> C {
        // SAFETY: valid curve.
        C(unsafe { cmsReverseToneCurve(self.0) })
    }
    fn e16(&self, v: u16) -> u16 {
        // SAFETY: valid curve.
        unsafe { cmsEvalToneCurve16(self.0, v) }
    }
    fn ef(&self, v: f32) -> f32 {
        // SAFETY: valid curve.
        unsafe { cmsEvalToneCurveFloat(self.0, v) }
    }
}
fn c_join(x: &C, y: &C, n: u32) -> C {
    // SAFETY: valid curves.
    C(unsafe { cmsJoinToneCurve(null_mut(), x.0, y.0, n) })
}
fn c_tab(v: &[u16]) -> C {
    // SAFETY: valid slice.
    C(unsafe { cmsBuildTabulatedToneCurve16(null_mut(), v.len() as u32, v.as_ptr()) })
}
fn c_gamma(g: f64) -> C {
    // SAFETY: null context is the default.
    C(unsafe { cmsBuildGamma(null_mut(), g) })
}
fn c_srgb() -> C {
    let p = [2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045];
    // SAFETY: p has 5 entries.
    C(unsafe { cmsBuildParametricToneCurve(null_mut(), 4, p.as_ptr()) })
}

fn same(name: &str, r: &ToneCurve, c: &C) {
    assert_eq!(r.estimated_table(), &c.table()[..], "{name}: table mismatch");
    assert_eq!(r.is_linear(), c.linear(), "{name}: linear verdict");
}

#[test]
fn quantize_val_matches() {
    for n in [2u32, 3, 16, 256, 4096, 65535] {
        for i in 0..n {
            // SAFETY: pure function.
            assert_eq!(quantize_val(i as f64, n), unsafe { _cmsQuantizeVal(i as f64, n) }, "i={i} n={n}");
        }
    }
}

#[test]
fn joint_curves() {
    let ctx = Context::new();
    let rf = ToneCurve::build_gamma(&ctx, 3.0).unwrap();
    let rj = ToneCurve::join(&ctx, &rf, &rf, 256).unwrap();
    let cf = c_gamma(3.0);
    let cj = c_join(&cf, &cf, 256);
    same("joint", &rj, &cj);
    assert!(rj.is_linear());
}

#[test]
fn joint_descending() {
    let ctx = Context::new();
    let g = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
    let flipped: Vec<u16> = g.table16()[..4096].iter().map(|&v| 0xffff - v).collect();
    let rf = ToneCurve::build_tabulated16(&ctx, &flipped).unwrap();
    let rr = rf.reverse(&ctx).unwrap();
    let rj = ToneCurve::join(&ctx, &rr, &rr, 256).unwrap();
    // SAFETY: shim returns an owned curve.
    let cf = C(unsafe { ref_BuildFakedDescending() });
    let cr = cf.rev();
    let cj = c_join(&cr, &cr, 256);
    same("descending reverse", &rr, &cr);
    same("descending join", &rj, &cj);
    assert!(rj.is_linear());
}

#[test]
fn reverse_degenerated() {
    let ctx = Context::new();
    let tab: [u16; 16] = [
        0, 0, 0, 0, 0, 0x5555, 0x6666, 0x7777, 0x8888, 0x9999, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff,
    ];
    let rp = ToneCurve::build_tabulated16(&ctx, &tab).unwrap();
    let rg = rp.reverse(&ctx).unwrap();
    let cg = c_tab(&tab).rev();
    same("degenerated", &rg, &cg);
    for v in 0..=65535u16 {
        assert_eq!(rg.eval16(v), cg.e16(v), "eval16 {v}");
    }
    for (p, want) in [(0x5555u16, 0x5555i32), (0x7777, 0x7777), (0, 0x4444), (0xffff, 0xffff)] {
        assert!((want - rg.eval16(p) as i32).abs() < 2);
    }
}

#[test]
fn srgb_float_and_16() {
    let ctx = Context::new();
    let rf = {
        let p = [2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045];
        ToneCurve::build_parametric(&ctx, 4, &p).unwrap()
    };
    let rr = rf.reverse(&ctx).unwrap();
    let cf = c_srgb();
    let cr = cf.rev();
    same("srgb reverse", &rr, &cr);

    // CombineGammaFloat
    let mut rt = [0u16; 256];
    let mut ct = [0u16; 256];
    for i in 0..256 {
        let f = i as f32 / 255.0f32;
        let r = rr.eval_f32(rf.eval_f32(f));
        let c = cr.ef(cf.ef(f));
        assert_eq!(r.to_bits(), c.to_bits(), "float chain i={i}");
        rt[i] = lcms_core::math::floor(r as f64 * 65535.0 + 0.5) as u16;
        ct[i] = (c as f64 * 65535.0 + 0.5).floor() as u16;
    }
    assert_eq!(rt, ct);
    let rres = ToneCurve::build_tabulated16(&ctx, &rt).unwrap();
    same("srgb float", &rres, &c_tab(&ct));
    assert!(rres.is_linear());

    // CombineGamma16
    for i in 0..256 {
        let w = quantize_val(i as f64, 256);
        rt[i] = rr.eval16(rf.eval16(w));
        // SAFETY: pure function.
        let cw = unsafe { _cmsQuantizeVal(i as f64, 256) };
        assert_eq!(w, cw);
        ct[i] = cr.e16(cf.e16(cw));
    }
    assert_eq!(rt, ct);
    let rres = ToneCurve::build_tabulated16(&ctx, &rt).unwrap();
    same("srgb 16", &rres, &c_tab(&ct));
    assert!(rres.is_linear());
}

#[test]
fn sshaped() {
    let ctx = Context::new();
    let rf = ToneCurve::build_parametric(&ctx, 108, &[3.2]).unwrap();
    let _rr = rf.reverse(&ctx).unwrap();
    let rj = ToneCurve::join(&ctx, &rf, &rf, 4096).unwrap();
    let p = [3.2f64];
    // SAFETY: p has one entry.
    let cf = C(unsafe { cmsBuildParametricToneCurve(null_mut(), 108, p.as_ptr()) });
    let cj = c_join(&cf, &cf, 4096);
    same("sshaped", &rj, &cj);
    assert!(rj.is_linear());
}
