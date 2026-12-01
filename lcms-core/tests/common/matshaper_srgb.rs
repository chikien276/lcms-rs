//! Matrix-shaper and sRGB accuracy checks (unit `test-matshaper-srgb`). C: `testbed/testcms2.c`
//! lines 6397-6609. Each function returns `Err(reason)` where C calls `Fail()` and returns 0.
use super::xform_helpers::{check_16bit_linear, check_8bit_linear, check_float_linear};
use super::profiles::create_above_rgb;
use super::{Harness, TestResult};
use lcms_core::format::{PixelFormat, TYPE_Lab_DBL, TYPE_RGB_16, TYPE_RGB_8, TYPE_RGB_DBL, TYPE_RGB_FLT, TYPE_XYZ_DBL};
use lcms_core::pcs::lab::xyz_to_xyy;
use lcms_core::profile::Profile;
use lcms_core::sig::{
    FLAGS_NOCACHE, FLAGS_NOOPTIMIZE, INTENT_ABSOLUTE_COLORIMETRIC, INTENT_RELATIVE_COLORIMETRIC,
};
use lcms_core::types::{CieXyz, CieXyzTriple};
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::{create_lab4_profile, create_xyz_profile};
use lcms_core::xform::Transform;
use lcms_core::Context;

fn s<T, E: ToString>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

fn same_profile_xform(ctx: &Context, p: &Profile, fmt: PixelFormat) -> Result<Transform, String> {
    s(Transform::new(ctx, p, fmt, Some(p), fmt, INTENT_RELATIVE_COLORIMETRIC, 0))
}

/// C: `CheckMatrixShaperXFORMFloat`. AboveRGB and sRGB to themselves in float.
pub fn check_matrix_shaper_xform_float(h: &mut Harness) -> TestResult {
    let above = create_above_rgb(&h.ctx)?;
    let x = same_profile_xform(&h.ctx, &above, TYPE_RGB_FLT)?;
    let rc1 = check_float_linear(h, &x, 3);
    let srgb = s(create_srgb_profile(&h.ctx))?;
    let x = same_profile_xform(&h.ctx, &srgb, TYPE_RGB_FLT)?;
    let rc2 = check_float_linear(h, &x, 3);
    rc1.and(rc2)
}

/// C: `CheckMatrixShaperXFORM16`.
pub fn check_matrix_shaper_xform_16(h: &mut Harness) -> TestResult {
    let above = create_above_rgb(&h.ctx)?;
    let x = same_profile_xform(&h.ctx, &above, TYPE_RGB_16)?;
    let rc1 = check_16bit_linear(&x, 3);
    let srgb = s(create_srgb_profile(&h.ctx))?;
    let x = same_profile_xform(&h.ctx, &srgb, TYPE_RGB_16)?;
    let rc2 = check_16bit_linear(&x, 3);
    rc1.and(rc2)
}

/// C: `CheckMatrixShaperXFORM8`.
pub fn check_matrix_shaper_xform_8(h: &mut Harness) -> TestResult {
    let above = create_above_rgb(&h.ctx)?;
    let x = same_profile_xform(&h.ctx, &above, TYPE_RGB_8)?;
    let rc1 = check_8bit_linear(&x, 3);
    let srgb = s(create_srgb_profile(&h.ctx))?;
    let x = same_profile_xform(&h.ctx, &srgb, TYPE_RGB_8)?;
    let rc2 = check_8bit_linear(&x, 3);
    rc1.and(rc2)
}

/// C: `CheckOneRGB_f`. One float RGB pixel (R/255 ...) through `xform` to three doubles, compared with
/// the known values within `err`. `IsGoodVal` is short-circuit, as in C.
#[allow(clippy::too_many_arguments)]
pub fn check_one_rgb_f(
    h: &mut Harness, xform: &Transform, r: i32, g: i32, b: i32, x: f64, y: f64, z: f64, err: f64,
) -> TestResult {
    let rgb = [(r as f64 / 255.0) as f32, (g as f64 / 255.0) as f32, (b as f64 / 255.0) as f32];
    let mut inb = [0u8; 12];
    for (i, v) in rgb.iter().enumerate() {
        inb[i * 4..i * 4 + 4].copy_from_slice(&v.to_ne_bytes());
    }
    let mut outb = [0u8; 24];
    xform.apply(&inb, &mut outb, 1);
    let out: [f64; 3] = core::array::from_fn(|i| f64::from_ne_bytes(outb[i * 8..i * 8 + 8].try_into().unwrap()));
    h.is_good_val("X", x, out[0], err)?;
    h.is_good_val("Y", y, out[1], err)?;
    h.is_good_val("Z", z, out[2], err)
}

/// C: `Chack_sRGB_Float` (sic). Known sRGB -> XYZ and sRGB -> Lab values.
pub fn check_srgb_float(h: &mut Harness) -> TestResult {
    let srgb = s(create_srgb_profile(&h.ctx))?;
    let xyz = s(create_xyz_profile(&h.ctx))?;
    let lab = s(create_lab4_profile(&h.ctx, None))?;
    let rel = INTENT_RELATIVE_COLORIMETRIC;
    let xform1 = s(Transform::new(&h.ctx, &srgb, TYPE_RGB_FLT, Some(&xyz), TYPE_XYZ_DBL, rel, 0))?;
    let xform2 = s(Transform::new(&h.ctx, &srgb, TYPE_RGB_FLT, Some(&lab), TYPE_Lab_DBL, rel, 0))?;
    h.max_err = 0.0;

    // Xform 1 goes from 8 bits to XYZ,
    let mut rc = check_one_rgb_f(h, &xform1, 1, 1, 1, 0.0002927, 0.0003035, 0.000250, 0.0001);
    rc = rc.and(check_one_rgb_f(h, &xform1, 127, 127, 127, 0.2046329, 0.212230, 0.175069, 0.0001));
    rc = rc.and(check_one_rgb_f(h, &xform1, 12, 13, 15, 0.0038364, 0.0039928, 0.003853, 0.0001));
    rc = rc.and(check_one_rgb_f(h, &xform1, 128, 0, 0, 0.0941240, 0.0480256, 0.003005, 0.0001));
    rc = rc.and(check_one_rgb_f(h, &xform1, 190, 25, 210, 0.3204592, 0.1605926, 0.468213, 0.0001));
    // Xform 2 goes from 8 bits to Lab, we allow 0.01 error max
    rc = rc.and(check_one_rgb_f(h, &xform2, 1, 1, 1, 0.2741748, 0.0, 0.0, 0.01));
    rc = rc.and(check_one_rgb_f(h, &xform2, 127, 127, 127, 53.192776, 0.0, 0.0, 0.01));
    rc = rc.and(check_one_rgb_f(h, &xform2, 190, 25, 210, 47.052136, 74.565610, -56.883274, 0.01));
    rc = rc.and(check_one_rgb_f(h, &xform2, 128, 0, 0, 26.164701, 48.478171, 39.4384713, 0.01));
    rc
}

/// C: `GetProfileRGBPrimaries`. XYZ of the (1,0,0), (0,1,0), (0,0,1) device values, unoptimised.
pub fn get_profile_rgb_primaries(ctx: &Context, profile: &Profile, intent: u32) -> Result<CieXyzTriple, String> {
    let xyz = s(create_xyz_profile(ctx))?;
    let x = s(Transform::new(
        ctx, profile, TYPE_RGB_DBL, Some(&xyz), TYPE_XYZ_DBL, intent, FLAGS_NOCACHE | FLAGS_NOOPTIMIZE,
    ))?;
    let rgb: [f64; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let mut inb = [0u8; 72];
    for (i, v) in rgb.iter().enumerate() {
        inb[i * 8..i * 8 + 8].copy_from_slice(&v.to_ne_bytes());
    }
    let mut outb = [0u8; 72];
    x.apply(&inb, &mut outb, 3);
    let o: [f64; 9] = core::array::from_fn(|i| f64::from_ne_bytes(outb[i * 8..i * 8 + 8].try_into().unwrap()));
    Ok(CieXyzTriple {
        Red: CieXyz { X: o[0], Y: o[1], Z: o[2] },
        Green: CieXyz { X: o[3], Y: o[4], Z: o[5] },
        Blue: CieXyz { X: o[6], Y: o[7], Z: o[8] },
    })
}

/// C: `CheckRGBPrimaries`. sRGB primaries in absolute colorimetric, adaptation state 0, must be Rec.709.
pub fn check_rgb_primaries(h: &mut Harness) -> TestResult {
    h.ctx.set_adaptation_state(0.0);
    let srgb = s(create_srgb_profile(&h.ctx))?;
    let t = get_profile_rgb_primaries(&h.ctx, &srgb, INTENT_ABSOLUTE_COLORIMETRIC)?;
    let (r, g, b) = (xyz_to_xyy(&t.Red), xyz_to_xyy(&t.Green), xyz_to_xyy(&t.Blue));
    // Values were taken from http://en.wikipedia.org/wiki/RGB_color_spaces#Specifications
    let ok = h.is_good_fixed15_16("xRed", r.x, 0.64).is_ok()
        && h.is_good_fixed15_16("yRed", r.y, 0.33).is_ok()
        && h.is_good_fixed15_16("xGreen", g.x, 0.30).is_ok()
        && h.is_good_fixed15_16("yGreen", g.y, 0.60).is_ok()
        && h.is_good_fixed15_16("xBlue", b.x, 0.15).is_ok()
        && h.is_good_fixed15_16("yBlue", b.y, 0.06).is_ok();
    if !ok {
        return Err("One or more primaries are wrong.".into());
    }
    Ok(())
}
