//! LUT readers: build a fresh pipeline for a profile used as input, output or devicelink.
//! C: `_cmsReadFloatInputTag`, `_cmsReadFloatOutputTag`, `_cmsReadFloatDevicelinkTag`,
//! `ChangeInterpolationToTrilinear`, `_cmsReadInputLUT`, `_cmsReadOutputLUT`, `_cmsReadDevicelinkLUT`
//! (src/cmsio1.c). Unit: io1-lut-readers.
//!
//! Every function returns `None` where C returns NULL. C inconsistencies are kept: the devicelink float fallback
//! to `DToB0` is returned without normalisation stages, and `Intent > 3` is NULL for a devicelink but means
//! "matrix shaper only" for input and output.
use crate::context::Context;
use crate::iccio::info::{DEVICE2PCS16, DEVICE2PCS_FLOAT, PCS2DEVICE16, PCS2DEVICE_FLOAT};
use crate::iccio::matsh::{
    build_gray_input_matrix_pipeline, build_gray_output_pipeline, build_rgb_input_matrix_shaper,
    build_rgb_output_matrix_shaper,
};
use crate::lut::{Pipeline, Stage, StageData, StageLoc};
use crate::profile::Profile;
use crate::sig::{
    ColorSpaceSig, ProfileClassSig, StageSig, TagSig, TagTypeSig, CMS_LERP_FLAGS_TRILINEAR,
    INTENT_ABSOLUTE_COLORIMETRIC,
};
use crate::tagtypes::TagValue;

/// `cmsReadTag` for a pipeline tag, then `cmsPipelineDup`. `None` for a missing, unreadable or non-LUT tag.
fn read_lut_dup(p: &Profile, sig: TagSig) -> Option<Pipeline> {
    let t = match p.read_tag(sig) {
        Ok(v) => v?,
        Err(e) => {
            p.context().warn(e.code, &e.msg);
            return None;
        }
    };
    match &*t {
        TagValue::Lut(l) => l.dup().ok(),
        _ => None,
    }
}

/// Shared body of the three float readers: dup, then normalise-to for `first`, normalise-from for `last`.
fn read_float_tag(p: &Profile, tag: TagSig, first: ColorSpaceSig, last: ColorSpaceSig) -> Option<Pipeline> {
    let mut lut = read_lut_dup(p, tag)?;
    if first == ColorSpaceSig::LAB {
        lut.insert_stage(StageLoc::Begin, Stage::normalize_to_lab_float().ok()?).ok()?;
    } else if first == ColorSpaceSig::XYZ {
        lut.insert_stage(StageLoc::Begin, Stage::normalize_to_xyz_float().ok()?).ok()?;
    }
    if last == ColorSpaceSig::LAB {
        lut.insert_stage(StageLoc::End, Stage::normalize_from_lab_float().ok()?).ok()?;
    } else if last == ColorSpaceSig::XYZ {
        lut.insert_stage(StageLoc::End, Stage::normalize_from_xyz_float().ok()?).ok()?;
    }
    Some(lut)
}

/// C: `_cmsReadFloatInputTag` (src/cmsio1.c). Normalise-to for the colour space, normalise-from for the PCS.
pub fn read_float_input_tag(p: &Profile, tag_float: TagSig) -> Option<Pipeline> {
    read_float_tag(p, tag_float, p.color_space(), p.pcs())
}

/// C: `_cmsReadFloatOutputTag` (src/cmsio1.c). Roles swapped: normalise-to for the PCS, normalise-from for the
/// colour space.
pub fn read_float_output_tag(p: &Profile, tag_float: TagSig) -> Option<Pipeline> {
    read_float_tag(p, tag_float, p.pcs(), p.color_space())
}

/// C: `_cmsReadFloatDevicelinkTag` (src/cmsio1.c). Same as the input version.
pub fn read_float_devicelink_tag(p: &Profile, tag_float: TagSig) -> Option<Pipeline> {
    read_float_tag(p, tag_float, p.color_space(), p.pcs())
}

/// C: `ChangeInterpolationToTrilinear` (src/cmsio1.c). Sets the trilinear flag on every CLUT stage and
/// re-selects its interpolation routine. `ctx` is the pipeline's context in C.
pub fn change_interpolation_to_trilinear(ctx: &Context, lut: &mut Pipeline) {
    for stage in lut.stages_mut().iter_mut() {
        if stage.stage_type() == StageSig::C_LUT {
            if let StageData::Clut(c) = &mut stage.data {
                c.params.flags |= CMS_LERP_FLAGS_TRILINEAR;
                // C ignores the (void) result; on error the routine stays as it was.
                let _ = c.params.set_interpolation_routine(ctx);
            }
        }
    }
}

/// Named color pipeline shared by the input and devicelink readers. `None` when the tag is missing.
fn named_color_lut(p: &Profile, use_pcs: bool) -> Option<Pipeline> {
    let t = match p.read_tag(TagSig::NAMED_COLOR2) {
        Ok(v) => v?,
        Err(e) => {
            p.context().warn(e.code, &e.msg);
            return None;
        }
    };
    let nc = match &*t {
        TagValue::NamedColors(n) => n,
        _ => return None,
    };
    let mut lut = Pipeline::new(0, 0).ok()?;
    lut.insert_stage(StageLoc::Begin, Stage::alloc_named_color(nc, use_pcs)).ok()?;
    if use_pcs {
        lut.insert_stage(StageLoc::End, Stage::alloc_lab_v2_to_v4().ok()?).ok()?;
    } else if p.color_space() == ColorSpaceSig::LAB {
        lut.insert_stage(StageLoc::End, Stage::alloc_lab_v2_to_v4().ok()?).ok()?;
    }
    Some(lut)
}

/// C: `_cmsReadInputLUT` (src/cmsio1.c). `intent = 0xffffffff` (or any value above 3) forces the matrix shaper.
pub fn read_input_lut(p: &Profile, intent: u32) -> Option<Pipeline> {
    // On named color, take the appropriate tag
    if p.device_class() == ProfileClassSig::NAMED_COLOR {
        return named_color_lut(p, true);
    }

    if intent <= INTENT_ABSOLUTE_COLORIMETRIC {
        let mut tag16 = DEVICE2PCS16[intent as usize];
        let tag_float = DEVICE2PCS_FLOAT[intent as usize];

        if p.is_tag(tag_float) {
            // Float tag takes precedence
            return read_float_input_tag(p, tag_float);
        }

        // Revert to perceptual if no tag is found
        if !p.is_tag(tag16) {
            tag16 = DEVICE2PCS16[0];
        }

        if p.is_tag(tag16) {
            let lut = read_lut_dup(p, tag16);
            let mut lut = lut?;
            let original_type = p.tag_true_type(tag16);

            // Only Lut16 with Lab PCS needs adjusting
            if original_type != Some(TagTypeSig::LUT16) || p.pcs() != ColorSpaceSig::LAB {
                return Some(lut);
            }
            if p.color_space() == ColorSpaceSig::LAB {
                lut.insert_stage(StageLoc::Begin, Stage::alloc_lab_v4_to_v2().ok()?).ok()?;
            }
            lut.insert_stage(StageLoc::End, Stage::alloc_lab_v2_to_v4().ok()?).ok()?;
            return Some(lut);
        }
    }

    // Lut was not found, try to create a matrix-shaper
    if p.color_space() == ColorSpaceSig::GRAY {
        return build_gray_input_matrix_pipeline(p);
    }
    build_rgb_input_matrix_shaper(p)
}

/// C: `_cmsReadOutputLUT` (src/cmsio1.c).
pub fn read_output_lut(p: &Profile, intent: u32) -> Option<Pipeline> {
    if intent <= INTENT_ABSOLUTE_COLORIMETRIC {
        let mut tag16 = PCS2DEVICE16[intent as usize];
        let tag_float = PCS2DEVICE_FLOAT[intent as usize];

        if p.is_tag(tag_float) {
            return read_float_output_tag(p, tag_float);
        }

        if !p.is_tag(tag16) {
            tag16 = PCS2DEVICE16[0];
        }

        if p.is_tag(tag16) {
            let mut lut = read_lut_dup(p, tag16)?;
            let original_type = p.tag_true_type(tag16);

            // Trilinear for 3D LUTs that use Lab as indexer space
            if p.pcs() == ColorSpaceSig::LAB {
                change_interpolation_to_trilinear(p.context(), &mut lut);
            }

            if original_type != Some(TagTypeSig::LUT16) || p.pcs() != ColorSpaceSig::LAB {
                return Some(lut);
            }

            lut.insert_stage(StageLoc::Begin, Stage::alloc_lab_v4_to_v2().ok()?).ok()?;
            if p.color_space() == ColorSpaceSig::LAB {
                lut.insert_stage(StageLoc::End, Stage::alloc_lab_v2_to_v4().ok()?).ok()?;
            }
            return Some(lut);
        }
    }

    if p.color_space() == ColorSpaceSig::GRAY {
        return build_gray_output_pipeline(p);
    }
    build_rgb_output_matrix_shaper(p)
}

/// C: `_cmsReadDevicelinkLUT` (src/cmsio1.c). Intent above 3 gives `None`. The `DToB0` fallback is returned
/// as a plain dup with no normalisation (C inconsistency, kept).
pub fn read_devicelink_lut(p: &Profile, intent: u32) -> Option<Pipeline> {
    if intent > INTENT_ABSOLUTE_COLORIMETRIC {
        return None;
    }
    let mut tag16 = DEVICE2PCS16[intent as usize];
    let tag_float = DEVICE2PCS_FLOAT[intent as usize];

    if p.device_class() == ProfileClassSig::NAMED_COLOR {
        return named_color_lut(p, false);
    }

    if p.is_tag(tag_float) {
        return read_float_devicelink_tag(p, tag_float);
    }

    let tag_float0 = DEVICE2PCS_FLOAT[0];
    if p.is_tag(tag_float0) {
        return read_lut_dup(p, tag_float0);
    }

    if !p.is_tag(tag16) {
        tag16 = DEVICE2PCS16[0];
        if !p.is_tag(tag16) {
            return None;
        }
    }

    let mut lut = read_lut_dup(p, tag16)?;

    if p.pcs() == ColorSpaceSig::LAB {
        change_interpolation_to_trilinear(p.context(), &mut lut);
    }

    let original_type = p.tag_true_type(tag16);
    if original_type != Some(TagTypeSig::LUT16) {
        return Some(lut);
    }

    if p.color_space() == ColorSpaceSig::LAB {
        lut.insert_stage(StageLoc::Begin, Stage::alloc_lab_v4_to_v2().ok()?).ok()?;
    }
    if p.pcs() == ColorSpaceSig::LAB {
        lut.insert_stage(StageLoc::End, Stage::alloc_lab_v2_to_v4().ok()?).ok()?;
    }
    Some(lut)
}
