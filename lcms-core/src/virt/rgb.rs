//! Virtual RGB profiles. C: `cmsCreateRGBProfile(THR)`, `Build_sRGBGamma`, `cmsCreate_sRGBProfile(THR)`
//! (src/cmsvirt.c). Unit: virt-rgb-srgb.
//!
//! The C `ContextID` is the `&Context` argument. The non-THR wrappers are dropped (pass a default context).
//! The creation date comes from the `*_with_clock` variants; the clock-less variants use the zero date
//! (see DIVERGENCE(io0-profile-struct)).
use crate::context::Context;
use crate::error::{Error, ErrorCode, Result};
use crate::gamma::ToneCurve;
use crate::io::Clock;
use crate::named::codec::WChar;
use crate::named::Mlu;
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, ProfileClassSig, TagSig, INTENT_PERCEPTUAL};
use crate::tagtypes::TagValue;
use crate::types::{CieXyY, CieXyYTriple, CieXyz};
use crate::wtpnt::{adaptation_matrix, build_rgb2xyz_transfer_matrix, d50_xyz};
use alloc::vec::Vec;

fn wide(s: &str) -> Vec<WChar> {
    s.chars().map(|c| c as WChar).collect()
}

/// C: static `SetTextTags` (cmsvirt.c): description plus the "No copyright" tag.
// `virt::common` may provide a shared copy; this private one keeps the unit self-contained.
fn set_text_tags(p: &mut Profile, description: &str) -> Result<()> {
    let mut d = Mlu::alloc(1);
    let mut c = Mlu::alloc(1);
    if !d.set_wide(b"en", b"US", &wide(description)) || !c.set_wide(b"en", b"US", &wide("No copyright, use freely")) {
        return Err(Error::new(ErrorCode::Internal, "SetTextTags: MLU allocation failed"));
    }
    p.write_tag(TagSig::PROFILE_DESCRIPTION, Some(TagValue::Mlu(d)))?;
    p.write_tag(TagSig::COPYRIGHT, Some(TagValue::Mlu(c)))?;
    Ok(())
}

/// C: `cmsCreateRGBProfileTHR`, on a caller-made placeholder. Tags are written in the C order
/// (note Red, Blue, Green colorants). Equal TRC *identity* (same reference) becomes a link tag.
pub fn create_rgb_profile_with(
    mut p: Profile,
    white_point: Option<&CieXyY>,
    primaries: Option<&CieXyYTriple>,
    transfer_function: Option<[&ToneCurve; 3]>,
) -> Result<Profile> {
    p.set_version(4.4);
    p.set_device_class(ProfileClassSig::DISPLAY);
    p.set_color_space(ColorSpaceSig::RGB);
    p.set_pcs(ColorSpaceSig::XYZ);
    p.set_header_rendering_intent(INTENT_PERCEPTUAL);

    set_text_tags(&mut p, "RGB built-in")?;

    if let Some(wp) = white_point {
        p.write_tag(TagSig::MEDIA_WHITE_POINT, Some(TagValue::Xyz(d50_xyz())))?;

        let wp_xyz: CieXyz = crate::pcs::lab::xyy_to_xyz(wp);
        let chad = adaptation_matrix(None, &wp_xyz, &d50_xyz())
            .ok_or_else(|| Error::new(ErrorCode::Internal, "cmsAdaptationMatrix failed"))?;
        let mut v = Vec::with_capacity(9);
        for r in 0..3 {
            for c in 0..3 {
                v.push(chad.0[r].0[c]);
            }
        }
        p.write_tag(TagSig::CHROMATIC_ADAPTATION, Some(TagValue::F64Array(v)))?;
    }

    if let (Some(wp), Some(prim)) = (white_point, primaries) {
        let max_white = CieXyY { x: wp.x, y: wp.y, Y: 1.0 };
        let m = build_rgb2xyz_transfer_matrix(&max_white, prim)
            .ok_or_else(|| Error::new(ErrorCode::Internal, "cmsBuildRGB2XYZtransferMatrix failed"))?;
        let col = |i: usize| CieXyz { X: m.0[0].0[i], Y: m.0[1].0[i], Z: m.0[2].0[i] };
        p.write_tag(TagSig::RED_COLORANT, Some(TagValue::Xyz(col(0))))?;
        p.write_tag(TagSig::BLUE_COLORANT, Some(TagValue::Xyz(col(2))))?;
        p.write_tag(TagSig::GREEN_COLORANT, Some(TagValue::Xyz(col(1))))?;
    }

    if let Some(tf) = transfer_function {
        p.write_tag(TagSig::RED_TRC, Some(TagValue::Curve(tf[0].clone())))?;
        if core::ptr::eq(tf[1], tf[0]) {
            p.link_tag(TagSig::GREEN_TRC, TagSig::RED_TRC)?;
        } else {
            p.write_tag(TagSig::GREEN_TRC, Some(TagValue::Curve(tf[1].clone())))?;
        }
        if core::ptr::eq(tf[2], tf[0]) {
            p.link_tag(TagSig::BLUE_TRC, TagSig::RED_TRC)?;
        } else {
            p.write_tag(TagSig::BLUE_TRC, Some(TagValue::Curve(tf[2].clone())))?;
        }
    }

    if let Some(prim) = primaries {
        p.write_tag(TagSig::CHROMATICITY, Some(TagValue::Chromaticity(*prim)))?;
    }
    Ok(p)
}

/// C: `cmsCreateRGBProfileTHR`, zero creation date.
pub fn create_rgb_profile(
    ctx: &Context,
    white_point: Option<&CieXyY>,
    primaries: Option<&CieXyYTriple>,
    transfer_function: Option<[&ToneCurve; 3]>,
) -> Result<Profile> {
    create_rgb_profile_with(Profile::placeholder(ctx), white_point, primaries, transfer_function)
}

/// C: `cmsCreateRGBProfileTHR`, creation date from `clock`.
pub fn create_rgb_profile_with_clock(
    ctx: &Context,
    clock: &dyn Clock,
    white_point: Option<&CieXyY>,
    primaries: Option<&CieXyYTriple>,
    transfer_function: Option<[&ToneCurve; 3]>,
) -> Result<Profile> {
    create_rgb_profile_with(Profile::placeholder_with_clock(ctx, clock), white_point, primaries, transfer_function)
}

/// C: static `Build_sRGBGamma`. Parametric type 4 with the exact C constant expressions.
pub fn build_srgb_gamma(ctx: &Context) -> Result<ToneCurve> {
    let params = [2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045];
    ToneCurve::build_parametric(ctx, 4, &params)
}

fn srgb_with(ctx: &Context, p: Profile) -> Result<Profile> {
    let d65 = CieXyY { x: 0.3127, y: 0.3290, Y: 1.0 };
    let rec709 = CieXyYTriple {
        Red: CieXyY { x: 0.6400, y: 0.3300, Y: 1.0 },
        Green: CieXyY { x: 0.3000, y: 0.6000, Y: 1.0 },
        Blue: CieXyY { x: 0.1500, y: 0.0600, Y: 1.0 },
    };
    let g = build_srgb_gamma(ctx)?;
    let mut prof = create_rgb_profile_with(p, Some(&d65), Some(&rec709), Some([&g, &g, &g]))?;
    set_text_tags(&mut prof, "sRGB built-in")?;
    Ok(prof)
}

/// C: `cmsCreate_sRGBProfileTHR`, zero creation date.
pub fn create_srgb_profile(ctx: &Context) -> Result<Profile> {
    srgb_with(ctx, Profile::placeholder(ctx))
}

/// C: `cmsCreate_sRGBProfileTHR`, creation date from `clock`.
pub fn create_srgb_profile_with_clock(ctx: &Context, clock: &dyn Clock) -> Result<Profile> {
    srgb_with(ctx, Profile::placeholder_with_clock(ctx, clock))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_has_expected_tags() {
        let ctx = Context::default();
        let p = create_srgb_profile(&ctx).unwrap();
        assert!((p.version() - 4.4).abs() < 1e-9);
        assert!(p.tag_count() >= 10);
    }
}
