//! Black point detection helpers. C: src/cmssamp.c (static helpers). Unit: bp-helpers.
//!
//! C `cmsBool` + `BlackPoint` out-parameter becomes `(bool, CieXyz)`: on failure the point is (0,0,0), so
//! callers that ignore the flag still see zero, as in C.
use crate::context::Context;
use crate::format::{PixelFormat, TYPE_Lab_DBL};
use crate::iccio::info::{is_intent_supported, LCMS_USED_AS_INPUT};
use crate::math::{fabs, sqrt};
use crate::pack::registry::formatter_for_colorspace_of_profile;
use crate::pcs::lab::lab_to_xyz;
use crate::pcs::spaces::end_points_by_space;
use crate::profile::Profile;
use crate::sig::*;
use crate::types::{CieLab, CieXyz, Mat3, Vec3};
use crate::virt::simple::{create_lab2_profile, create_lab4_profile};
use crate::xform::Transform;
use alloc::vec::Vec;

const ZERO_XYZ: CieXyz = CieXyz { X: 0.0, Y: 0.0, Z: 0.0 };

/// C: `cmsmin`. Operand order matters for NaN and signed zero; do not use `f64::min`.
#[inline]
pub fn cmsmin(a: f64, b: f64) -> f64 {
    if a < b {
        a
    } else {
        b
    }
}

/// C: `cmsmax`. See [`cmsmin`].
#[inline]
pub fn cmsmax(a: f64, b: f64) -> f64 {
    if a > b {
        a
    } else {
        b
    }
}

/// C: `CreateRoundtripXForm`. Lab4 -> profile(`intent`) -> profile(rel. col.) -> Lab4, Lab double both ways.
/// `None` where C returns NULL.
pub fn create_roundtrip_xform(profile: &Profile, intent: u32) -> Option<Transform> {
    let ctx: &Context = profile.context();
    let lab = create_lab4_profile(ctx, None).ok()?;
    let bpc = [false; 4];
    let states = [1.0f64; 4];
    let intents = [INTENT_RELATIVE_COLORIMETRIC, intent, INTENT_RELATIVE_COLORIMETRIC, INTENT_RELATIVE_COLORIMETRIC];
    let ps: [&Profile; 4] = [&lab, profile, profile, &lab];
    Transform::new_extended(
        ctx,
        &ps,
        &bpc,
        &intents,
        &states,
        None,
        0,
        TYPE_Lab_DBL,
        TYPE_Lab_DBL,
        FLAGS_NOCACHE | FLAGS_NOOPTIMIZE,
    )
    .ok()
}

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

/// C: `BlackPointAsDarkerColorant`. The `dwFlags` argument is unused in C and dropped here.
pub fn black_point_as_darker_colorant(input: &Profile, intent: u32) -> (bool, CieXyz) {
    // If the profile does not support input direction, assume Black point 0
    if !is_intent_supported(input, intent, LCMS_USED_AS_INPUT) {
        return (false, ZERO_XYZ);
    }

    // Create a formatter which has n channels and no floating point
    let fmt: PixelFormat = formatter_for_colorspace_of_profile(input, 2, false);

    // This function returns darker colorant in 16 bits for several spaces
    let ep = match end_points_by_space(input.color_space()) {
        Some(e) => e,
        None => return (false, ZERO_XYZ),
    };
    if ep.n_outputs != fmt.channels() {
        return (false, ZERO_XYZ);
    }

    // Lab will be used as the output space, but lab2 will avoid recursion
    let ctx = input.context();
    let lab_p = match create_lab2_profile(ctx, None) {
        Ok(p) => p,
        Err(_) => return (false, ZERO_XYZ),
    };
    let xform = match Transform::new(ctx, input, fmt, Some(&lab_p), TYPE_Lab_DBL, intent, FLAGS_NOOPTIMIZE | FLAGS_NOCACHE) {
        Ok(x) => x,
        Err(_) => return (false, ZERO_XYZ),
    };

    // Convert black to Lab. `Black` is 16-bit native-endian, n_outputs channels.
    let mut inb: Vec<u8> = Vec::with_capacity(8);
    for i in 0..ep.n_outputs as usize {
        inb.extend_from_slice(&ep.black[i].to_ne_bytes());
    }
    let mut outb = [0u8; 24];
    xform.apply(&inb, &mut outb, 1);
    let mut lab = lab_from_bytes(&outb);

    // Force it to be neutral, check for inconsistencies
    lab.a = 0.0;
    lab.b = 0.0;
    if lab.L > 95.0 {
        lab.L = 0.0; // for synthetical negative profiles
    } else if lab.L < 0.0 {
        lab.L = 0.0;
    } else if lab.L > 50.0 {
        lab.L = 50.0;
    }

    (true, lab_to_xyz(None, &lab))
}

/// C: `BlackPointUsingPerceptualBlack`. Returns TRUE with a zero point when perceptual is unsupported as input.
pub fn black_point_using_perceptual_black(profile: &Profile) -> (bool, CieXyz) {
    if !is_intent_supported(profile, INTENT_PERCEPTUAL, LCMS_USED_AS_INPUT) {
        return (true, ZERO_XYZ);
    }
    let rt = match create_roundtrip_xform(profile, INTENT_PERCEPTUAL) {
        Some(t) => t,
        None => return (false, ZERO_XYZ),
    };
    let lab_in = CieLab { L: 0.0, a: 0.0, b: 0.0 };
    let inb = lab_bytes(&lab_in);
    let mut outb = [0u8; 24];
    rt.apply(&inb, &mut outb, 1);
    let mut lab_out = lab_from_bytes(&outb);

    // Clip Lab to reasonable limits
    if lab_out.L > 50.0 {
        lab_out.L = 50.0;
    }
    lab_out.a = 0.0;
    lab_out.b = 0.0;

    (true, lab_to_xyz(None, &lab_out))
}

/// C: `isInkColorspace`. CMYK, CMY, MCH1..F and 1..15 colour; not Gray or RGB.
pub fn is_ink_colorspace(c: ColorSpaceSig) -> bool {
    matches!(
        c,
        ColorSpaceSig::CMYK
            | ColorSpaceSig::CMY
            | ColorSpaceSig::MCH1
            | ColorSpaceSig::MCH2
            | ColorSpaceSig::MCH3
            | ColorSpaceSig::MCH4
            | ColorSpaceSig::MCH5
            | ColorSpaceSig::MCH6
            | ColorSpaceSig::MCH7
            | ColorSpaceSig::MCH8
            | ColorSpaceSig::MCH9
            | ColorSpaceSig::MCHA
            | ColorSpaceSig::MCHB
            | ColorSpaceSig::MCHC
            | ColorSpaceSig::MCHD
            | ColorSpaceSig::MCHE
            | ColorSpaceSig::MCHF
            | ColorSpaceSig::COLOR_1
            | ColorSpaceSig::COLOR_2
            | ColorSpaceSig::COLOR_3
            | ColorSpaceSig::COLOR_4
            | ColorSpaceSig::COLOR_5
            | ColorSpaceSig::COLOR_6
            | ColorSpaceSig::COLOR_7
            | ColorSpaceSig::COLOR_8
            | ColorSpaceSig::COLOR_9
            | ColorSpaceSig::COLOR_10
            | ColorSpaceSig::COLOR_11
            | ColorSpaceSig::COLOR_12
            | ColorSpaceSig::COLOR_13
            | ColorSpaceSig::COLOR_14
            | ColorSpaceSig::COLOR_15
    )
}

/// C: `RootOfLeastSquaresFitQuadraticCurve`. `n` points are taken from the start of `x` and `y`
/// (panics if either is shorter than `n`, where C would read out of bounds). `n < 4` gives 0.
pub fn root_of_least_squares_fit_quadratic_curve(n: i32, x: &[f64], y: &[f64]) -> f64 {
    let (mut sum_x, mut sum_x2, mut sum_x3, mut sum_x4) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    let (mut sum_y, mut sum_yx, mut sum_yx2) = (0.0f64, 0.0f64, 0.0f64);

    if n < 4 {
        return 0.0;
    }

    for i in 0..n as usize {
        let xn = x[i];
        let yn = y[i];

        sum_x += xn;
        sum_x2 += xn * xn;
        sum_x3 += xn * xn * xn;
        sum_x4 += xn * xn * xn * xn;

        sum_y += yn;
        sum_yx += yn * xn;
        sum_yx2 += yn * xn * xn;
    }

    let m = Mat3([
        Vec3::init(n as f64, sum_x, sum_x2),
        Vec3::init(sum_x, sum_x2, sum_x3),
        Vec3::init(sum_x2, sum_x3, sum_x4),
    ]);
    let v = Vec3::init(sum_y, sum_yx, sum_yx2);

    let res = match Mat3::solve(&m, &v) {
        Some(r) => r,
        None => return 0.0,
    };

    let a = res.0[2];
    let b = res.0[1];
    let c = res.0[0];

    if fabs(a) < 1.0E-10 {
        if fabs(b) < 1.0E-10 {
            return 0.0;
        }
        cmsmax(0.0, cmsmin(50.0, -c / b))
    } else {
        let d = b * b - 4.0 * a * c;
        if d <= 0.0 {
            0.0
        } else {
            // C re-checks fabs(a) < 1e-10 here; dead code (a is already known to be >= 1e-10 or NaN).
            let rt = (-b + sqrt(d)) / (2.0 * a);
            cmsmax(0.0, cmsmin(50.0, rt))
        }
    }
}
