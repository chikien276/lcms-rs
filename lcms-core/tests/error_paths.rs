//! Testbed port, error paths (unit `test-error-paths`). C: `testbed/testcms2.c`, `CheckBadProfiles`,
//! `CheckErrReportingOnBadProfiles`, `CheckBadTransforms`, `CheckErrReportingOnBadTransforms`
//! (and `ErrorReportingFunction`). Spec: `port/analysis/testcms2-b.md` section 2.
//!
//! Errors are values in Rust, so every bad input must come back as `Err`. The C log handler and its
//! error count (`SimultaneousErrors == 9`) are not reproduced: the spec says to assert on `Err` only.
//! Errors the library logs on the way to the `Err` are drained from the sink, because they are the
//! behaviour under test.
//!
//! File-name cases (missing file, `""`, `".."`, access mode `"@"`) need the disk and are in
//! `lcms-std/tests/error_paths.rs`. The C NULL-profile transform cases are not representable here:
//! `Transform::new` takes `&Profile`, so a NULL profile cannot be passed (dropped by the type system).
mod common;

use common::*;
use lcms_core::format::*;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::sig::{INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC};
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::xform::Transform;

/// Records the outcome of an open that must fail. Drains the sink: the logged error is expected.
fn expect_open_err(h: &Harness, what: &str, r: lcms_core::Result<Profile>) -> TestResult {
    h.sink.take();
    match r {
        Ok(_) => Err(format!("{what}: opened, but an error was expected")),
        Err(_) => Ok(()),
    }
}

/// Records the outcome of a transform creation that must fail. Drains the sink.
fn expect_transform_err(h: &Harness, what: &str, r: lcms_core::Result<Transform>) -> TestResult {
    h.sink.take();
    match r {
        Ok(_) => Err(format!("{what}: transform created, but an error was expected")),
        Err(_) => Ok(()),
    }
}

// ---------------------------------------------------------------------------------------------
// CheckBadProfiles (in-memory variants). C NULL pointer with size 3 is an empty slice here.

#[test]
fn bad_profiles_in_memory_fail() {
    check("Bad profiles (memory)", |h| {
        h.sub_test("empty buffer (C: NULL, 3)");
        let r = Profile::open_mem(&h.ctx, &[]);
        expect_open_err(h, "empty buffer", r)?;

        h.sub_test("three bytes (C: \"123\", 3)");
        let r = Profile::open_mem(&h.ctx, b"123");
        expect_open_err(h, "three bytes", r)?;

        h.sub_test("bad.icc");
        let r = Profile::open_mem(&h.ctx, fixture("bad.icc"));
        expect_open_err(h, "bad.icc", r)?;

        h.sub_test("toosmall.icc");
        let r = Profile::open_mem(&h.ctx, fixture("toosmall.icc"));
        expect_open_err(h, "toosmall.icc", r)?;

        h.sub_test("header-sized prefix of a valid profile");
        let srgb = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
        let saved = srgb.save_to_vec(&FixedClock(Default::default())).map_err(|e| e.to_string())?;
        let r = Profile::open_mem(&h.ctx, &saved[..127]);
        expect_open_err(h, "127-byte prefix", r)?;

        Ok(())
    });
}

// ---------------------------------------------------------------------------------------------
// CheckBadTransforms. Each case is a combination the library must refuse.

#[test]
fn bad_transforms_fail() {
    check("Bad transforms", |h| {
        let srgb = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
        let cmyk = Profile::open_mem(&h.ctx, fixture("test1.icc")).map_err(|e| e.to_string())?;

        h.sub_test("unknown intent 12345");
        let r = Transform::new(&h.ctx, &srgb, TYPE_RGB_8, Some(&srgb), TYPE_RGB_8, 12345, 0);
        expect_transform_err(h, "intent 12345", r)?;

        h.sub_test("CMYK_8 input on an RGB profile");
        let r = Transform::new(&h.ctx, &srgb, TYPE_CMYK_8, Some(&srgb), TYPE_RGB_8, INTENT_PERCEPTUAL, 0);
        expect_transform_err(h, "CMYK input on RGB", r)?;

        h.sub_test("CMYK_8 output on an RGB profile");
        let r = Transform::new(
            &h.ctx,
            &srgb,
            TYPE_RGB_8,
            Some(&srgb),
            TYPE_CMYK_8,
            INTENT_RELATIVE_COLORIMETRIC,
            0,
        );
        expect_transform_err(h, "CMYK output on RGB", r)?;

        h.sub_test("one-profile form with Lab_8 output (sRGB outputs XYZ)");
        let r = Transform::new(&h.ctx, &srgb, TYPE_RGB_8, None, TYPE_Lab_8, INTENT_RELATIVE_COLORIMETRIC, 0);
        expect_transform_err(h, "sRGB to Lab_8", r)?;

        h.sub_test("BGR_8 input from a CMYK profile (test1.icc)");
        let r = Transform::new(&h.ctx, &cmyk, TYPE_BGR_8, Some(&srgb), TYPE_BGR_8, INTENT_PERCEPTUAL, 0);
        expect_transform_err(h, "BGR_8 from CMYK", r)?;

        h.sub_test("empty profile list");
        let r = Transform::new_multiprofile(&h.ctx, &[], TYPE_RGB_8, TYPE_RGB_8, INTENT_PERCEPTUAL, 0);
        expect_transform_err(h, "no profiles", r)?;

        Ok(())
    });
}

/// Control for the cases above: the same call with valid arguments must succeed, so the error checks
/// are not passing for an unrelated reason. Relative colorimetric is used because the perceptual path
/// reaches black point detection (STUB(bp-detect)).
#[test]
fn valid_transform_control_succeeds() {
    check("Valid transform control", |h| {
        let srgb = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
        h.sub_test("sRGB RGB_8 to sRGB RGB_8, relative colorimetric");
        Transform::new(&h.ctx, &srgb, TYPE_RGB_8, Some(&srgb), TYPE_RGB_8, INTENT_RELATIVE_COLORIMETRIC, 0)
            .map_err(|e| e.to_string())?;
        Ok(())
    });
}
