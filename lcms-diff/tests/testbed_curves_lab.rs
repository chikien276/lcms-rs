//! Differential tests for the testbed curves-only / Lab checks (unit `test-curves-lab`).
//! The C side is `testbed/testcms2.c` compiled unmodified through `c/shim_curves_lab.c`; the Rust side is
//! `lcms-core/tests/common/curves_lab.rs`. Verdicts agree, and for `CheckSeveralLab` the final `MaxDE`
//! agrees bit for bit.
#[path = "../../lcms-core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

use common::curves_lab::*;
use common::Harness;
use core::ffi::{c_char, c_void};
use lcms_core::format::*;
use lcms_core::sig::INTENT_RELATIVE_COLORIMETRIC;
use lcms_core::virt::simple::{create_lab2_profile, create_lab4_profile};
use lcms_core::xform::Transform;
use std::ffi::CStr;
use std::sync::Mutex;

/// The C checks share globals (`MaxDE`, `ReasonToFailBuffer`), so tests that call them run one at a time.
static C_LOCK: Mutex<()> = Mutex::new(());

use lcms_diff as _;

type H = *mut c_void;

extern "C" {
    fn cl_curves_only() -> i32;
    fn cl_float_lab() -> i32;
    fn cl_encoded_lab() -> i32;
    fn cl_stored_identities() -> i32;
    fn cl_several_lab(x: H) -> i32;
    fn cl_max_de() -> f64;
    fn cl_reason() -> *const c_char;
    fn cmsCreateLab4Profile(wp: *const c_void) -> H;
    fn cmsCreateLab2Profile(wp: *const c_void) -> H;
    fn cmsCreateTransform(i: H, inf: u32, o: H, outf: u32, intent: u32, flags: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsDeleteTransform(x: H);
}

fn reason() -> String {
    unsafe { CStr::from_ptr(cl_reason()) }.to_string_lossy().into_owned()
}

#[test]
fn curves_only_matches_c() {
    let _g = C_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = Harness::new();
    let r = check_curves_only_transforms(&mut h);
    let c = unsafe { cl_curves_only() };
    assert_eq!(c, 1, "C failed: {}", reason());
    assert!(r.is_ok(), "Rust failed: {r:?}");
}

#[test]
fn float_lab_matches_c() {
    let _g = C_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = Harness::new();
    let r = check_float_lab_transforms(&mut h);
    let c = unsafe { cl_float_lab() };
    assert_eq!(c, 1, "C failed: {}", reason());
    assert!(r.is_ok(), "Rust failed: {r:?}");
}

#[test]
fn encoded_lab_matches_c() {
    let _g = C_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = Harness::new();
    let r = check_encoded_lab_transforms(&mut h);
    let c = unsafe { cl_encoded_lab() };
    assert_eq!(c, 1, "C failed: {}", reason());
    assert!(r.is_ok(), "Rust failed: {r:?}");
}

#[test]
fn stored_identities_matches_c() {
    let _g = C_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = Harness::new();
    let r = check_stored_identities(&mut h);
    let c = unsafe { cl_stored_identities() };
    assert_eq!(c, 1, "C failed: {}", reason());
    assert!(r.is_ok(), "Rust failed: {r:?}");
}

/// `MaxDE` after `CheckSeveralLab` is identical on both sides for each Lab pair.
#[test]
fn several_lab_max_de_bit_exact() {
    let _g = C_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = lcms_core::Context::new();
    let rel = INTENT_RELATIVE_COLORIMETRIC;
    for (a_v4, b_v4) in [(true, true), (false, false), (true, false), (false, true)] {
        let mk = |v4: bool| if v4 { create_lab4_profile(&ctx, None) } else { create_lab2_profile(&ctx, None) }.unwrap();
        let (pa, pb) = (mk(a_v4), mk(b_v4));
        let x = Transform::new(&ctx, &pa, TYPE_Lab_DBL, Some(&pb), TYPE_Lab_DBL, rel, 0).unwrap();
        let mut rust_de = 0.0;
        let r = check_several_lab(&x, &mut rust_de);
        unsafe {
            let mkc = |v4: bool| if v4 { cmsCreateLab4Profile(core::ptr::null()) } else { cmsCreateLab2Profile(core::ptr::null()) };
            let (ca, cb) = (mkc(a_v4), mkc(b_v4));
            let cx = cmsCreateTransform(ca, TYPE_Lab_DBL.0, cb, TYPE_Lab_DBL.0, rel, 0);
            let c = cl_several_lab(cx);
            let c_de = cl_max_de();
            cmsDeleteTransform(cx);
            cmsCloseProfile(ca);
            cmsCloseProfile(cb);
            assert_eq!(c == 1, r.is_ok(), "verdict {a_v4}/{b_v4}: C {c} ({}), Rust {r:?}", reason());
            assert_eq!(rust_de.to_bits(), c_de.to_bits(), "MaxDE {a_v4}/{b_v4}: rust {rust_de} C {c_de}");
        }
    }
}
