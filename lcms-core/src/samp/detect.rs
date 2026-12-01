//! Black point detection. C: src/cmssamp.c (`cmsDetectBlackPoint`, `cmsDetectDestinationBlackPoint`). Unit: bp-detect.
//!
//! The C `cmsBool` + out-parameter becomes `(bool, CieXyz)`; the point is (0,0,0) on failure, as in C.
use super::helpers::*;
use crate::iccio::info::{is_clut, is_matrix_shaper, LCMS_USED_AS_OUTPUT};
use crate::math::fabs;
use crate::pcs::lab::{lab_to_xyz, xyz_to_lab};
use crate::profile::Profile;
use crate::sig::*;
use crate::types::{CieLab, CieXyz, PERCEPTUAL_BLACK_X, PERCEPTUAL_BLACK_Y, PERCEPTUAL_BLACK_Z};

const ZERO_XYZ: CieXyz = CieXyz { X: 0.0, Y: 0.0, Z: 0.0 };

fn lab_bytes(l: &CieLab) -> [u8; 24] {
    let mut b = [0u8; 24];
    b[0..8].copy_from_slice(&l.L.to_ne_bytes());
    b[8..16].copy_from_slice(&l.a.to_ne_bytes());
    b[16..24].copy_from_slice(&l.b.to_ne_bytes());
    b
}

fn lab_from_bytes(b: &[u8; 24]) -> CieLab {
    let f = |i: usize| f64::from_ne_bytes(b[i * 8..i * 8 + 8].try_into().unwrap());
    CieLab { L: f(0), a: f(1), b: f(2) }
}

fn class_or_intent_rejected(p: &Profile, intent: u32) -> bool {
    let dc = p.device_class();
    if dc == ProfileClassSig::LINK || dc == ProfileClassSig::ABSTRACT || dc == ProfileClassSig::NAMED_COLOR {
        return true;
    }
    intent != INTENT_PERCEPTUAL && intent != INTENT_RELATIVE_COLORIMETRIC && intent != INTENT_SATURATION
}

/// C: `cmsDetectBlackPoint`. `flags` is only forwarded (unused by the helpers, as in C).
pub fn detect_black_point(profile: &Profile, intent: u32, _flags: u32) -> (bool, CieXyz) {
    if class_or_intent_rejected(profile, intent) {
        return (false, ZERO_XYZ);
    }

    // v4 + perceptual & saturation intents have their own, well specified black point
    if profile.encoded_icc_version() >= 0x4000000 && (intent == INTENT_PERCEPTUAL || intent == INTENT_SATURATION) {
        if is_matrix_shaper(profile) {
            return black_point_as_darker_colorant(profile, INTENT_RELATIVE_COLORIMETRIC);
        }
        return (true, CieXyz { X: PERCEPTUAL_BLACK_X, Y: PERCEPTUAL_BLACK_Y, Z: PERCEPTUAL_BLACK_Z });
    }

    // DIVERGENCE(bp-detect): the CMS_USE_PROFILE_BLACK_POINT_TAG branch (off by default in C) is not ported.

    // If output profile, discount ink-limiting and that's all
    if intent == INTENT_RELATIVE_COLORIMETRIC
        && profile.device_class() == ProfileClassSig::OUTPUT
        && is_ink_colorspace(profile.color_space())
    {
        return black_point_using_perceptual_black(profile);
    }

    black_point_as_darker_colorant(profile, intent)
}

/// C: `cmsDetectDestinationBlackPoint` (Adobe black point compensation paper).
pub fn detect_destination_black_point(profile: &Profile, intent: u32, flags: u32) -> (bool, CieXyz) {
    if class_or_intent_rejected(profile, intent) {
        return (false, ZERO_XYZ);
    }

    if profile.encoded_icc_version() >= 0x4000000 && (intent == INTENT_PERCEPTUAL || intent == INTENT_SATURATION) {
        if is_matrix_shaper(profile) {
            return black_point_as_darker_colorant(profile, INTENT_RELATIVE_COLORIMETRIC);
        }
        return (true, CieXyz { X: PERCEPTUAL_BLACK_X, Y: PERCEPTUAL_BLACK_Y, Z: PERCEPTUAL_BLACK_Z });
    }

    // Lut based and gray, rgb or cmyk (7.2 in Adobe's document)
    let cs = profile.color_space();
    let clut = is_clut(profile, intent, LCMS_USED_AS_OUTPUT).unwrap_or(false);
    if !clut || (cs != ColorSpaceSig::GRAY && cs != ColorSpaceSig::RGB && !is_ink_colorspace(cs)) {
        return detect_black_point(profile, intent, flags);
    }

    // First guess
    let initial_lab: CieLab = if intent == INTENT_RELATIVE_COLORIMETRIC {
        let (ok, ini) = detect_black_point(profile, intent, flags);
        if !ok {
            return (false, ZERO_XYZ);
        }
        xyz_to_lab(None, &ini)
    } else {
        CieLab { L: 0.0, a: 0.0, b: 0.0 }
    };

    let rt = match create_roundtrip_xform(profile, intent) {
        Some(t) => t,
        None => return (false, ZERO_XYZ),
    };

    let mut in_ramp = [0f64; 256];
    let mut out_ramp = [0f64; 256];
    for l in 0..256usize {
        let lab = CieLab {
            L: (l as f64 * 100.0) / 255.0,
            a: cmsmin(50.0, cmsmax(-50.0, initial_lab.a)),
            b: cmsmin(50.0, cmsmax(-50.0, initial_lab.b)),
        };
        let mut ob = [0u8; 24];
        rt.apply(&lab_bytes(&lab), &mut ob, 1);
        let dest = lab_from_bytes(&ob);
        in_ramp[l] = lab.L;
        out_ramp[l] = dest.L;
    }

    // Make monotonic (indices 0 and 255 are never modified)
    for l in (1..=254usize).rev() {
        out_ramp[l] = cmsmin(out_ramp[l], out_ramp[l + 1]);
    }

    // Check (negated comparison: true for NaN)
    if !(out_ramp[0] < out_ramp[255]) {
        return (false, ZERO_XYZ);
    }

    let min_l = out_ramp[0];
    let max_l = out_ramp[255];
    if intent == INTENT_RELATIVE_COLORIMETRIC {
        let mut straight = true;
        for l in 0..256usize {
            if !((in_ramp[l] <= min_l + 0.2 * (max_l - min_l)) || (fabs(in_ramp[l] - out_ramp[l]) < 4.0)) {
                straight = false;
            }
        }
        if straight {
            return (true, lab_to_xyz(None, &initial_lab));
        }
    }

    // Curve fitting
    let mut y_ramp = [0f64; 256];
    for l in 0..256usize {
        y_ramp[l] = (out_ramp[l] - min_l) / (max_l - min_l);
    }
    let (lo, hi) = if intent == INTENT_RELATIVE_COLORIMETRIC { (0.1, 0.5) } else { (0.03, 0.25) };

    let mut x = [0f64; 256];
    let mut y = [0f64; 256];
    let mut n = 0usize;
    for l in 0..256usize {
        let ff = y_ramp[l];
        if ff >= lo && ff < hi {
            x[n] = in_ramp[l];
            y[n] = y_ramp[l];
            n += 1;
        }
    }

    // No suitable points
    if n < 3 {
        return (false, ZERO_XYZ);
    }

    // n == 3 makes the fit return 0 (quirk kept)
    let mut lab = CieLab { L: root_of_least_squares_fit_quadratic_curve(n as i32, &x, &y), a: 0.0, b: 0.0 };
    if lab.L < 0.0 {
        lab.L = 0.0;
    }
    lab.a = initial_lab.a;
    lab.b = initial_lab.b;
    (true, lab_to_xyz(None, &lab))
}
