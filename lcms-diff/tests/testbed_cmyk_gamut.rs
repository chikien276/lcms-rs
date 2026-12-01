//! Differential tests for unit `test-cmyk-gamut` (`CheckBlackPoint`, `CheckTAC`, `CheckGBD` of
//! `testbed/testcms2.c`). The same inputs go through the C library and the Rust port; results are compared
//! bit for bit.
use core::ffi::c_void;

#[path = "../../lcms-core/tests/common/mod.rs"]
mod common;

use common::cmyk_gamut::*;
use common::profiles::*;
use common::*;
use lcms_core::gbd::Gdb;
use lcms_core::gmt::detect::detect_tac;
use lcms_core::pcs::delta::lch_to_lab;
use lcms_core::profile::Profile;
use lcms_core::samp::detect::detect_destination_black_point;
use lcms_core::types::{CieLCh, CieLab};

use lcms_diff as _;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsDetectDestinationBlackPoint(out: *mut f64, h: H, intent: u32, flags: u32) -> i32;
    fn cmsDetectTAC(h: H) -> f64;
    fn cmsGBDAlloc(ctx: *mut c_void) -> H;
    fn cmsGBDFree(h: H);
    fn cmsGDBAddPoint(h: H, lab: *const f64) -> i32;
    fn cmsGDBCheckPoint(h: H, lab: *const f64) -> i32;
    fn cmsGDBCompute(h: H, flags: u32) -> i32;
}

fn open_c(b: &[u8]) -> H {
    let h = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), b.as_ptr(), b.len() as u32) };
    assert!(!h.is_null());
    h
}

#[test]
fn black_point_matches_c() {
    let h = Harness::new();
    for (name, intent) in BLACK_POINT_CASES {
        let bytes = black_point_profile_bytes(&h, name).unwrap();
        let rp = Profile::open_mem(&h.ctx, &bytes).unwrap();
        let cp = open_c(&bytes);
        let mut out = [0.0f64; 3];
        let cok = unsafe { cmsDetectDestinationBlackPoint(out.as_mut_ptr(), cp, intent, 0) } != 0;
        let (rok, b) = detect_destination_black_point(&rp, intent, 0);
        assert_eq!(rok, cok, "{name}");
        let rb = [b.X, b.Y, b.Z];
        for i in 0..3 {
            assert_eq!(rb[i].to_bits(), out[i].to_bits(), "{name} intent {intent} [{i}]: {rb:?} vs {out:?}");
        }
        unsafe { cmsCloseProfile(cp) };
    }
}

#[test]
fn tac_matches_c() {
    let h = Harness::new();
    for limit in [180.0, 220.0, 286.0, 310.0, 330.0] {
        let bytes = save_bytes(&create_fake_cmyk(&h.ctx, limit, true).unwrap()).unwrap();
        let rp = Profile::open_mem(&h.ctx, &bytes).unwrap();
        let cp = open_c(&bytes);
        let c = unsafe { cmsDetectTAC(cp) };
        let r = detect_tac(&rp);
        assert_eq!(r.to_bits(), c.to_bits(), "limit {limit}: rust {r} c {c}");
        unsafe { cmsCloseProfile(cp) };
    }
}

fn arr(l: &CieLab) -> [f64; 3] {
    [l.L, l.a, l.b]
}

/// Feeds the same Lab points to both gamut descriptors, then compares `CheckPoint` on a probe grid.
#[test]
fn gbd_matches_c() {
    let mut pts = Vec::new();
    for l in (0..=100).step_by(10) {
        for a in (-128..=128).step_by(16) {
            for b in (-128..=128).step_by(16) {
                if (a * a + b * b) < 90 * 90 {
                    pts.push(CieLab { L: l as f64, a: a as f64, b: b as f64 });
                }
            }
        }
    }
    for hue in 0..360 {
        pts.push(lch_to_lab(&CieLCh { L: 70.0, C: 60.0, h: hue as f64 }));
    }

    let mut g = Gdb::new();
    let ch = unsafe { cmsGBDAlloc(core::ptr::null_mut()) };
    assert!(!ch.is_null());
    for p in &pts {
        let r = g.add_point(p).is_ok();
        let c = unsafe { cmsGDBAddPoint(ch, arr(p).as_ptr()) } != 0;
        assert_eq!(r, c);
    }
    assert!(g.compute().is_ok());
    assert!(unsafe { cmsGDBCompute(ch, 0) } != 0);

    let mut inside = 0;
    for l in (0..=100).step_by(5) {
        for a in (-140..=140).step_by(7) {
            for b in (-140..=140).step_by(7) {
                let p = CieLab { L: l as f64, a: a as f64, b: b as f64 };
                let r = g.check_point(&p);
                let c = unsafe { cmsGDBCheckPoint(ch, arr(&p).as_ptr()) } != 0;
                assert_eq!(r, c, "probe {p:?}");
                inside += r as u32;
            }
        }
    }
    assert!(inside > 0);
    unsafe { cmsGBDFree(ch) };
}
