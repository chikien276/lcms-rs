//! Testbed port of the simple transform checks (unit `test-gray-simple-xforms`).
//!
//! C: `testbed/testcms2.c` lines 6856-6940 (`CheckProofingXFORMFloat`, `CheckProofingXFORM16`, `CheckGamutCheck`),
//! 7243-7391 (`CheckGray`, `CheckInputGray`, `CheckLabInputGray`, `CheckOutGray`, `CheckOutputGray`,
//! `CheckLabOutputGray`, `CheckV4gamma`), 8056-8111 (`CheckFloatNULLxform`, `CheckRemoveTag`), 8248-8295
//! (`CheckPlanar8opt`, `CheckPlanarFloat2int`), 8510-8544 (`CheckProofingIntersection`) and 9019-9070
//! (`CheckGamutCheckFloats`).
//!
//! Each `check_*` returns `Ok` where the C check returns 1. The C `Fail()` text becomes the `Err` string.
//! Deliberate differences from C are marked `PORT:` on the function concerned. The C `DbgThread()` and
//! `cmsCreate_sRGBProfile()` global-context calls become the harness context. The C global alarm codes
//! become the harness context's alarm codes.
use super::profiles::{create_above_rgb, create_gray22, create_gray_lab, save_bytes};
use super::xform_helpers::{check_16bit_linear, check_float_linear};
use super::{Harness, TestResult};
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::math::floor;
use lcms_core::named::Mlu;
use lcms_core::profile::Profile;
use lcms_core::sig::{
    TagSig, FLAGS_GAMUTCHECK, FLAGS_NULLTRANSFORM, FLAGS_NOCACHE, FLAGS_SOFTPROOFING,
    INTENT_ABSOLUTE_COLORIMETRIC, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC,
};
use lcms_core::tagtypes::TagValue;
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::{create_lab4_profile, create_null_profile};
use lcms_core::xform::Transform;

/// C: `TYPE_RGB_FLT_PLANAR` (defined locally in testcms2.c, not in lcms2.h).
pub const TYPE_RGB_FLT_PLANAR: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(4) | planar_sh(1));

/// C: the alarm codes `CheckGamutCheck` sets with `cmsSetAlarmCodes`. The rest are zero.
pub const GAMUT_CHECK_ALARMS: [u16; 16] = [0xDEAD, 0xBABE, 0xFACE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

/// C: the alarm codes `CheckGamutCheckFloats` sets. Its first value is the 8-bit gray alarm 0x0f.
pub const GAMUT_FLOATS_ALARMS: [u16; 16] = [0x0f0f, 3, 4, 5, 6, 7, 8, 9, 10, 0, 0, 0, 0, 0, 0, 0];

/// C: the `PlanarFloatInput` literal of `CheckPlanarFloat2int`. Planar: the first 4 values are the R plane.
pub const PLANAR_FLOAT_INPUT: [f32; 12] = [0.0, 0.4, 0.8, 0.1, 0.5, 0.9, 0.2, 0.6, 1.0, 0.3, 0.7, 1.0];

fn err<T, E: core::fmt::Display>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

/// C: the `cmsCIELab` struct (L, a, b as three native-endian f64) for `cmsDoTransform`.
pub fn lab_bytes(l: f64, a: f64, b: f64) -> [u8; 24] {
    let mut v = [0u8; 24];
    v[0..8].copy_from_slice(&l.to_ne_bytes());
    v[8..16].copy_from_slice(&a.to_ne_bytes());
    v[16..24].copy_from_slice(&b.to_ne_bytes());
    v
}

fn lab_from_bytes(v: &[u8]) -> (f64, f64, f64) {
    let f = |i: usize| f64::from_ne_bytes(v[8 * i..8 * i + 8].try_into().unwrap());
    (f(0), f(1), f(2))
}

fn f32_bytes(vals: &[f32]) -> Vec<u8> {
    vals.iter().flat_map(|v| v.to_ne_bytes()).collect()
}

fn lab4(h: &Harness) -> Result<Profile, String> {
    err(create_lab4_profile(&h.ctx, None))
}

/// C: `CheckGray`. Transforms one gray byte to Lab and checks that a and b are 0 and L is `l`.
pub fn check_gray(h: &mut Harness, x: &Transform, g: u8, l: f64) -> TestResult {
    let mut lab = [0u8; 24];
    x.apply(&[g], &mut lab, 1);
    let (lv, a, b) = lab_from_bytes(&lab);
    h.is_good_val("a axis on gray", 0.0, a, 0.001)?;
    h.is_good_val("b axis on gray", 0.0, b, 0.001)?;
    h.is_good_val("Gray value", l, lv, 0.01)
}

/// C: `CheckOutGray`. Transforms Lab (L, 0, 0) to one gray byte and checks the byte is `g` within 1.
pub fn check_out_gray(h: &mut Harness, x: &Transform, l: f64, g: u8) -> TestResult {
    let mut out = [0u8; 1];
    x.apply(&lab_bytes(l, 0.0, 0.0), &mut out, 1);
    h.is_good_val("Gray value", g as f64, out[0] as f64, 1.0)
}

/// C: `CheckInputGray`. Gamma 2.2 gray to Lab, with known values from the C test.
pub fn check_input_gray(h: &mut Harness) -> TestResult {
    let gray = create_gray22(&h.ctx)?;
    let lab = lab4(h)?;
    let x = err(Transform::new(
        &h.ctx,
        &gray,
        TYPE_GRAY_8,
        Some(&lab),
        TYPE_Lab_DBL,
        INTENT_RELATIVE_COLORIMETRIC,
        0,
    ))?;
    check_gray(h, &x, 0, 0.0)?;
    check_gray(h, &x, 125, 52.768)?;
    check_gray(h, &x, 200, 81.069)?;
    check_gray(h, &x, 255, 100.0)
}

/// C: `CheckLabInputGray`. Lab-PCS gray profile to Lab, with the known values from the C test.
pub fn check_lab_input_gray(h: &mut Harness) -> TestResult {
    let gray = create_gray_lab(&h.ctx)?;
    let lab = lab4(h)?;
    let x = err(Transform::new(
        &h.ctx,
        &gray,
        TYPE_GRAY_8,
        Some(&lab),
        TYPE_Lab_DBL,
        INTENT_RELATIVE_COLORIMETRIC,
        0,
    ))?;
    check_gray(h, &x, 0, 0.0)?;
    check_gray(h, &x, 125, 49.019)?;
    check_gray(h, &x, 200, 78.431)?;
    check_gray(h, &x, 255, 100.0)
}

/// C: `CheckOutputGray`. Lab to gamma 2.2 gray, at four points.
pub fn check_output_gray(h: &mut Harness) -> TestResult {
    let gray = create_gray22(&h.ctx)?;
    let lab = lab4(h)?;
    let x = err(Transform::new(
        &h.ctx,
        &lab,
        TYPE_Lab_DBL,
        Some(&gray),
        TYPE_GRAY_8,
        INTENT_RELATIVE_COLORIMETRIC,
        0,
    ))?;
    check_out_gray(h, &x, 0.0, 0)?;
    check_out_gray(h, &x, 100.0, 255)?;
    check_out_gray(h, &x, 20.0, 52)?;
    check_out_gray(h, &x, 50.0, 118)
}

/// C: `CheckLabOutputGray`. Lab to Lab-PCS gray. `L = i` must give `floor(i * 255 / 100 + 0.5)`.
pub fn check_lab_output_gray(h: &mut Harness) -> TestResult {
    let gray = create_gray_lab(&h.ctx)?;
    let lab = lab4(h)?;
    let x = err(Transform::new(
        &h.ctx,
        &lab,
        TYPE_Lab_DBL,
        Some(&gray),
        TYPE_GRAY_8,
        INTENT_RELATIVE_COLORIMETRIC,
        0,
    ))?;
    check_out_gray(h, &x, 0.0, 0)?;
    check_out_gray(h, &x, 100.0, 255)?;
    for i in 0..100 {
        let g = floor((i as f64) * 255.0 / 100.0 + 0.5) as u8;
        check_out_gray(h, &x, i as f64, g)?;
    }
    Ok(())
}

/// C: `CheckV4gamma`. Writes a two-entry GrayTRC into a V4.3 profile.
/// PORT: C writes `v4gamma.icc` and removes it. The port saves to memory instead (no file I/O in core).
pub fn check_v4gamma(h: &mut Harness) -> TestResult {
    let curve = err(ToneCurve::build_tabulated16(&h.ctx, &[0, 0xffff]))?;
    let mut p = Profile::placeholder(&h.ctx);
    p.set_version(4.3);
    err(p.write_tag(TagSig::GRAY_TRC, Some(TagValue::Curve(curve))))?;
    save_bytes(&p).map(|_| ())
}

/// C: `CheckFloatNULLxform`. A float identity made with `cmsFLAGS_NULLTRANSFORM` and no profiles.
/// PORT: the Rust API takes profiles by reference, so a placeholder profile stands in for the NULL ones. The
/// NULL-transform branch returns before any profile is read (C `cmsCreateExtendedTransform` does the same).
pub fn check_float_null_xform(h: &mut Harness) -> TestResult {
    let p = Profile::placeholder(&h.ctx);
    let x = err(Transform::new(
        &h.ctx,
        &p,
        TYPE_GRAY_FLT,
        Some(&p),
        TYPE_GRAY_FLT,
        INTENT_PERCEPTUAL,
        FLAGS_NULLTRANSFORM,
    ))?;
    let input: [f32; 10] = [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0];
    let inb = f32_bytes(&input);
    let mut outb = [0u8; 40];
    x.apply(&inb, &mut outb, 10);
    for (i, want) in input.iter().enumerate() {
        let got = f32::from_ne_bytes(outb[4 * i..4 * i + 4].try_into().unwrap());
        h.is_good_val("float nullxform", *want as f64, got as f64, 0.001)?;
    }
    Ok(())
}

/// C: `CheckRemoveTag`. Writes a `DeviceMfgDesc` MLU, then deletes it with a NULL write.
/// PORT: also checks that the tag is gone afterwards. C only checks the write return values.
pub fn check_remove_tag(h: &mut Harness) -> TestResult {
    let mut p = err(create_srgb_profile(&h.ctx))?;
    let mut mlu = Mlu::alloc(1);
    if !mlu.set_ascii(b"en", b"US", b"bar") {
        return Err("cmsMLUsetASCII failed".into());
    }
    err(p.write_tag(TagSig::DEVICE_MFG_DESC, Some(TagValue::Mlu(mlu))))?;
    err(p.write_tag(TagSig::DEVICE_MFG_DESC, None))?;
    if p.is_tag(TagSig::DEVICE_MFG_DESC) {
        return Err("tag still present after cmsWriteTag(NULL)".into());
    }
    Ok(())
}

/// C: `CheckPlanar8opt`. Creates (and drops) a planar 8-bit transform. Creation must succeed.
pub fn check_planar8opt(h: &mut Harness) -> TestResult {
    let above = create_above_rgb(&h.ctx)?;
    let srgb = err(create_srgb_profile(&h.ctx))?;
    err(Transform::new(
        &h.ctx,
        &srgb,
        TYPE_RGB_8_PLANAR,
        Some(&above),
        TYPE_RGB_8_PLANAR,
        INTENT_PERCEPTUAL,
        0,
    ))?;
    Ok(())
}

/// C: `CheckPlanarFloat2int`. Runs planar float to planar 16-bit on 4 pixels.
/// PORT: C discards the output. The port also checks that each planar sample equals the interleaved result for
/// the same pixel.
pub fn check_planar_float2int(h: &mut Harness) -> TestResult {
    let srgb = err(create_srgb_profile(&h.ctx))?;
    let x = err(Transform::new(
        &h.ctx,
        &srgb,
        TYPE_RGB_FLT_PLANAR,
        Some(&srgb),
        TYPE_RGB_16_PLANAR,
        INTENT_PERCEPTUAL,
        0,
    ))?;
    let inb = f32_bytes(&PLANAR_FLOAT_INPUT);
    let mut outb = [0u8; 24];
    x.apply(&inb, &mut outb, 4);

    let chunky = err(Transform::new(
        &h.ctx,
        &srgb,
        TYPE_RGB_FLT,
        Some(&srgb),
        TYPE_RGB_16,
        INTENT_PERCEPTUAL,
        0,
    ))?;
    for p in 0..4 {
        let mut px = [0u8; 12];
        for c in 0..3 {
            px[4 * c..4 * c + 4].copy_from_slice(&PLANAR_FLOAT_INPUT[c * 4 + p].to_ne_bytes());
        }
        let mut o = [0u8; 6];
        chunky.apply(&px, &mut o, 1);
        for c in 0..3 {
            let want = u16::from_ne_bytes([o[2 * c], o[2 * c + 1]]);
            let k = (c * 4 + p) * 2;
            let got = u16::from_ne_bytes([outb[k], outb[k + 1]]);
            if want != got {
                return Err(format!("planar pixel {p} channel {c}: interleaved {want:#06x}, planar {got:#06x}"));
            }
        }
    }
    Ok(())
}

/// C: `CheckProofingIntersection`. Gamut check and soft-proof with a NULL output profile must create.
pub fn check_proofing_intersection(h: &mut Harness) -> TestResult {
    let hnd1 = err(create_srgb_profile(&h.ctx))?;
    let hnd2 = create_above_rgb(&h.ctx)?;
    let null = err(create_null_profile(&h.ctx))?;
    err(Transform::new_proofing(
        &h.ctx,
        &hnd1,
        TYPE_RGB_FLT,
        &null,
        TYPE_GRAY_FLT,
        &hnd2,
        INTENT_ABSOLUTE_COLORIMETRIC,
        INTENT_ABSOLUTE_COLORIMETRIC,
        FLAGS_GAMUTCHECK | FLAGS_SOFTPROOFING,
    ))?;
    Ok(())
}

/// C: `CheckProofingXFORMFloat`. Soft-proof of AboveRGB float, which must be an identity.
pub fn check_proofing_xform_float(h: &mut Harness) -> TestResult {
    let above = create_above_rgb(&h.ctx)?;
    let x = err(Transform::new_proofing(
        &h.ctx,
        &above,
        TYPE_RGB_FLT,
        &above,
        TYPE_RGB_FLT,
        &above,
        INTENT_RELATIVE_COLORIMETRIC,
        INTENT_RELATIVE_COLORIMETRIC,
        FLAGS_SOFTPROOFING,
    ))?;
    check_float_linear(h, &x, 3)
}

/// C: `CheckProofingXFORM16`. Same as the float check on 16 bits, with `cmsFLAGS_NOCACHE`.
pub fn check_proofing_xform16(h: &mut Harness) -> TestResult {
    let above = create_above_rgb(&h.ctx)?;
    let x = err(Transform::new_proofing(
        &h.ctx,
        &above,
        TYPE_RGB_16,
        &above,
        TYPE_RGB_16,
        &above,
        INTENT_RELATIVE_COLORIMETRIC,
        INTENT_RELATIVE_COLORIMETRIC,
        FLAGS_SOFTPROOFING | FLAGS_NOCACHE,
    ))?;
    check_16bit_linear(&x, 3)
}

/// C: `CheckGamutCheck`. The gamut check of a profile against itself must be an identity on float and 16 bits.
/// The 16-bit case proofs against sRGB, which is only checked for the identity on in-gamut values.
pub fn check_gamut_check(h: &mut Harness) -> TestResult {
    h.ctx.set_alarm_codes(&GAMUT_CHECK_ALARMS);
    let srgb = err(create_srgb_profile(&h.ctx))?;
    let above = create_above_rgb(&h.ctx)?;

    h.sub_test("Gamut check on floating point");
    let x = err(Transform::new_proofing(
        &h.ctx,
        &above,
        TYPE_RGB_FLT,
        &above,
        TYPE_RGB_FLT,
        &above,
        INTENT_RELATIVE_COLORIMETRIC,
        INTENT_RELATIVE_COLORIMETRIC,
        FLAGS_GAMUTCHECK,
    ))?;
    if check_float_linear(h, &x, 3).is_err() {
        return Err("Gamut check on same profile failed".into());
    }

    h.sub_test("Gamut check on 16 bits");
    let x = err(Transform::new_proofing(
        &h.ctx,
        &above,
        TYPE_RGB_16,
        &above,
        TYPE_RGB_16,
        &srgb,
        INTENT_RELATIVE_COLORIMETRIC,
        INTENT_RELATIVE_COLORIMETRIC,
        FLAGS_GAMUTCHECK,
    ))?;
    check_16bit_linear(&x, 3)
}

/// C: `CheckGamutCheckFloats`. Lab to 8-bit gray with the gamut alarm. In-gamut gives 0. Out-of-gamut gives 0x0f.
/// PORT: C reports the two mismatches with `Fail()`, but `Check()` only looks at the return value, which is always 1.
/// The port returns `Err`, so the check fails as its author intended. The differential test compares the C reason
/// buffer to this verdict.
pub fn check_gamut_check_floats(h: &mut Harness) -> TestResult {
    let lab = lab4(h)?;
    let null = err(create_null_profile(&h.ctx))?;
    let srgb = err(create_srgb_profile(&h.ctx))?;
    let x = err(Transform::new_proofing(
        &h.ctx,
        &lab,
        TYPE_Lab_DBL,
        &null,
        TYPE_GRAY_8,
        &srgb,
        INTENT_RELATIVE_COLORIMETRIC,
        INTENT_ABSOLUTE_COLORIMETRIC,
        FLAGS_GAMUTCHECK,
    ))?;
    h.ctx.set_alarm_codes(&GAMUT_FLOATS_ALARMS);

    let mut gamut = [0u8; 1];
    x.apply(&lab_bytes(50.0, -125.0, 125.0), &mut gamut, 1);
    if gamut[0] != 0x0f {
        return Err("Gamut check not good".into());
    }
    x.apply(&lab_bytes(50.0, -10.0, 12.0), &mut gamut, 1);
    if gamut[0] != 0 {
        return Err("Gamut check zero".into());
    }
    Ok(())
}
