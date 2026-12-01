//! Testbed transform sweeps (unit `test-xform-helpers`). C: `testbed/testcms2.c` lines 5890-6080, the
//! `Check*` / `Compare*` helpers. Rust side: `common/xform_helpers.rs`. Bit-exact differential
//! comparison against the C helpers lives in `lcms-diff/tests/testbed_xform_helpers.rs`.
mod common;

use common::xform_helpers::*;
use common::*;
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::sig::{INTENT_ABSOLUTE_COLORIMETRIC, INTENT_RELATIVE_COLORIMETRIC};
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::create_gray_profile;
use lcms_core::xform::Transform;

/// sRGB -> sRGB with the given pixel formats. An identity transform for the sweeps.
fn srgb_identity(h: &Harness, fmt: PixelFormat, intent: u32) -> Result<Transform, String> {
    let srgb = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
    Transform::new(&h.ctx, &srgb, fmt, Some(&srgb), fmt, intent, 0).map_err(|e| e.to_string())
}

/// sRGB -> gray (gamma 2.2) with the given formats. Not an identity, so the sweeps must fail.
fn srgb_to_gray(h: &Harness, in_fmt: PixelFormat, out_fmt: PixelFormat) -> Result<Transform, String> {
    let srgb = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
    let gamma = ToneCurve::build_gamma(&h.ctx, 2.2).map_err(|e| e.to_string())?;
    let gray = create_gray_profile(&h.ctx, None, Some(&gamma)).map_err(|e| e.to_string())?;
    Transform::new(&h.ctx, &srgb, in_fmt, Some(&gray), out_fmt, INTENT_RELATIVE_COLORIMETRIC, 0)
        .map_err(|e| e.to_string())
}

#[test]
fn check_8bit_linear_passes_for_srgb_identity() {
    check("Check8linearXFORM (sRGB 8-bit identity)", |h| {
        let x = srgb_identity(h, TYPE_RGB_8, INTENT_RELATIVE_COLORIMETRIC)?;
        check_8bit_linear(&x, 3)
    });
}

#[test]
fn check_16bit_linear_passes_for_srgb_identity() {
    check("Check16linearXFORM (sRGB 16-bit identity)", |h| {
        let x = srgb_identity(h, TYPE_RGB_16, INTENT_RELATIVE_COLORIMETRIC)?;
        check_16bit_linear(&x, 3)
    });
}

#[test]
fn check_float_linear_passes_for_srgb_identity() {
    check("CheckFloatlinearXFORM (sRGB float identity)", |h| {
        let x = srgb_identity(h, TYPE_RGB_FLT, INTENT_RELATIVE_COLORIMETRIC)?;
        check_float_linear(h, &x, 3)
    });
}

#[test]
fn compare_identity_transforms_pass() {
    check("Compare8/16/float (two sRGB identities)", |h| {
        let a = srgb_identity(h, TYPE_RGB_8, INTENT_RELATIVE_COLORIMETRIC)?;
        let b = srgb_identity(h, TYPE_RGB_8, INTENT_ABSOLUTE_COLORIMETRIC)?;
        compare_8bit(&a, &b, 3)?;

        let a = srgb_identity(h, TYPE_RGB_16, INTENT_RELATIVE_COLORIMETRIC)?;
        let b = srgb_identity(h, TYPE_RGB_16, INTENT_ABSOLUTE_COLORIMETRIC)?;
        compare_16bit(&a, &b, 3)?;

        let a = srgb_identity(h, TYPE_RGB_FLT, INTENT_RELATIVE_COLORIMETRIC)?;
        let b = srgb_identity(h, TYPE_RGB_FLT, INTENT_ABSOLUTE_COLORIMETRIC)?;
        compare_float(h, &a, &b, 3)
    });
}

#[test]
fn check_8bit_linear_fails_for_gray_output() {
    let h = Harness::new();
    let x = srgb_to_gray(&h, TYPE_RGB_8, TYPE_GRAY_8).unwrap();
    let r = check_8bit_linear(&x, 1);
    let msg = r.expect_err("sRGB -> gray is not an identity");
    assert!(msg.starts_with("Differences too big ("), "{msg}");
}

#[test]
fn compare_identity_against_gray_fails() {
    let h = Harness::new();
    let a = srgb_identity(&h, TYPE_RGB_8, INTENT_RELATIVE_COLORIMETRIC).unwrap();
    let b = srgb_to_gray(&h, TYPE_RGB_8, TYPE_GRAY_8).unwrap();
    let msg = compare_8bit(&a, &b, 1).expect_err("identity and gray must differ");
    assert!(msg.starts_with("Differences too big ("), "{msg}");
}

#[test]
fn check_float_linear_fails_with_is_good_message() {
    let mut h = Harness::new();
    let x = srgb_to_gray(&h, TYPE_RGB_FLT, TYPE_GRAY_FLT).unwrap();
    let msg = check_float_linear(&mut h, &x, 1).expect_err("sRGB -> gray is not an identity");
    assert!(msg.starts_with("(linear xform cmsFloat32Number): Must be "), "{msg}");
    assert!(h.max_err > FIXED_PRECISION_15_16, "the failing error is recorded in max_err");
}
