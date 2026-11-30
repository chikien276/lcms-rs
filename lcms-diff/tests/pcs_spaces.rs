//! Differential tests of `lcms_core::pcs::spaces` against the C reference `src/cmspcs.c`
//! (`_cmsICCcolorSpace`, `_cmsLCMScolorSpace`, `cmsChannelsOfColorSpace`, `cmsChannelsOf`,
//! `_cmsReasonableGridpointsByColorspace`, `_cmsEndPointsBySpace`). Unit: pcs-colorspace-tables.
//!
//! All six functions are integer or table logic, so the comparisons are exact. The `u32` signature domain is
//! too large for an exhaustive default run, so the tests cover every known signature, every value within
//! 2^16 of the bit-flip and +/-20 neighbourhood of each known signature, and the range 0..=0xFFFF. The full
//! 2^32 sweeps are `#[ignore]`d for the nightly job.
use lcms_core::pcs::spaces::*;
use lcms_core::sig::{ColorSpaceSig, ColorSpaceSig as CS, FLAGS_HIGHRESPRECALC, FLAGS_LOWRESPRECALC};
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

extern "C" {
    fn _cmsICCcolorSpace(our_notation: i32) -> u32;
    fn _cmsLCMScolorSpace(profile_space: u32) -> i32;
    fn cmsChannelsOfColorSpace(color_space: u32) -> i32;
    fn cmsChannelsOf(color_space: u32) -> u32;
    fn _cmsReasonableGridpointsByColorspace(color_space: u32, flags: u32) -> u32;
    fn _cmsEndPointsBySpace(
        space: u32,
        white: *mut *mut u16,
        black: *mut *mut u16,
        n_outputs: *mut u32,
    ) -> i32;
}

/// Every `ColorSpaceSig` constant of `sig.rs`.
const KNOWN: &[u32] = &[
    CS::XYZ.0,
    CS::LAB.0,
    CS::LUV.0,
    CS::YCBCR.0,
    CS::YXY.0,
    CS::RGB.0,
    CS::GRAY.0,
    CS::HSV.0,
    CS::HLS.0,
    CS::CMYK.0,
    CS::CMY.0,
    CS::MCH1.0,
    CS::MCH2.0,
    CS::MCH3.0,
    CS::MCH4.0,
    CS::MCH5.0,
    CS::MCH6.0,
    CS::MCH7.0,
    CS::MCH8.0,
    CS::MCH9.0,
    CS::MCHA.0,
    CS::MCHB.0,
    CS::MCHC.0,
    CS::MCHD.0,
    CS::MCHE.0,
    CS::MCHF.0,
    CS::NAMED.0,
    CS::COLOR_1.0,
    CS::COLOR_2.0,
    CS::COLOR_3.0,
    CS::COLOR_4.0,
    CS::COLOR_5.0,
    CS::COLOR_6.0,
    CS::COLOR_7.0,
    CS::COLOR_8.0,
    CS::COLOR_9.0,
    CS::COLOR_10.0,
    CS::COLOR_11.0,
    CS::COLOR_12.0,
    CS::COLOR_13.0,
    CS::COLOR_14.0,
    CS::COLOR_15.0,
    CS::LUV_K.0,
];

/// Known signatures, their bit-flip and +/-20 neighbours, and 0..=0xFFFF. Sorted and de-duplicated.
fn sig_domain() -> Vec<u32> {
    let mut v: Vec<u32> = (0..=0xFFFFu32).collect();
    for &c in KNOWN {
        v.push(c);
        for b in 0..32 {
            v.push(c ^ (1u32 << b));
        }
        for d in -20i64..=20 {
            v.push((c as i64 + d) as u32);
        }
    }
    v.sort_unstable();
    v.dedup();
    v
}

fn c_end_points(sig: u32) -> Option<([u16; 4], [u16; 4], u32)> {
    let mut white: *mut u16 = core::ptr::null_mut();
    let mut black: *mut u16 = core::ptr::null_mut();
    let mut n: u32 = 0xDEAD_BEEF;
    // SAFETY: `_cmsEndPointsBySpace` only writes the out-pointers when it returns TRUE, and they then point at
    // static `cmsUInt16Number[4]` tables that live for the whole process. The arrays are copied right away.
    unsafe {
        let ok = _cmsEndPointsBySpace(sig, &mut white, &mut black, &mut n);
        if ok == 0 {
            return None;
        }
        let w = core::slice::from_raw_parts(white, 4);
        let b = core::slice::from_raw_parts(black, 4);
        Some(([w[0], w[1], w[2], w[3]], [b[0], b[1], b[2], b[3]], n))
    }
}

#[test]
fn icc_color_space_exhaustive_window() {
    for i in -70_000i32..=70_000 {
        let r = icc_color_space(i).0;
        // SAFETY: pure C function with no pointer arguments.
        let c = unsafe { _cmsICCcolorSpace(i) };
        assert_eq!(r, c, "_cmsICCcolorSpace({i})");
    }
    for i in (i32::MIN..=i32::MIN + 70_000).chain(i32::MAX - 70_000..=i32::MAX) {
        let r = icc_color_space(i).0;
        // SAFETY: pure C function with no pointer arguments.
        let c = unsafe { _cmsICCcolorSpace(i) };
        assert_eq!(r, c, "_cmsICCcolorSpace({i})");
    }
}

#[test]
fn icc_color_space_known_codes() {
    // Every PT_* code, and the two legacy aliases, in the same domain the C switch covers.
    for i in 0..=40i32 {
        // SAFETY: pure C function with no pointer arguments.
        let c = unsafe { _cmsICCcolorSpace(i) };
        assert_eq!(icc_color_space(i).0, c, "_cmsICCcolorSpace({i})");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100_000))]

    #[test]
    fn icc_color_space_random(i in any::<i32>()) {
        // SAFETY: pure C function with no pointer arguments.
        let c = unsafe { _cmsICCcolorSpace(i) };
        prop_assert_eq!(icc_color_space(i).0, c);
    }

    #[test]
    fn lcms_color_space_random(s in any::<u32>()) {
        // SAFETY: pure C function with no pointer arguments.
        let c = unsafe { _cmsLCMScolorSpace(s) };
        prop_assert_eq!(lcms_color_space(ColorSpaceSig(s)), c);
    }

    #[test]
    fn channels_random(s in any::<u32>()) {
        // SAFETY: pure C functions with no pointer arguments.
        let (n, u) = unsafe { (cmsChannelsOfColorSpace(s), cmsChannelsOf(s)) };
        prop_assert_eq!(channels_of_color_space(ColorSpaceSig(s)), n);
        prop_assert_eq!(channels_of(ColorSpaceSig(s)), u);
    }

    #[test]
    fn gridpoints_random(s in any::<u32>(), flags in any::<u32>()) {
        // SAFETY: pure C function with no pointer arguments.
        let c = unsafe { _cmsReasonableGridpointsByColorspace(s, flags) };
        prop_assert_eq!(reasonable_gridpoints_by_colorspace(ColorSpaceSig(s), flags), c);
    }

    #[test]
    fn end_points_random(s in any::<u32>()) {
        let c = c_end_points(s);
        let r = end_points_by_space(ColorSpaceSig(s));
        match (r, c) {
            (None, None) => {}
            (Some(e), Some((w, b, n))) => {
                prop_assert_eq!(*e.white, w);
                prop_assert_eq!(*e.black, b);
                prop_assert_eq!(e.n_outputs, n);
            }
            (r, c) => prop_assert!(false, "end points mismatch for {s:#x}: rust {r:?} c {c:?}"),
        }
    }
}

#[test]
fn channels_domain() {
    for s in sig_domain() {
        // SAFETY: pure C functions with no pointer arguments.
        let (n, u) = unsafe { (cmsChannelsOfColorSpace(s), cmsChannelsOf(s)) };
        assert_eq!(channels_of_color_space(ColorSpaceSig(s)), n, "cmsChannelsOfColorSpace({s:#x})");
        assert_eq!(channels_of(ColorSpaceSig(s)), u, "cmsChannelsOf({s:#x})");
    }
}

#[test]
fn lcms_color_space_domain() {
    for s in sig_domain() {
        // SAFETY: pure C function with no pointer arguments.
        let c = unsafe { _cmsLCMScolorSpace(s) };
        assert_eq!(lcms_color_space(ColorSpaceSig(s)), c, "_cmsLCMScolorSpace({s:#x})");
    }
}

#[test]
fn gridpoints_cross_product() {
    // Flag low bits: none, each precalc flag, both, and a few unrelated bits. Bits 16..23 sweep all 256 values.
    let lows = [
        0u32,
        FLAGS_HIGHRESPRECALC,
        FLAGS_LOWRESPRECALC,
        FLAGS_HIGHRESPRECALC | FLAGS_LOWRESPRECALC,
        0x1,
        0x8000,
        0xF3FF,
    ];
    let mut spaces: Vec<u32> = KNOWN.to_vec();
    spaces.push(0);
    spaces.push(0x1234_5678);
    for &s in &spaces {
        for &lo in &lows {
            for hi in 0u32..256 {
                let flags = (hi << 16) | lo;
                // SAFETY: pure C function with no pointer arguments.
                let c = unsafe { _cmsReasonableGridpointsByColorspace(s, flags) };
                assert_eq!(
                    reasonable_gridpoints_by_colorspace(ColorSpaceSig(s), flags),
                    c,
                    "_cmsReasonableGridpointsByColorspace({s:#x}, {flags:#x})"
                );
            }
        }
    }
}

#[test]
fn end_points_domain() {
    let mut n_true = 0;
    for s in sig_domain() {
        let c = c_end_points(s);
        let r = end_points_by_space(ColorSpaceSig(s));
        match (r, c) {
            (None, None) => {}
            (Some(e), Some((w, b, n))) => {
                n_true += 1;
                assert_eq!(*e.white, w, "white for {s:#x}");
                assert_eq!(*e.black, b, "black for {s:#x}");
                assert_eq!(e.n_outputs, n, "n_outputs for {s:#x}");
            }
            (r, c) => panic!("end points mismatch for {s:#x}: rust {r:?} c {c:?}"),
        }
    }
    // Exactly the five spaces Gray, RGB, Lab, CMYK, CMY return TRUE.
    assert_eq!(n_true, 5);
}

#[test]
#[ignore = "exhaustive 2^32 sweep, nightly job"]
fn channels_full_u32_domain() {
    for s in 0..=u32::MAX {
        // SAFETY: pure C functions with no pointer arguments.
        let (n, u) = unsafe { (cmsChannelsOfColorSpace(s), cmsChannelsOf(s)) };
        assert_eq!(channels_of_color_space(ColorSpaceSig(s)), n, "cmsChannelsOfColorSpace({s:#x})");
        assert_eq!(channels_of(ColorSpaceSig(s)), u, "cmsChannelsOf({s:#x})");
    }
}

#[test]
#[ignore = "exhaustive 2^32 sweep, nightly job"]
fn lcms_color_space_full_u32_domain() {
    for s in 0..=u32::MAX {
        // SAFETY: pure C function with no pointer arguments.
        let c = unsafe { _cmsLCMScolorSpace(s) };
        assert_eq!(lcms_color_space(ColorSpaceSig(s)), c, "_cmsLCMScolorSpace({s:#x})");
    }
}
