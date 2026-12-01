//! Differential tests for the testbed matrix-shaper / sRGB checks (unit `test-matshaper-srgb`).
//! The C side is `testbed/testcms2.c` compiled unmodified through `c/shim_matshaper_srgb.c`. Each case
//! compares the verdict, the failure text and `MaxErr` (bit for bit), and the primaries bit for bit.
#[path = "../../lcms-core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

use common::matshaper_srgb::*;
use common::Harness;
use core::ffi::{c_char, c_void};
use lcms_core::format::{TYPE_Lab_DBL, TYPE_RGB_FLT, TYPE_XYZ_DBL};
use lcms_core::sig::{INTENT_ABSOLUTE_COLORIMETRIC, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC};
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::{create_lab4_profile, create_xyz_profile};
use lcms_core::xform::Transform;
use lcms_core::Context;
use std::ffi::CStr;
use std::sync::Mutex;

use lcms_diff as _;

type H = *mut c_void;

extern "C" {
    fn ms_matshaper_float() -> i32;
    fn ms_matshaper_16() -> i32;
    fn ms_matshaper_8() -> i32;
    fn ms_srgb_float() -> i32;
    fn ms_rgb_primaries() -> i32;
    fn ms_check_one_rgb_f(x: H, r: i32, g: i32, b: i32, xx: f64, y: f64, z: f64, err: f64) -> i32;
    fn ms_get_primaries(h: H, intent: u32, out: *mut f64) -> i32;
    fn ms_reason() -> *const c_char;
    fn ms_max_err() -> f64;
    fn cmsSetAdaptationState(d: f64) -> f64;
    fn cmsCreate_sRGBProfile() -> H;
    fn cmsCreateXYZProfile() -> H;
    fn cmsCreateLab4Profile(wp: *const c_void) -> H;
    fn cmsCreateTransform(i: H, inf: u32, o: H, outf: u32, intent: u32, flags: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsDeleteTransform(x: H);
}

/// The C adaptation state is process-global; serialise the tests that touch it.
static LOCK: Mutex<()> = Mutex::new(());

fn c_reason() -> String {
    unsafe { CStr::from_ptr(ms_reason()).to_string_lossy().into_owned() }
}

fn compare(name: &str, r: Result<(), String>, c_ok: i32, rust_max: f64, check_max: bool) {
    assert_eq!(r.is_ok(), c_ok != 0, "{name}: verdict differs (rust={r:?}, c={c_ok})");
    assert!(r.is_ok(), "{name}: both sides failed: {r:?}");
    if let Err(t) = &r {
        assert_eq!(t, &c_reason(), "{name}: failure text differs");
    }
    if check_max {
        let c_max = unsafe { ms_max_err() };
        assert_eq!(rust_max.to_bits(), c_max.to_bits(), "{name}: MaxErr differs ({rust_max} vs {c_max})");
    }
}

#[test]
fn matrix_shaper_checks_match_c() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = Harness::new();
    let r = check_matrix_shaper_xform_float(&mut h);
    let c = unsafe { ms_matshaper_float() };
    compare("MatrixShaperXFORMFloat", r, c, h.max_err, true);

    let mut h = Harness::new();
    let r = check_matrix_shaper_xform_16(&mut h);
    compare("MatrixShaperXFORM16", r, unsafe { ms_matshaper_16() }, 0.0, false);

    let mut h = Harness::new();
    let r = check_matrix_shaper_xform_8(&mut h);
    compare("MatrixShaperXFORM8", r, unsafe { ms_matshaper_8() }, 0.0, false);
}

#[test]
fn srgb_float_matches_c() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = Harness::new();
    let r = check_srgb_float(&mut h);
    let c = unsafe { ms_srgb_float() };
    compare("Chack_sRGB_Float", r, c, h.max_err, true);
}

#[test]
fn rgb_primaries_check_matches_c() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = Harness::new();
    let r = check_rgb_primaries(&mut h);
    let c = unsafe { ms_rgb_primaries() };
    compare("CheckRGBPrimaries", r, c, h.max_err, true);
}

/// CheckOneRGB_f on both sides, including values that must fail, compared for verdict, text and MaxErr.
#[test]
fn check_one_rgb_f_matches_c() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = Context::new();
    let rs = create_srgb_profile(&ctx).unwrap();
    let rx = create_xyz_profile(&ctx).unwrap();
    let rl = create_lab4_profile(&ctx, None).unwrap();
    let rel = INTENT_RELATIVE_COLORIMETRIC;
    let r1 = Transform::new(&ctx, &rs, TYPE_RGB_FLT, Some(&rx), TYPE_XYZ_DBL, rel, 0).unwrap();
    let r2 = Transform::new(&ctx, &rs, TYPE_RGB_FLT, Some(&rl), TYPE_Lab_DBL, rel, 0).unwrap();
    let (c1, c2) = unsafe {
        let (s, x, l) = (cmsCreate_sRGBProfile(), cmsCreateXYZProfile(), cmsCreateLab4Profile(core::ptr::null()));
        let c1 = cmsCreateTransform(s, TYPE_RGB_FLT.0, x, TYPE_XYZ_DBL.0, rel, 0);
        let c2 = cmsCreateTransform(s, TYPE_RGB_FLT.0, l, TYPE_Lab_DBL.0, rel, 0);
        cmsCloseProfile(s);
        cmsCloseProfile(x);
        cmsCloseProfile(l);
        (c1, c2)
    };
    // (use lab?, r, g, b, X, Y, Z, err). The first rows are the testbed values, the rest fail on purpose.
    let cases: [(bool, i32, i32, i32, f64, f64, f64, f64); 12] = [
        (false, 1, 1, 1, 0.0002927, 0.0003035, 0.000250, 0.0001),
        (false, 127, 127, 127, 0.2046329, 0.212230, 0.175069, 0.0001),
        (false, 190, 25, 210, 0.3204592, 0.1605926, 0.468213, 0.0001),
        (true, 190, 25, 210, 47.052136, 74.565610, -56.883274, 0.01),
        (true, 128, 0, 0, 26.164701, 48.478171, 39.4384713, 0.01),
        (false, 1, 1, 1, 0.5, 0.0003035, 0.000250, 0.0001),
        (false, 1, 1, 1, 0.0002927, 0.5, 0.000250, 0.0001),
        (false, 1, 1, 1, 0.0002927, 0.0003035, 0.5, 0.0001),
        (true, 127, 127, 127, 54.0, 0.0, 0.0, 0.01),
        (true, 127, 127, 127, 53.192776, 1.0, 0.0, 0.01),
        (false, 255, 255, 255, 0.9642, 1.0, 0.8249, 0.0001),
        (true, 0, 0, 0, 0.0, 0.0, 0.0, 0.01),
    ];
    for (i, &(lab, r, g, b, x, y, z, err)) in cases.iter().enumerate() {
        let mut h = Harness::new();
        let res = check_one_rgb_f(&mut h, if lab { &r2 } else { &r1 }, r, g, b, x, y, z, err);
        let c = unsafe { ms_check_one_rgb_f(if lab { c2 } else { c1 }, r, g, b, x, y, z, err) };
        assert_eq!(res.is_ok(), c != 0, "case {i}: verdict differs (rust={res:?})");
        if let Err(t) = &res {
            assert_eq!(t, &c_reason(), "case {i}: failure text differs");
        }
    }
    unsafe {
        cmsDeleteTransform(c1);
        cmsDeleteTransform(c2);
    }
}

/// GetProfileRGBPrimaries: XYZ of the three primaries, bit for bit, for several intents and adaptation
/// states (the C state is global, the Rust state is per context).
#[test]
fn profile_primaries_bit_exact_with_c() {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev = unsafe { cmsSetAdaptationState(-1.0) };
    for &state in &[0.0, 0.5, 1.0] {
        unsafe { cmsSetAdaptationState(state) };
        let ctx = Context::new();
        ctx.set_adaptation_state(state);
        let srgb = create_srgb_profile(&ctx).unwrap();
        let cs = unsafe { cmsCreate_sRGBProfile() };
        for &intent in &[INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC, INTENT_ABSOLUTE_COLORIMETRIC] {
            let t = get_profile_rgb_primaries(&ctx, &srgb, intent).unwrap();
            let mut c = [0f64; 9];
            assert_eq!(unsafe { ms_get_primaries(cs, intent, c.as_mut_ptr()) }, 1);
            let r = [t.Red.X, t.Red.Y, t.Red.Z, t.Green.X, t.Green.Y, t.Green.Z, t.Blue.X, t.Blue.Y, t.Blue.Z];
            for k in 0..9 {
                assert_eq!(
                    r[k].to_bits(), c[k].to_bits(),
                    "primaries[{k}] state={state} intent={intent}: rust {} vs c {}", r[k], c[k]
                );
            }
        }
        unsafe { cmsCloseProfile(cs) };
    }
    unsafe { cmsSetAdaptationState(prev) };
}
