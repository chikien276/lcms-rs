//! Gamut math and profile detection helpers. C: src/cmsgmt.c (`cmsDesaturateLab`, `cmsDetectRGBProfileGamma`,
//! `cmsDetectTAC`, `EstimateTAC`, `cmsTACestimator`). Unit: gmt-math-detect.
use crate::context::Context;
use crate::error::{signal_error, ErrorCode};
use crate::format::{TYPE_Lab_16, TYPE_RGB_16, TYPE_XYZ_DBL};
use crate::gamma::ToneCurve;
use crate::lut::clut::slice_space_16;
use crate::pack::registry::formatter_for_colorspace_of_profile;
use crate::pcs::delta::lab_to_lch;
use crate::profile::Profile;
use crate::sig::{
    ColorSpaceSig, ProfileClassSig, FLAGS_NOCACHE, FLAGS_NOOPTIMIZE, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC,
};
use crate::types::{CieLab, MAX_CHANNELS};
use crate::virt::simple::{create_lab4_profile, create_xyz_profile};
use crate::xform::Transform;
use alloc::vec;

/// C: `cmsDesaturateLab`. Clamps a Lab value to the given a/b box; returns false when L < 0 (all zeroed) or on
/// an invalid angle.
pub fn desaturate_lab(lab: &mut CieLab, amax: f64, amin: f64, bmax: f64, bmin: f64) -> bool {
    // Whole Luma surface to zero
    if lab.L < 0.0 {
        lab.L = 0.0;
        lab.a = 0.0;
        lab.b = 0.0;
        return false;
    }
    // Clamp white, DISCARD HIGHLIGHTS.
    if lab.L > 100.0 {
        lab.L = 100.0;
    }
    // Check out gamut prism, on a, b faces
    if lab.a < amin || lab.a > amax || lab.b < bmin || lab.b > bmax {
        if lab.a == 0.0 {
            // atan will not work, so clamp here
            lab.b = if lab.b < 0.0 { bmin } else { bmax };
            return true;
        }
        let lch = lab_to_lch(lab);
        let slope = lab.b / lab.a;
        let h = lch.h;
        if (h >= 0.0 && h < 45.0) || (h >= 315.0 && h <= 360.0) {
            lab.a = amax;
            lab.b = amax * slope;
        } else if h >= 45.0 && h < 135.0 {
            lab.b = bmax;
            lab.a = bmax / slope;
        } else if h >= 135.0 && h < 225.0 {
            lab.a = amin;
            lab.b = amin * slope;
        } else if h >= 225.0 && h < 315.0 {
            lab.b = bmin;
            lab.a = bmin / slope;
        } else {
            // C: cmsSignalError(0, ...) with the global context (reachable only for NaN hue)
            let _ = signal_error(&Context::new(), ErrorCode::Range, "Invalid angle");
            return false;
        }
    }
    true
}

/// C: `cmsDetectRGBProfileGamma`. Returns -1.0 when the profile is unsupported or no estimate exists.
pub fn detect_rgb_profile_gamma(profile: &Profile, threshold: f64) -> f64 {
    if profile.color_space() != ColorSpaceSig::RGB {
        return -1.0;
    }
    let cl = profile.device_class();
    if cl != ProfileClassSig::INPUT
        && cl != ProfileClassSig::DISPLAY
        && cl != ProfileClassSig::OUTPUT
        && cl != ProfileClassSig::COLOR_SPACE
    {
        return -1.0;
    }
    let ctx = profile.context();
    let h_xyz = match create_xyz_profile(ctx) {
        Ok(p) => p,
        Err(_) => return -1.0,
    };
    let xform = match Transform::new(
        ctx,
        profile,
        TYPE_RGB_16,
        Some(&h_xyz),
        TYPE_XYZ_DBL,
        INTENT_RELATIVE_COLORIMETRIC,
        FLAGS_NOOPTIMIZE,
    ) {
        Ok(x) => x,
        Err(_) => return -1.0,
    };

    let mut rgb = vec![0u8; 256 * 3 * 2];
    for i in 0..256usize {
        let v = ((i << 8) | i) as u16; // FROM_8_TO_16
        for c in 0..3 {
            rgb[(i * 3 + c) * 2..(i * 3 + c) * 2 + 2].copy_from_slice(&v.to_ne_bytes());
        }
    }
    let mut xyz = vec![0u8; 256 * 3 * 8];
    xform.apply(&rgb, &mut xyz, 256);
    drop(xform);
    drop(h_xyz);

    let mut y_norm = [0f32; 256];
    for i in 0..256 {
        let o = (i * 3 + 1) * 8;
        let mut b = [0u8; 8];
        b.copy_from_slice(&xyz[o..o + 8]);
        y_norm[i] = f64::from_ne_bytes(b) as f32;
    }
    let y_curve = match ToneCurve::build_tabulated_f32(ctx, &y_norm) {
        Ok(c) => c,
        Err(_) => return -1.0,
    };
    y_curve.estimate_gamma(threshold)
}

/// C: `cmsTACestimator`
pub struct TacEstimator {
    pub n_output_chans: u32,
    pub max_tac: f32,
    pub max_input: [f32; MAX_CHANNELS],
}

/// C: `EstimateTAC`. `round_trip` is the Lab16 -> device (float) transform.
pub fn estimate_tac(bp: &mut TacEstimator, round_trip: &Transform, input: &[u16]) -> bool {
    let mut inb = [0u8; 6];
    for (i, v) in input.iter().take(3).enumerate() {
        inb[i * 2..i * 2 + 2].copy_from_slice(&v.to_ne_bytes());
    }
    let mut outb = [0u8; MAX_CHANNELS * 4];
    round_trip.apply(&inb, &mut outb, 1);
    let mut rt = [0f32; MAX_CHANNELS];
    for i in 0..MAX_CHANNELS {
        let mut b = [0u8; 4];
        b.copy_from_slice(&outb[i * 4..i * 4 + 4]);
        rt[i] = f32::from_ne_bytes(b);
    }
    // All all amounts of ink
    let mut sum = 0f32;
    for i in 0..bp.n_output_chans as usize {
        sum += rt[i];
    }
    // If above maximum, keep track of input values
    if sum > bp.max_tac {
        bp.max_tac = sum;
        for i in 0..bp.n_output_chans as usize {
            // DIVERGENCE(gmt-math-detect): C reads In[i] past the 3 Lab inputs for 4+ channels (uninitialised stack);
            // MaxInput is never read, so out-of-range entries are stored as 0 here.
            bp.max_input[i] = input.get(i).map_or(0.0, |&v| v as f32);
        }
    }
    true
}

/// C: `cmsDetectTAC`. Total area coverage of an output profile, in percent; 0 when not estimable.
pub fn detect_tac(profile: &Profile) -> f64 {
    // TAC only works on output profiles
    if profile.device_class() != ProfileClassSig::OUTPUT {
        return 0.0;
    }
    let ctx = profile.context();
    // Create a fake formatter for result
    let fmt = formatter_for_colorspace_of_profile(profile, 4, true);
    if fmt.0 == 0 {
        return 0.0;
    }
    let mut bp = TacEstimator { n_output_chans: fmt.channels(), max_tac: 0.0, max_input: [0.0; MAX_CHANNELS] };
    // for safety
    if bp.n_output_chans as usize >= MAX_CHANNELS {
        return 0.0;
    }
    let h_lab = match create_lab4_profile(ctx, None) {
        Ok(p) => p,
        Err(_) => return 0.0,
    };
    let rt = Transform::new(
        ctx,
        &h_lab,
        TYPE_Lab_16,
        Some(profile),
        fmt,
        INTENT_PERCEPTUAL,
        FLAGS_NOOPTIMIZE | FLAGS_NOCACHE,
    );
    drop(h_lab);
    let rt = match rt {
        Ok(t) => t,
        Err(_) => return 0.0,
    };
    // For L* we only need black and white. For C* we need many points
    let grid = [6u32, 74, 74];
    let ok = slice_space_16(3, &grid, &mut |i: &[u16], _o: &mut [u16]| estimate_tac(&mut bp, &rt, i));
    if !ok {
        bp.max_tac = 0.0;
    }
    bp.max_tac as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desaturate_basics() {
        let mut l = CieLab { L: -1.0, a: 5.0, b: 5.0 };
        assert!(!desaturate_lab(&mut l, 127.0, -128.0, 127.0, -128.0));
        assert_eq!((l.L, l.a, l.b), (0.0, 0.0, 0.0));
        let mut l = CieLab { L: 120.0, a: 10.0, b: 10.0 };
        assert!(desaturate_lab(&mut l, 127.0, -128.0, 127.0, -128.0));
        assert_eq!((l.L, l.a, l.b), (100.0, 10.0, 10.0));
        let mut l = CieLab { L: 50.0, a: 0.0, b: -300.0 };
        assert!(desaturate_lab(&mut l, 127.0, -128.0, 127.0, -128.0));
        assert_eq!(l.b, -128.0);
        let mut l = CieLab { L: 50.0, a: 200.0, b: 100.0 };
        assert!(desaturate_lab(&mut l, 127.0, -128.0, 127.0, -128.0));
        assert_eq!((l.a, l.b), (127.0, 63.5));
    }
}
