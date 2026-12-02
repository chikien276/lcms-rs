//! Differential tests for the error paths of the testbed (unit `test-error-paths`). C reference:
//! `cmsOpenProfileFromMemTHR` and `cmsCreateTransformTHR` (src/cmsio0.c, src/cmsxform.c), driven by the
//! bad inputs of `CheckBadProfiles` and `CheckBadTransforms` in `testbed/testcms2.c`.
//!
//! Validation parity only, not bit-exactness: the C side returns NULL where the Rust side returns `Err`.
//! Also covered: every prefix of a valid profile (open success must match), and random byte corruption of
//! the header and tag count (Rust must not panic, and must agree with C on open and on transform creation).
use core::ffi::c_void;
use std::path::PathBuf;

use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::sig::{INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC};
use lcms_core::types::DateTime;
use lcms_core::virt::rgb;
use lcms_core::xform::Transform;
use lcms_diff as _;
use proptest::prelude::*;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: H, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsCreateTransformTHR(ctx: H, i: H, inf: u32, o: H, outf: u32, intent: u32, flags: u32) -> H;
    fn cmsDeleteTransform(t: H);
    fn cmsCreate_sRGBProfile() -> H;
}

fn testbed(name: &str) -> Vec<u8> {
    let p: PathBuf = [env!("CARGO_MANIFEST_DIR"), "..", "littlecms", "testbed", name].iter().collect();
    std::fs::read(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()))
}

/// C open. Returns `None` for NULL (the C failure result).
fn c_open(b: &[u8]) -> Option<H> {
    // SAFETY: the buffer is valid for `b.len()` bytes for the duration of the call; the C side copies it.
    let h = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), b.as_ptr(), b.len() as u32) };
    if h.is_null() {
        None
    } else {
        Some(h)
    }
}

fn c_close(h: H) {
    // SAFETY: `h` came from a successful `c_open` / `cmsCreate_sRGBProfile` and is closed once.
    unsafe { cmsCloseProfile(h) };
}

/// C transform creation. Returns whether it succeeded, and frees it if it did.
fn c_transform_ok(i: H, inf: PixelFormat, o: H, outf: PixelFormat, intent: u32) -> bool {
    // SAFETY: the profile handles are live; the NULL context selects the C default context.
    let t = unsafe { cmsCreateTransformTHR(core::ptr::null_mut(), i, inf.0, o, outf.0, intent, 0) };
    if t.is_null() {
        false
    } else {
        // SAFETY: `t` was returned by cmsCreateTransformTHR and is deleted once.
        unsafe { cmsDeleteTransform(t) };
        true
    }
}

fn srgb_bytes() -> Vec<u8> {
    let ctx = Context::new();
    let ck = FixedClock(DateTime::default());
    let p = rgb::create_srgb_profile_with_clock(&ctx, &ck).unwrap();
    p.save_to_vec(&ck).unwrap()
}

/// Rust open, as the C open is compared: `true` for success.
fn rust_open_ok(ctx: &Context, b: &[u8]) -> bool {
    Profile::open_mem(ctx, b).is_ok()
}

// ---------------------------------------------------------------------------------------------
// CheckBadProfiles, in-memory variants: both sides must fail.

#[test]
fn bad_profile_buffers_fail_in_both() {
    let ctx = Context::new();
    let srgb = srgb_bytes();
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("NULL,3 (empty)", Vec::new()),
        ("\"123\",3", b"123".to_vec()),
        ("bad.icc", testbed("bad.icc")),
        ("toosmall.icc", testbed("toosmall.icc")),
        ("127-byte prefix", srgb[..127].to_vec()),
    ];
    for (name, bytes) in cases {
        let c = c_open(&bytes);
        assert!(c.is_none(), "{name}: C opened a bad profile");
        assert!(!rust_open_ok(&ctx, &bytes), "{name}: Rust opened a bad profile");
    }
}

// ---------------------------------------------------------------------------------------------
// Every prefix of a valid profile: open success must agree with C at every length.

#[test]
fn every_prefix_open_agrees_with_c() {
    let ctx = Context::new();
    let srgb = srgb_bytes();
    let t5 = testbed("test5.icc");
    for (name, full) in [("sRGB", &srgb), ("test5.icc", &t5)] {
        // The full image must open in both; then every shorter prefix must agree.
        let c = c_open(full).unwrap_or_else(|| panic!("{name}: C cannot open the full image"));
        c_close(c);
        assert!(rust_open_ok(&ctx, full), "{name}: Rust cannot open the full image");
        for n in 0..full.len() {
            let prefix = &full[..n];
            let c = c_open(prefix);
            let r = rust_open_ok(&ctx, prefix);
            assert_eq!(c.is_some(), r, "{name}: open of prefix length {n} differs (C ok = {})", c.is_some());
            if let Some(h) = c {
                c_close(h);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// CheckBadTransforms: each combination must fail in both, and the valid control must succeed in both.

#[test]
fn bad_transforms_fail_in_both() {
    let ctx = Context::new();
    let srgb_b = srgb_bytes();
    let cmyk_b = testbed("test1.icc");
    let srgb = Profile::open_mem(&ctx, &srgb_b).unwrap();
    let cmyk = Profile::open_mem(&ctx, &cmyk_b).unwrap();
    let cs = unsafe { cmsCreate_sRGBProfile() };
    let cc = c_open(&cmyk_b).expect("C opens test1.icc");

    // (name, Rust result is_err, C result ok)
    let rust_cases = [
        ("intent 12345", Transform::new(&ctx, &srgb, TYPE_RGB_8, Some(&srgb), TYPE_RGB_8, 12345, 0).is_err()),
        (
            "CMYK_8 input on RGB",
            Transform::new(&ctx, &srgb, TYPE_CMYK_8, Some(&srgb), TYPE_RGB_8, INTENT_PERCEPTUAL, 0).is_err(),
        ),
        (
            "CMYK_8 output on RGB",
            Transform::new(
                &ctx,
                &srgb,
                TYPE_RGB_8,
                Some(&srgb),
                TYPE_CMYK_8,
                INTENT_RELATIVE_COLORIMETRIC,
                0,
            )
            .is_err(),
        ),
        (
            "one profile, Lab_8 out",
            Transform::new(&ctx, &srgb, TYPE_RGB_8, None, TYPE_Lab_8, INTENT_RELATIVE_COLORIMETRIC, 0)
                .is_err(),
        ),
        (
            "BGR_8 from CMYK",
            Transform::new(&ctx, &cmyk, TYPE_BGR_8, Some(&srgb), TYPE_BGR_8, INTENT_PERCEPTUAL, 0).is_err(),
        ),
    ];
    let c_cases = [
        c_transform_ok(cs, TYPE_RGB_8, cs, TYPE_RGB_8, 12345),
        c_transform_ok(cs, TYPE_CMYK_8, cs, TYPE_RGB_8, INTENT_PERCEPTUAL),
        c_transform_ok(cs, TYPE_RGB_8, cs, TYPE_CMYK_8, INTENT_RELATIVE_COLORIMETRIC),
        c_transform_ok(cs, TYPE_RGB_8, core::ptr::null_mut(), TYPE_Lab_8, INTENT_RELATIVE_COLORIMETRIC),
        c_transform_ok(cc, TYPE_BGR_8, cs, TYPE_BGR_8, INTENT_PERCEPTUAL),
    ];
    for ((name, rust_err), c_ok) in rust_cases.iter().zip(c_cases.iter()) {
        assert!(*rust_err, "{name}: Rust created a transform");
        assert!(!*c_ok, "{name}: C created a transform");
    }

    // Control: valid transform succeeds on both sides.
    let rust_ok =
        Transform::new(&ctx, &srgb, TYPE_RGB_8, Some(&srgb), TYPE_RGB_8, INTENT_RELATIVE_COLORIMETRIC, 0)
            .is_ok();
    assert!(rust_ok, "control: Rust failed a valid transform");
    assert!(
        c_transform_ok(cs, TYPE_RGB_8, cs, TYPE_RGB_8, INTENT_RELATIVE_COLORIMETRIC),
        "control: C failed"
    );

    c_close(cs);
    c_close(cc);
}

// ---------------------------------------------------------------------------------------------
// Random corruption of the header and tag count. Rust must not panic; open and transform creation must agree
// with C. A corrupted image may open in both, or fail in both.

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn corrupted_header_agrees_with_c(
        flips in prop::collection::vec((0usize..132, any::<u8>()), 1..4),
    ) {
        let ctx = Context::new();
        let good = srgb_bytes();
        let mut img = good.clone();
        for (pos, v) in &flips {
            img[*pos] = *v;
        }

        let c = c_open(&img);
        let r = Profile::open_mem(&ctx, &img);
        prop_assert_eq!(c.is_some(), r.is_ok(), "open differs for flips {:?}", flips);

        if let (Some(ch), Ok(rp)) = (c, r) {
            // The output side is the same valid sRGB image on both sides.
            let cs = c_open(&good).expect("C opens the good sRGB image");
            let rs = Profile::open_mem(&ctx, &good).unwrap();
            // Relative colorimetric avoids the black point detection path (STUB(bp-detect)).
            let c_ok = c_transform_ok(ch, TYPE_RGB_8, cs, TYPE_RGB_8, INTENT_RELATIVE_COLORIMETRIC);
            let r_ok = Transform::new(&ctx, &rp, TYPE_RGB_8, Some(&rs), TYPE_RGB_8, INTENT_RELATIVE_COLORIMETRIC, 0).is_ok();
            prop_assert_eq!(c_ok, r_ok, "transform differs for flips {:?}", flips);
            c_close(cs);
            c_close(ch);
        }
    }
}
