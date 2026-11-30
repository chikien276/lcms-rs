//! Differential tests: static SetTextTags / SetSeqDescTag / IsPCS (through c/shim_virt.c) and the simple virtual
//! profile creators (cmsCreateGrayProfileTHR, cmsCreateLinearizationDeviceLinkTHR, cmsCreateLab2ProfileTHR,
//! cmsCreateLab4ProfileTHR, cmsCreateXYZProfileTHR, cmsCreateNULLProfileTHR) against the Rust port.
//! Unit: virt-common-simple.
//!
//! Profile bytes are compared with the creation date (header bytes 24..36) zeroed, as in virt-rgb-srgb.
use core::ffi::{c_char, c_void};
use std::ffi::CString;

use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::sig::ColorSpaceSig;
use lcms_core::types::{CieXyY, DateTime};
use lcms_core::virt::common::{is_pcs, set_seq_desc_tag, set_text_tags};
use lcms_core::virt::simple::*;
use lcms_diff::ffi::*;
use proptest::prelude::*;

type H = *mut c_void;

extern "C" {
    fn cmsCreateGrayProfileTHR(ctx: *mut c_void, wp: *const f64, tf: *const c_void) -> H;
    fn cmsCreateLinearizationDeviceLinkTHR(ctx: *mut c_void, cs: u32, tfs: *const *mut c_void) -> H;
    fn cmsCreateLab2ProfileTHR(ctx: *mut c_void, wp: *const f64) -> H;
    fn cmsCreateLab4ProfileTHR(ctx: *mut c_void, wp: *const f64) -> H;
    fn cmsCreateXYZProfileTHR(ctx: *mut c_void) -> H;
    fn cmsCreateNULLProfileTHR(ctx: *mut c_void) -> H;
    fn cmsSetProfileVersion(h: H, v: f64);
    fn cmsBuildTabulatedToneCurve16(ctx: *mut c_void, n: u32, v: *const u16) -> *mut c_void;
    fn ref_SetTextTags(h: H, ascii: *const c_char) -> i32;
    fn ref_SetSeqDescTag(h: H, model: *const c_char) -> i32;
    fn ref_IsPCS(cs: u32) -> i32;
}

fn norm(mut v: Vec<u8>) -> Vec<u8> {
    v[24..36].fill(0);
    v
}

fn rs_bytes(p: &Profile) -> Vec<u8> {
    norm(p.save_to_vec(&FixedClock(DateTime::default())).unwrap())
}

fn xy(x: f64, y: f64) -> CieXyY {
    CieXyY { x, y, Y: 1.0 }
}

fn wp_arr(w: &CieXyY) -> [f64; 3] {
    [w.x, w.y, w.Y]
}

fn d65() -> CieXyY {
    xy(0.3127, 0.3290)
}

fn d50() -> CieXyY {
    xy(0.3457, 0.3585)
}

fn d55() -> CieXyY {
    xy(0.3324, 0.3474)
}

fn wp_cases() -> Vec<Option<CieXyY>> {
    vec![None, Some(d65()), Some(d50()), Some(d55()), Some(xy(0.25, 0.4))]
}

/// Curve kinds shared by the C and Rust sides: 0 = gamma (1.0 + 0.5 i), 1 = tabulated 64 entries.
fn make_c_curves(n: usize, kind: u8) -> Vec<*mut c_void> {
    (0..n)
        .map(|i| match kind {
            0 => unsafe { cmsBuildGamma(std::ptr::null_mut(), 1.0 + 0.5 * i as f64) },
            _ => {
                let t: Vec<u16> = (0..64).map(|k| (k * 1000 + i as u16 * 7) as u16).collect();
                unsafe { cmsBuildTabulatedToneCurve16(std::ptr::null_mut(), 64, t.as_ptr()) }
            }
        })
        .collect()
}

fn make_rs_curves(ctx: &Context, n: usize, kind: u8) -> Vec<ToneCurve> {
    (0..n)
        .map(|i| match kind {
            0 => ToneCurve::build_gamma(ctx, 1.0 + 0.5 * i as f64).unwrap(),
            _ => {
                let t: Vec<u16> = (0..64).map(|k| (k * 1000 + i as u16 * 7) as u16).collect();
                ToneCurve::build_tabulated16(ctx, &t).unwrap()
            }
        })
        .collect()
}

fn free_c(curves: Vec<*mut c_void>) {
    for c in curves {
        unsafe { cmsFreeToneCurve(c) };
    }
}

// ---- IsPCS -----------------------------------------------------------------------------------------

#[test]
fn is_pcs_matches_c_exhaustive_u16_and_extremes() {
    for v in 0..=0xFFFFu32 {
        let c = unsafe { ref_IsPCS(v) } != 0;
        assert_eq!(is_pcs(ColorSpaceSig(v)), c, "IsPCS({v:#x})");
    }
    for v in [0x58595A20u32, 0x4C616220, 0x52474220, u32::MAX, 0x4C616221, 0x58595A21] {
        let c = unsafe { ref_IsPCS(v) } != 0;
        assert_eq!(is_pcs(ColorSpaceSig(v)), c, "IsPCS({v:#x})");
    }
}

// ---- SetTextTags / SetSeqDescTag -------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn text_tags_bytes_identical(desc in "[ -~]{0,60}", v in prop::sample::select(vec![2.1f64, 4.0, 4.4])) {
        let ctx = Context::default();
        let c_desc = CString::new(desc.clone()).unwrap();
        let h = unsafe { cmsCreateProfilePlaceholder(std::ptr::null_mut()) };
        unsafe { cmsSetProfileVersion(h, v) };
        assert_ne!(unsafe { ref_SetTextTags(h, c_desc.as_ptr()) }, 0);
        let cb = norm(save_profile_to_vec(h));
        unsafe { cmsCloseProfile(h) };

        let mut p = Profile::placeholder(&ctx);
        p.set_version(v);
        set_text_tags(&mut p, &desc).unwrap();
        prop_assert_eq!(cb, rs_bytes(&p));
    }

    #[test]
    fn seq_desc_bytes_identical(model in "[ -~]{0,40}", v in prop::sample::select(vec![2.1f64, 3.4, 4.0, 4.4])) {
        let ctx = Context::default();
        let c_model = CString::new(model.clone()).unwrap();
        let h = unsafe { cmsCreateProfilePlaceholder(std::ptr::null_mut()) };
        unsafe { cmsSetProfileVersion(h, v) };
        assert_ne!(unsafe { ref_SetSeqDescTag(h, c_model.as_ptr()) }, 0);
        let cb = norm(save_profile_to_vec(h));
        unsafe { cmsCloseProfile(h) };

        let mut p = Profile::placeholder(&ctx);
        p.set_version(v);
        set_seq_desc_tag(&mut p, &model).unwrap();
        prop_assert_eq!(cb, rs_bytes(&p));
    }
}

#[test]
fn text_tags_empty_and_long_descriptions() {
    let ctx = Context::default();
    for desc in ["", "a", "RGB built-in", "Lab identity built-in"] {
        let c_desc = CString::new(desc).unwrap();
        let h = unsafe { cmsCreateProfilePlaceholder(std::ptr::null_mut()) };
        assert_ne!(unsafe { ref_SetTextTags(h, c_desc.as_ptr()) }, 0);
        let cb = norm(save_profile_to_vec(h));
        unsafe { cmsCloseProfile(h) };
        let mut p = Profile::placeholder(&ctx);
        set_text_tags(&mut p, desc).unwrap();
        assert_eq!(cb, rs_bytes(&p), "desc {desc:?}");
    }
}

// ---- Creators ----------------------------------------------------------------------------------------

#[test]
fn gray_profiles_bytes_identical() {
    let ctx = Context::default();
    for wp in wp_cases() {
        for tf_kind in [None, Some(0u8), Some(1u8)] {
            let c_tf: Vec<*mut c_void> = tf_kind.map_or(vec![], |k| make_c_curves(1, k));
            let wp_f = wp.map(|w| wp_arr(&w));
            let h = unsafe {
                cmsCreateGrayProfileTHR(
                    std::ptr::null_mut(),
                    wp_f.as_ref().map_or(std::ptr::null(), |a| a.as_ptr()),
                    c_tf.first().map_or(std::ptr::null(), |&c| c as *const c_void),
                )
            };
            let rs_tf: Vec<ToneCurve> = tf_kind.map_or(vec![], |k| make_rs_curves(&ctx, 1, k));
            let r = create_gray_profile(&ctx, wp.as_ref(), rs_tf.first());
            assert!(!h.is_null(), "C gray creation failed");
            let cb = norm(save_profile_to_vec(h));
            unsafe { cmsCloseProfile(h) };
            assert_eq!(cb, rs_bytes(&r.expect("Rust gray creation failed")));
            free_c(c_tf);
        }
    }
}

#[test]
fn linearization_bytes_identical() {
    let ctx = Context::default();
    // (colour space, channels): the channel count is what cmsChannelsOfColorSpace returns.
    let spaces = [
        (ColorSpaceSig::GRAY, 1usize),
        (ColorSpaceSig::MCH2, 2),
        (ColorSpaceSig::RGB, 3),
        (ColorSpaceSig::LAB, 3),
        (ColorSpaceSig::XYZ, 3),
        (ColorSpaceSig::CMYK, 4),
        (ColorSpaceSig::MCH5, 5),
        (ColorSpaceSig::MCHF, 15),
    ];
    for (cs, n) in spaces {
        for kind in [0u8, 1u8] {
            let c_curves = make_c_curves(n, kind);
            let h = unsafe { cmsCreateLinearizationDeviceLinkTHR(std::ptr::null_mut(), cs.0, c_curves.as_ptr()) };
            let rs_curves = make_rs_curves(&ctx, n, kind);
            let r = create_linearization_device_link(&ctx, cs, &rs_curves);
            assert!(!h.is_null(), "C linearization failed for {:#x}", cs.0);
            let cb = norm(save_profile_to_vec(h));
            unsafe { cmsCloseProfile(h) };
            assert_eq!(cb, rs_bytes(&r.expect("Rust linearization failed")), "cs {:#x} kind {kind}", cs.0);
            free_c(c_curves);
        }
    }
}

#[test]
fn linearization_unknown_space_fails_on_both_sides() {
    let ctx = Context::default();
    for cs in [0u32, 0x12345678] {
        let c_curves = make_c_curves(1, 0);
        let h = unsafe { cmsCreateLinearizationDeviceLinkTHR(std::ptr::null_mut(), cs, c_curves.as_ptr()) };
        let rs_curves = make_rs_curves(&ctx, 1, 0);
        let r = create_linearization_device_link(&ctx, ColorSpaceSig(cs), &rs_curves);
        assert!(h.is_null(), "C must reject color space {cs:#x}");
        assert!(r.is_err(), "Rust must reject color space {cs:#x}");
        free_c(c_curves);
    }
}

#[test]
fn lab2_and_lab4_bytes_identical() {
    let ctx = Context::default();
    for wp in wp_cases() {
        let wp_f = wp.map(|w| wp_arr(&w));
        let wp_ptr = wp_f.as_ref().map_or(std::ptr::null(), |a| a.as_ptr());

        let h2 = unsafe { cmsCreateLab2ProfileTHR(std::ptr::null_mut(), wp_ptr) };
        let r2 = create_lab2_profile(&ctx, wp.as_ref());
        assert!(!h2.is_null());
        let cb2 = norm(save_profile_to_vec(h2));
        unsafe { cmsCloseProfile(h2) };
        assert_eq!(cb2, rs_bytes(&r2.unwrap()), "lab2 wp {wp:?}");

        let h4 = unsafe { cmsCreateLab4ProfileTHR(std::ptr::null_mut(), wp_ptr) };
        let r4 = create_lab4_profile(&ctx, wp.as_ref());
        assert!(!h4.is_null());
        let cb4 = norm(save_profile_to_vec(h4));
        unsafe { cmsCloseProfile(h4) };
        assert_eq!(cb4, rs_bytes(&r4.unwrap()), "lab4 wp {wp:?}");
    }
}

#[test]
fn xyz_profile_bytes_identical() {
    let ctx = Context::default();
    let h = unsafe { cmsCreateXYZProfileTHR(std::ptr::null_mut()) };
    assert!(!h.is_null());
    let cb = norm(save_profile_to_vec(h));
    unsafe { cmsCloseProfile(h) };
    assert_eq!(cb, rs_bytes(&create_xyz_profile(&ctx).unwrap()));
}

#[test]
fn null_profile_bytes_identical() {
    let ctx = Context::default();
    let h = unsafe { cmsCreateNULLProfileTHR(std::ptr::null_mut()) };
    assert!(!h.is_null());
    let cb = norm(save_profile_to_vec(h));
    unsafe { cmsCloseProfile(h) };
    assert_eq!(cb, rs_bytes(&create_null_profile(&ctx).unwrap()));
}

#[test]
fn zero_tables_match_c_for_null_profile() {
    // The NULL profile's BToA0 curves are two-entry zero tables. Their serialized bytes must match C.
    let zero = [0u16, 0];
    let c = unsafe { cmsBuildTabulatedToneCurve16(std::ptr::null_mut(), 2, zero.as_ptr()) };
    let ctx = Context::default();
    let r = ToneCurve::build_tabulated16(&ctx, &zero).unwrap();
    for v in 0..=65535u16 {
        assert_eq!(r.eval16(v), unsafe { cmsEvalToneCurve16(c, v) }, "v={v}");
    }
    unsafe { cmsFreeToneCurve(c) };
}

// ---- Random white points and the clock variants ------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn random_white_point_creators_bytes_identical(x in 0.05f64..0.6, y in 0.05f64..0.6, gamma in 0.5f64..3.0) {
        let ctx = Context::default();
        let w = xy(x, y);
        let wp_f = wp_arr(&w);

        let g_c = unsafe { cmsBuildGamma(std::ptr::null_mut(), gamma) };
        let h = unsafe { cmsCreateGrayProfileTHR(std::ptr::null_mut(), wp_f.as_ptr(), g_c as *const c_void) };
        let cb = norm(save_profile_to_vec(h));
        unsafe { cmsCloseProfile(h) };
        let g_rs = ToneCurve::build_gamma(&ctx, gamma).unwrap();
        prop_assert_eq!(cb, rs_bytes(&create_gray_profile(&ctx, Some(&w), Some(&g_rs)).unwrap()));
        unsafe { cmsFreeToneCurve(g_c) };

        let h = unsafe { cmsCreateLab2ProfileTHR(std::ptr::null_mut(), wp_f.as_ptr()) };
        let cb = norm(save_profile_to_vec(h));
        unsafe { cmsCloseProfile(h) };
        prop_assert_eq!(cb, rs_bytes(&create_lab2_profile(&ctx, Some(&w)).unwrap()));

        let h = unsafe { cmsCreateLab4ProfileTHR(std::ptr::null_mut(), wp_f.as_ptr()) };
        let cb = norm(save_profile_to_vec(h));
        unsafe { cmsCloseProfile(h) };
        prop_assert_eq!(cb, rs_bytes(&create_lab4_profile(&ctx, Some(&w)).unwrap()));
    }
}

#[test]
fn clock_variants_match_c_with_fixed_time_unnormalized() {
    // lcmsref_time returns FIXED_TIME_DEFAULT (1_700_000_000 = 2023-11-14 22:13:20 UTC), so the C creation
    // date is known and the bytes can be compared without zeroing the header date.
    let ctx = Context::default();
    let clock = FixedClock(DateTime { year: 2023, month: 11, day: 14, hours: 22, minutes: 13, seconds: 20 });
    let check = |h: H, rs: Profile| {
        let cb = save_profile_to_vec(h);
        unsafe { cmsCloseProfile(h) };
        assert_eq!(cb, rs.save_to_vec(&clock).unwrap());
    };
    check(unsafe { cmsCreateXYZProfileTHR(std::ptr::null_mut()) }, create_xyz_profile_with_clock(&ctx, &clock).unwrap());
    check(unsafe { cmsCreateNULLProfileTHR(std::ptr::null_mut()) }, create_null_profile_with_clock(&ctx, &clock).unwrap());
    check(
        unsafe { cmsCreateLab4ProfileTHR(std::ptr::null_mut(), std::ptr::null()) },
        create_lab4_profile_with_clock(&ctx, &clock, None).unwrap(),
    );
    check(
        unsafe { cmsCreateLab2ProfileTHR(std::ptr::null_mut(), std::ptr::null()) },
        create_lab2_profile_with_clock(&ctx, &clock, None).unwrap(),
    );
}

#[test]
fn linearization_longer_curve_array_uses_first_channels() {
    // C reads only nChannels entries, so an extra trailing curve must not change the output.
    let ctx = Context::default();
    for (cs, n) in [(ColorSpaceSig::RGB, 3usize), (ColorSpaceSig::GRAY, 1usize)] {
        let c_curves = make_c_curves(n + 1, 0);
        let h = unsafe { cmsCreateLinearizationDeviceLinkTHR(std::ptr::null_mut(), cs.0, c_curves.as_ptr()) };
        let cb = norm(save_profile_to_vec(h));
        unsafe { cmsCloseProfile(h) };
        let rs_curves = make_rs_curves(&ctx, n + 1, 0);
        let r = create_linearization_device_link(&ctx, cs, &rs_curves).unwrap();
        assert_eq!(cb, rs_bytes(&r));
        free_c(c_curves);
    }
}
