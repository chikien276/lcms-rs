//! Simple virtual profiles: Gray display, linearization devicelink, Lab v2, Lab v4, XYZ and NULL.
//! C: `cmsCreateGrayProfileTHR`, `cmsCreateLinearizationDeviceLinkTHR`, `cmsCreateLab2ProfileTHR`,
//! `cmsCreateLab4ProfileTHR`, `cmsCreateXYZProfileTHR`, `cmsCreateNULLProfileTHR` (src/cmsvirt.c).
//! Unit: virt-common-simple.
//!
//! The C `ContextID` is the `&Context` argument and the non-THR wrappers are dropped. Each creator has a
//! clock-less variant (zero creation date, see DIVERGENCE(io0-profile-struct) in `profile`) and a
//! `_with_clock` variant. The Lab and XYZ creators build on the RGB placeholder (`create_rgb_profile_with`)
//! exactly as C does, so tags are written in the same order.
use crate::context::Context;
use crate::error::Result;
use crate::gamma::ToneCurve;
use crate::io::Clock;
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::pcs::lab::xyy_to_xyz;
use crate::pcs::spaces::channels_of_color_space;
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, ProfileClassSig, TagSig, INTENT_PERCEPTUAL};
use crate::tagtypes::TagValue;
use crate::types::CieXyY;
use crate::virt::common::{set_seq_desc_tag, set_text_tags};
use crate::virt::rgb::create_rgb_profile_with;
use crate::wtpnt::{d50_xyy, d50_xyz};

/// C: `cmsMAXCHANNELS`. `cmsPipelineAlloc` rejects channel counts at or above this value.
const MAX_CHANNELS: i32 = 16;

// ---- Gray display profile --------------------------------------------------------------------------

/// C: `cmsCreateGrayProfileTHR` on a caller-made placeholder. Tags: description, optional white point
/// (xyY converted to XYZ), optional gray TRC.
fn gray_with(mut p: Profile, white_point: Option<&CieXyY>, transfer: Option<&ToneCurve>) -> Result<Profile> {
    p.set_version(4.4);
    p.set_device_class(ProfileClassSig::DISPLAY);
    p.set_color_space(ColorSpaceSig::GRAY);
    p.set_pcs(ColorSpaceSig::XYZ);
    p.set_header_rendering_intent(INTENT_PERCEPTUAL);

    set_text_tags(&mut p, "gray built-in")?;

    if let Some(wp) = white_point {
        p.write_tag(TagSig::MEDIA_WHITE_POINT, Some(TagValue::Xyz(xyy_to_xyz(wp))))?;
    }
    if let Some(tf) = transfer {
        p.write_tag(TagSig::GRAY_TRC, Some(TagValue::Curve(tf.clone())))?;
    }
    Ok(p)
}

/// C: `cmsCreateGrayProfileTHR`, zero creation date.
pub fn create_gray_profile(
    ctx: &Context,
    white_point: Option<&CieXyY>,
    transfer: Option<&ToneCurve>,
) -> Result<Profile> {
    gray_with(Profile::placeholder(ctx), white_point, transfer)
}

/// C: `cmsCreateGrayProfileTHR`, creation date from `clock`.
pub fn create_gray_profile_with_clock(
    ctx: &Context,
    clock: &dyn Clock,
    white_point: Option<&CieXyY>,
    transfer: Option<&ToneCurve>,
) -> Result<Profile> {
    gray_with(Profile::placeholder_with_clock(ctx, clock), white_point, transfer)
}

// ---- Linearization devicelink ----------------------------------------------------------------------

/// C: `cmsCreateLinearizationDeviceLinkTHR` on a caller-made placeholder. The AToB0 pipeline holds one
/// curve set with `nChannels` curves, where `nChannels` comes from `cmsChannelsOfColorSpace`.
///
/// C reads `nChannels` curves from the caller's array and trusts that the array is that long. A shorter
/// array is out-of-bounds in C, so here `curves.len() < nChannels` is an error (DIVERGENCE(virt-common-simple)).
/// A longer array is accepted and only its first `nChannels` entries are used, as in C. A color space with
/// no usable channel count is an error; C returns NULL for it.
fn linearization_with(mut p: Profile, color_space: ColorSpaceSig, curves: &[ToneCurve]) -> Result<Profile> {
    p.set_version(4.4);
    p.set_device_class(ProfileClassSig::LINK);
    p.set_color_space(color_space);
    p.set_pcs(color_space);
    p.set_header_rendering_intent(INTENT_PERCEPTUAL);

    let n = channels_of_color_space(color_space);
    if n <= 0 || n >= MAX_CHANNELS {
        return Err(cms_err!(Range, "linearization: color space {:#x} has no usable channel count", color_space.0));
    }
    let n = n as u32;
    // DIVERGENCE(virt-common-simple): C reads past the end of a short curve array (UB). Reject it instead.
    if curves.len() < n as usize {
        return Err(cms_err!(Range, "linearization: expected {} curves, got {}", n, curves.len()));
    }
    let ctx = p.ctx.clone();
    let mut lut = Pipeline::new(n, n)?;
    lut.insert_stage(StageLoc::Begin, Stage::alloc_tone_curves(&ctx, n, Some(curves))?)?;

    set_text_tags(&mut p, "Linearization built-in")?;
    p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(lut)))?;
    set_seq_desc_tag(&mut p, "Linearization built-in")?;
    Ok(p)
}

/// C: `cmsCreateLinearizationDeviceLinkTHR`, zero creation date.
pub fn create_linearization_device_link(
    ctx: &Context,
    color_space: ColorSpaceSig,
    curves: &[ToneCurve],
) -> Result<Profile> {
    linearization_with(Profile::placeholder(ctx), color_space, curves)
}

/// C: `cmsCreateLinearizationDeviceLinkTHR`, creation date from `clock`.
pub fn create_linearization_device_link_with_clock(
    ctx: &Context,
    clock: &dyn Clock,
    color_space: ColorSpaceSig,
    curves: &[ToneCurve],
) -> Result<Profile> {
    linearization_with(Profile::placeholder_with_clock(ctx, clock), color_space, curves)
}

// ---- Abstract Lab v2 and v4 profiles ---------------------------------------------------------------

/// The white point tag value for the Lab creators: D50 when absent, else the xyY argument as XYZ.
fn lab_white_point(white_point: Option<&CieXyY>) -> crate::types::CieXyz {
    match white_point {
        None => d50_xyz(),
        Some(wp) => xyy_to_xyz(wp),
    }
}

/// C: `cmsCreateLab2ProfileTHR` on a caller-made placeholder. Built on an RGB profile with no optional
/// arguments (so it has the "RGB built-in" description, which is then overwritten), then version 2.1,
/// an abstract Lab profile, a white point, the text tags, and an identity 3-channel CLUT as AToB0.
fn lab2_with(ctx: &Context, placeholder: Profile, white_point: Option<&CieXyY>) -> Result<Profile> {
    let xyz = lab_white_point(white_point);
    let mut p = create_rgb_profile_with(placeholder, None, None, None)?;

    p.set_version(2.1);
    p.set_device_class(ProfileClassSig::ABSTRACT);
    p.set_color_space(ColorSpaceSig::LAB);
    p.set_pcs(ColorSpaceSig::LAB);

    p.write_tag(TagSig::MEDIA_WHITE_POINT, Some(TagValue::Xyz(xyz)))?;
    set_text_tags(&mut p, "Lab identity built-in")?;

    // An identity LUT is all we need.
    let mut lut = Pipeline::new(3, 3)?;
    lut.insert_stage(StageLoc::Begin, Stage::alloc_identity_clut(ctx, 3)?)?;
    p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(lut)))?;
    Ok(p)
}

/// C: `cmsCreateLab2ProfileTHR`, zero creation date.
pub fn create_lab2_profile(ctx: &Context, white_point: Option<&CieXyY>) -> Result<Profile> {
    lab2_with(ctx, Profile::placeholder(ctx), white_point)
}

/// C: `cmsCreateLab2ProfileTHR`, creation date from `clock`.
pub fn create_lab2_profile_with_clock(
    ctx: &Context,
    clock: &dyn Clock,
    white_point: Option<&CieXyY>,
) -> Result<Profile> {
    lab2_with(ctx, Profile::placeholder_with_clock(ctx, clock), white_point)
}

/// C: `cmsCreateLab4ProfileTHR` on a caller-made placeholder. Same construction as Lab v2, but version
/// 4.4 and an identity set of 3 curves as AToB0 (not a CLUT).
fn lab4_with(ctx: &Context, placeholder: Profile, white_point: Option<&CieXyY>) -> Result<Profile> {
    let xyz = lab_white_point(white_point);
    let mut p = create_rgb_profile_with(placeholder, None, None, None)?;

    p.set_version(4.4);
    p.set_device_class(ProfileClassSig::ABSTRACT);
    p.set_color_space(ColorSpaceSig::LAB);
    p.set_pcs(ColorSpaceSig::LAB);

    p.write_tag(TagSig::MEDIA_WHITE_POINT, Some(TagValue::Xyz(xyz)))?;
    set_text_tags(&mut p, "Lab identity built-in")?;

    // An empty LUT is all we need.
    let mut lut = Pipeline::new(3, 3)?;
    lut.insert_stage(StageLoc::Begin, Stage::alloc_identity_curves(ctx, 3)?)?;
    p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(lut)))?;
    Ok(p)
}

/// C: `cmsCreateLab4ProfileTHR`, zero creation date.
pub fn create_lab4_profile(ctx: &Context, white_point: Option<&CieXyY>) -> Result<Profile> {
    lab4_with(ctx, Profile::placeholder(ctx), white_point)
}

/// C: `cmsCreateLab4ProfileTHR`, creation date from `clock`.
pub fn create_lab4_profile_with_clock(
    ctx: &Context,
    clock: &dyn Clock,
    white_point: Option<&CieXyY>,
) -> Result<Profile> {
    lab4_with(ctx, Profile::placeholder_with_clock(ctx, clock), white_point)
}

// ---- Abstract XYZ profile --------------------------------------------------------------------------

/// C: `cmsCreateXYZProfileTHR` on a caller-made placeholder. Built on an RGB profile with the D50 xyY
/// white point (so it carries the media white point and the chromatic adaptation tag), then version 4.4,
/// an abstract XYZ profile, the text tags, and an identity set of 3 curves as AToB0.
fn xyz_with(ctx: &Context, placeholder: Profile) -> Result<Profile> {
    let mut p = create_rgb_profile_with(placeholder, Some(&d50_xyy()), None, None)?;

    p.set_version(4.4);
    p.set_device_class(ProfileClassSig::ABSTRACT);
    p.set_color_space(ColorSpaceSig::XYZ);
    p.set_pcs(ColorSpaceSig::XYZ);

    set_text_tags(&mut p, "XYZ identity built-in")?;

    // An identity LUT is all we need.
    let mut lut = Pipeline::new(3, 3)?;
    lut.insert_stage(StageLoc::Begin, Stage::alloc_identity_curves(ctx, 3)?)?;
    p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(lut)))?;
    Ok(p)
}

/// C: `cmsCreateXYZProfileTHR`, zero creation date.
pub fn create_xyz_profile(ctx: &Context) -> Result<Profile> {
    xyz_with(ctx, Profile::placeholder(ctx))
}

/// C: `cmsCreateXYZProfileTHR`, creation date from `clock`.
pub fn create_xyz_profile_with_clock(ctx: &Context, clock: &dyn Clock) -> Result<Profile> {
    xyz_with(ctx, Profile::placeholder_with_clock(ctx, clock))
}

// ---- NULL output profile ---------------------------------------------------------------------------

/// C: `cmsCreateNULLProfileTHR` on a caller-made placeholder. An output-class gray profile whose BToA0
/// pipeline maps Lab (3 channels) to L* (1 channel): a zero two-entry tabulated curve on each channel of
/// the first set, a 1x3 matrix {1, 0, 0} that picks L*, then the zero curve on the single output. The
/// white point is D50.
fn null_with(ctx: &Context, mut p: Profile) -> Result<Profile> {
    p.set_version(4.4);
    set_text_tags(&mut p, "NULL profile built-in")?;

    p.set_device_class(ProfileClassSig::OUTPUT);
    p.set_color_space(ColorSpaceSig::GRAY);
    p.set_pcs(ColorSpaceSig::LAB);

    let zero = ToneCurve::build_tabulated16(ctx, &[0u16, 0])?;
    let post = Stage::alloc_tone_curves(ctx, 3, Some(&[zero.clone(), zero.clone(), zero.clone()]))?;
    // C: PickLstarMatrix = { 1, 0, 0 }, one row by three columns.
    let pick = Stage::alloc_matrix(1, 3, &[1.0, 0.0, 0.0], None)?;
    let out = Stage::alloc_tone_curves(ctx, 1, Some(core::slice::from_ref(&zero)))?;

    let mut lut = Pipeline::new(3, 1)?;
    lut.insert_stage(StageLoc::End, post)?;
    lut.insert_stage(StageLoc::End, pick)?;
    lut.insert_stage(StageLoc::End, out)?;

    p.write_tag(TagSig::B_TO_A0, Some(TagValue::Lut(lut)))?;
    p.write_tag(TagSig::MEDIA_WHITE_POINT, Some(TagValue::Xyz(d50_xyz())))?;
    Ok(p)
}

/// C: `cmsCreateNULLProfileTHR`, zero creation date.
pub fn create_null_profile(ctx: &Context) -> Result<Profile> {
    null_with(ctx, Profile::placeholder(ctx))
}

/// C: `cmsCreateNULLProfileTHR`, creation date from `clock`.
pub fn create_null_profile_with_clock(ctx: &Context, clock: &dyn Clock) -> Result<Profile> {
    null_with(ctx, Profile::placeholder_with_clock(ctx, clock))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::FixedClock;
    use crate::sig::StageSig;
    use crate::types::DateTime;
    use alloc::sync::Arc;

    fn d65() -> CieXyY {
        CieXyY { x: 0.3127, y: 0.3290, Y: 1.0 }
    }

    fn clock_date() -> DateTime {
        DateTime { year: 2023, month: 11, day: 14, hours: 22, minutes: 13, seconds: 20 }
    }

    fn read(p: &Profile, sig: TagSig) -> Arc<TagValue> {
        p.read_tag(sig).unwrap().expect("tag present")
    }

    fn lut_stage_types(p: &Profile, sig: TagSig) -> alloc::vec::Vec<StageSig> {
        match &*read(p, sig) {
            TagValue::Lut(l) => l.stages().iter().map(|s| s.stage_type()).collect(),
            _ => panic!("expected a LUT tag"),
        }
    }

    #[test]
    fn gray_profile_header_and_tags() {
        let ctx = Context::default();
        let g = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
        let p = create_gray_profile(&ctx, Some(&d65()), Some(&g)).unwrap();
        assert!((p.version() - 4.4).abs() < 1e-9);
        assert_eq!(p.header.device_class, ProfileClassSig::DISPLAY);
        assert_eq!(p.header.color_space, ColorSpaceSig::GRAY);
        assert_eq!(p.header.pcs, ColorSpaceSig::XYZ);
        assert!(p.read_tag(TagSig::GRAY_TRC).unwrap().is_some());
        assert!(p.read_tag(TagSig::MEDIA_WHITE_POINT).unwrap().is_some());
        assert!(p.read_tag(TagSig::CHROMATIC_ADAPTATION).unwrap().is_none());
    }

    #[test]
    fn gray_profile_without_optional_args_has_no_wtpt_or_trc() {
        let ctx = Context::default();
        let p = create_gray_profile(&ctx, None, None).unwrap();
        assert!(p.read_tag(TagSig::GRAY_TRC).unwrap().is_none());
        assert!(p.read_tag(TagSig::MEDIA_WHITE_POINT).unwrap().is_none());
    }

    #[test]
    fn gray_wtpt_is_xyy_converted() {
        let ctx = Context::default();
        let p = create_gray_profile(&ctx, Some(&d65()), None).unwrap();
        match &*read(&p, TagSig::MEDIA_WHITE_POINT) {
            TagValue::Xyz(x) => {
                let want = xyy_to_xyz(&d65());
                assert_eq!((x.X, x.Y, x.Z), (want.X, want.Y, want.Z));
            }
            _ => panic!("wtpt must be XYZ"),
        }
    }

    #[test]
    fn linearization_builds_one_curve_set() {
        let ctx = Context::default();
        let curves: alloc::vec::Vec<ToneCurve> =
            (0..3).map(|i| ToneCurve::build_gamma(&ctx, 1.0 + i as f64).unwrap()).collect();
        let p = create_linearization_device_link(&ctx, ColorSpaceSig::RGB, &curves).unwrap();
        assert_eq!(p.header.device_class, ProfileClassSig::LINK);
        assert_eq!(lut_stage_types(&p, TagSig::A_TO_B0), [StageSig::CURVE_SET]);
        assert!(p.read_tag(TagSig::PROFILE_SEQUENCE_DESC).unwrap().is_some());
    }

    #[test]
    fn linearization_rejects_wrong_curve_count_and_unknown_space() {
        let ctx = Context::default();
        let g = ToneCurve::build_gamma(&ctx, 1.0).unwrap();
        assert!(create_linearization_device_link(&ctx, ColorSpaceSig::RGB, core::slice::from_ref(&g)).is_err());
        // A longer array is fine: only the first nChannels curves are used (as in C).
        let four = [g.clone(), g.clone(), g.clone(), g.clone()];
        assert!(create_linearization_device_link(&ctx, ColorSpaceSig::RGB, &four).is_ok());
        assert!(create_linearization_device_link(&ctx, ColorSpaceSig(0), core::slice::from_ref(&g)).is_err());
        assert!(create_linearization_device_link(&ctx, ColorSpaceSig::MCHF, core::slice::from_ref(&g)).is_err());
    }

    #[test]
    fn lab2_is_version_2_1_with_identity_clut() {
        let ctx = Context::default();
        let p = create_lab2_profile(&ctx, None).unwrap();
        assert!((p.version() - 2.1).abs() < 1e-9);
        assert_eq!(p.header.device_class, ProfileClassSig::ABSTRACT);
        assert_eq!(p.header.color_space, ColorSpaceSig::LAB);
        assert_eq!(lut_stage_types(&p, TagSig::A_TO_B0), [StageSig::C_LUT]);
        match &*read(&p, TagSig::MEDIA_WHITE_POINT) {
            TagValue::Xyz(x) => {
                let d50 = d50_xyz();
                assert_eq!((x.X, x.Y, x.Z), (d50.X, d50.Y, d50.Z));
            }
            _ => panic!("wtpt must be XYZ"),
        }
    }

    #[test]
    fn lab4_is_version_4_4_with_identity_curves() {
        let ctx = Context::default();
        let p = create_lab4_profile(&ctx, Some(&d65())).unwrap();
        assert!((p.version() - 4.4).abs() < 1e-9);
        assert_eq!(lut_stage_types(&p, TagSig::A_TO_B0), [StageSig::CURVE_SET]);
    }

    #[test]
    fn xyz_profile_has_adaptation_tag() {
        let ctx = Context::default();
        let p = create_xyz_profile(&ctx).unwrap();
        assert_eq!(p.header.color_space, ColorSpaceSig::XYZ);
        assert_eq!(p.header.pcs, ColorSpaceSig::XYZ);
        assert!(p.read_tag(TagSig::CHROMATIC_ADAPTATION).unwrap().is_some());
        assert_eq!(lut_stage_types(&p, TagSig::A_TO_B0), [StageSig::CURVE_SET]);
    }

    #[test]
    fn null_profile_pipeline_is_curve_matrix_curve() {
        let ctx = Context::default();
        let p = create_null_profile(&ctx).unwrap();
        assert_eq!(p.header.device_class, ProfileClassSig::OUTPUT);
        assert_eq!(p.header.color_space, ColorSpaceSig::GRAY);
        assert_eq!(p.header.pcs, ColorSpaceSig::LAB);
        assert_eq!(
            lut_stage_types(&p, TagSig::B_TO_A0),
            [StageSig::CURVE_SET, StageSig::MATRIX, StageSig::CURVE_SET]
        );
    }

    #[test]
    fn clock_variants_write_the_clock_date() {
        let ctx = Context::default();
        let clock = FixedClock(clock_date());
        let p = create_lab4_profile_with_clock(&ctx, &clock, None).unwrap();
        let bytes = p.save_to_vec(&clock).unwrap();
        // Header creation date is at bytes 24..36 (year, month, day, hours, minutes, seconds as u16 BE).
        assert_eq!(&bytes[24..26], &2023u16.to_be_bytes());
        assert_eq!(&bytes[26..28], &11u16.to_be_bytes());
        assert_eq!(&bytes[28..30], &14u16.to_be_bytes());
    }

    #[test]
    fn created_profiles_reopen() {
        let ctx = Context::default();
        for p in [
            create_lab2_profile(&ctx, None).unwrap(),
            create_lab4_profile(&ctx, None).unwrap(),
            create_xyz_profile(&ctx).unwrap(),
            create_null_profile(&ctx).unwrap(),
        ] {
            let bytes = p.save_to_vec(&FixedClock(DateTime::default())).unwrap();
            assert!(Profile::open_mem(&ctx, &bytes).is_ok());
        }
    }
}
