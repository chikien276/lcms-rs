//! Sampled-CLUT virtual profiles: ink-limiting CMYK devicelink and the BCHSW abstract profile.
//! C: `InkLimitingSampler`, `cmsCreateInkLimitingDeviceLinkTHR`, `bchswSampler`, `BCHSWADJUSTS`,
//! `cmsCreateBCHSWabstractProfileTHR` (src/cmsvirt.c). Unit: virt-sampled-clut.
//!
//! The C `ContextID` is the `&Context` argument and the non-THR wrappers are dropped. Each creator has a
//! clock-less variant (zero creation date) and a `_with_clock` variant.
use crate::context::Context;
use crate::error::Result;
use crate::fixed::quick_saturate_word;
use crate::io::Clock;
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::pcs::delta::{lab_to_lch, lch_to_lab};
use crate::pcs::lab::{float_to_lab_encoded, lab_encoded_to_float, lab_to_xyz, xyy_to_xyz, xyz_to_lab};
use crate::pcs::spaces::channels_of_color_space;
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, ProfileClassSig, TagSig, INTENT_PERCEPTUAL};
use crate::tagtypes::TagValue;
use crate::types::{CieLCh, CieXyz};
use crate::virt::common::{set_seq_desc_tag, set_text_tags};
use crate::wtpnt::{d50_xyz, white_point_from_temp};

// ---- Ink limiting ----------------------------------------------------------------------------------

/// C: `InkLimitingSampler`. `limit` is the total ink limit in percent.
pub fn ink_limiting_sampler(input: &[u16], out: &mut [u16], limit: f64) {
    let ink_limit = limit * 655.35;

    let sum_cmy = input[0] as f64 + input[1] as f64 + input[2] as f64;
    let sum_cmyk = sum_cmy + input[3] as f64;

    let ratio = if sum_cmyk > ink_limit && sum_cmy > 0.0 {
        let r = 1.0 - ((sum_cmyk - ink_limit) / sum_cmy);
        if r < 0.0 {
            0.0
        } else {
            r
        }
    } else {
        1.0
    };

    out[0] = quick_saturate_word(input[0] as f64 * ratio);
    out[1] = quick_saturate_word(input[1] as f64 * ratio);
    out[2] = quick_saturate_word(input[2] as f64 * ratio);
    out[3] = input[3];
}

fn ink_limiting_with(mut p: Profile, color_space: ColorSpaceSig, limit: f64) -> Result<Profile> {
    if color_space != ColorSpaceSig::CMYK {
        return Err(cms_err!(ColorspaceCheck, "InkLimiting: Only CMYK currently supported"));
    }
    // C signals a range error and carries on with the clamped limit (NaN passes through unchanged).
    let mut limit = limit;
    if limit < 1.0 || limit > 400.0 {
        if limit < 1.0 {
            limit = 1.0;
        }
        if limit > 400.0 {
            limit = 400.0;
        }
    }

    p.set_version(4.4);
    p.set_device_class(ProfileClassSig::LINK);
    p.set_color_space(color_space);
    p.set_pcs(color_space);
    p.set_header_rendering_intent(INTENT_PERCEPTUAL);

    let ctx = p.ctx.clone();
    let mut lut = Pipeline::new(4, 4)?;
    let n_channels = channels_of_color_space(color_space) as u32;

    let mut clut = Stage::alloc_clut_16bit(&ctx, 17, n_channels, n_channels, None)?;
    let mut sampler = |i: &[u16], o: &mut [u16]| -> bool {
        ink_limiting_sampler(i, o, limit);
        true
    };
    if !clut.sample_clut_16bit(&mut sampler, 0) {
        return Err(cms_err!(Internal, "InkLimiting: CLUT sampling failed"));
    }

    lut.insert_stage(StageLoc::Begin, Stage::alloc_identity_curves(&ctx, n_channels)?)?;
    lut.insert_stage(StageLoc::End, clut)?;
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(&ctx, n_channels)?)?;

    set_text_tags(&mut p, "ink-limiting built-in")?;
    p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(lut)))?;
    set_seq_desc_tag(&mut p, "ink-limiting built-in")?;
    Ok(p)
}

/// C: `cmsCreateInkLimitingDeviceLinkTHR`, zero creation date. Only CMYK is supported; a limit outside
/// 1..=400 is clamped.
pub fn create_ink_limiting_device_link(ctx: &Context, color_space: ColorSpaceSig, limit: f64) -> Result<Profile> {
    ink_limiting_with(Profile::placeholder(ctx), color_space, limit)
}

/// C: `cmsCreateInkLimitingDeviceLinkTHR`, creation date from `clock`.
pub fn create_ink_limiting_device_link_with_clock(
    ctx: &Context,
    clock: &dyn Clock,
    color_space: ColorSpaceSig,
    limit: f64,
) -> Result<Profile> {
    ink_limiting_with(Profile::placeholder_with_clock(ctx, clock), color_space, limit)
}

// ---- BCHSW abstract profile ------------------------------------------------------------------------

/// C: `BCHSWADJUSTS`.
#[derive(Clone, Copy, Debug)]
pub struct BchswAdjusts {
    pub brightness: f64,
    pub contrast: f64,
    pub hue: f64,
    pub saturation: f64,
    pub adjust_wp: bool,
    pub wp_src: CieXyz,
    pub wp_dest: CieXyz,
}

/// C: `bchswSampler`.
pub fn bchsw_sampler(input: &[u16], out: &mut [u16], b: &BchswAdjusts) {
    let lab_in = lab_encoded_to_float(&[input[0], input[1], input[2]]);
    let lch_in = lab_to_lch(&lab_in);

    let lch_out = CieLCh {
        L: lch_in.L * b.contrast + b.brightness,
        C: lch_in.C + b.saturation,
        h: lch_in.h + b.hue,
    };
    let mut lab_out = lch_to_lab(&lch_out);

    if b.adjust_wp {
        let xyz = lab_to_xyz(Some(&b.wp_src), &lab_out);
        lab_out = xyz_to_lab(Some(&b.wp_dest), &xyz);
    }

    out[..3].copy_from_slice(&float_to_lab_encoded(&lab_out));
}

#[allow(clippy::too_many_arguments)]
fn bchsw_with(
    mut p: Profile,
    n_lut_points: u32,
    bright: f64,
    contrast: f64,
    hue: f64,
    saturation: f64,
    temp_src: u32,
    temp_dest: u32,
) -> Result<Profile> {
    let mut b = BchswAdjusts {
        brightness: bright,
        contrast,
        hue,
        saturation,
        adjust_wp: false,
        wp_src: CieXyz::default(),
        wp_dest: CieXyz::default(),
    };
    if temp_src != temp_dest {
        b.adjust_wp = true;
        // DIVERGENCE(virt-sampled-clut): C ignores the result and reads an uninitialized white point on failure; here it is an error.
        b.wp_src = xyy_to_xyz(&white_point_from_temp(temp_src as f64)?);
        b.wp_dest = xyy_to_xyz(&white_point_from_temp(temp_dest as f64)?);
    }

    p.set_device_class(ProfileClassSig::ABSTRACT);
    p.set_color_space(ColorSpaceSig::LAB);
    p.set_pcs(ColorSpaceSig::LAB);
    p.set_header_rendering_intent(INTENT_PERCEPTUAL);

    let ctx = p.ctx.clone();
    let mut pipeline = Pipeline::new(3, 3)?;
    let mut clut = Stage::alloc_clut_16bit(&ctx, n_lut_points, 3, 3, None)?;
    let mut sampler = |i: &[u16], o: &mut [u16]| -> bool {
        bchsw_sampler(i, o, &b);
        true
    };
    if !clut.sample_clut_16bit(&mut sampler, 0) {
        return Err(cms_err!(Internal, "BCHSW: CLUT sampling failed"));
    }
    pipeline.insert_stage(StageLoc::End, clut)?;

    set_text_tags(&mut p, "BCHS built-in")?;
    p.write_tag(TagSig::MEDIA_WHITE_POINT, Some(TagValue::Xyz(d50_xyz())))?;
    p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(pipeline)))?;
    Ok(p)
}

/// C: `cmsCreateBCHSWabstractProfileTHR`, zero creation date. Temperatures are in Kelvin; when they differ the
/// white point is moved from `temp_src` to `temp_dest`. `Err` if a temperature is outside 4000..=25000.
pub fn create_bchsw_abstract_profile(
    ctx: &Context,
    n_lut_points: u32,
    bright: f64,
    contrast: f64,
    hue: f64,
    saturation: f64,
    temp_src: u32,
    temp_dest: u32,
) -> Result<Profile> {
    bchsw_with(Profile::placeholder(ctx), n_lut_points, bright, contrast, hue, saturation, temp_src, temp_dest)
}

/// C: `cmsCreateBCHSWabstractProfileTHR`, creation date from `clock`.
pub fn create_bchsw_abstract_profile_with_clock(
    ctx: &Context,
    clock: &dyn Clock,
    n_lut_points: u32,
    bright: f64,
    contrast: f64,
    hue: f64,
    saturation: f64,
    temp_src: u32,
    temp_dest: u32,
) -> Result<Profile> {
    bchsw_with(
        Profile::placeholder_with_clock(ctx, clock),
        n_lut_points,
        bright,
        contrast,
        hue,
        saturation,
        temp_src,
        temp_dest,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ink_sampler_passthrough_and_limit() {
        let mut o = [0u16; 4];
        ink_limiting_sampler(&[100, 100, 100, 100], &mut o, 400.0);
        assert_eq!(o, [100, 100, 100, 100]);
        ink_limiting_sampler(&[65535, 65535, 65535, 65535], &mut o, 100.0);
        assert_eq!(o[3], 65535);
        assert_eq!(o[0], 0);
    }

    #[test]
    fn ink_rejects_non_cmyk_and_builds() {
        let ctx = Context::default();
        assert!(create_ink_limiting_device_link(&ctx, ColorSpaceSig::RGB, 100.0).is_err());
        assert!(create_ink_limiting_device_link(&ctx, ColorSpaceSig::CMYK, 1000.0).is_ok());
    }

    #[test]
    fn bchsw_bad_temp_is_err() {
        let ctx = Context::default();
        assert!(create_bchsw_abstract_profile(&ctx, 9, 0.0, 1.0, 0.0, 0.0, 3000, 5000).is_err());
        assert!(create_bchsw_abstract_profile(&ctx, 9, 0.0, 1.0, 0.0, 0.0, 5000, 6500).is_ok());
    }
}
