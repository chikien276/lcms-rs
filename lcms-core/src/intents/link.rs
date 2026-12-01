//! Profile linker. C: src/cmscnvrt.c (`DefaultICCintents`, `_cmsDefaultICCintents`, `_cmsLinkProfiles`).
//! Unit: icc-link.
//!
//! The C entry points take parallel arrays (`TheIntents`, `hProfiles`, `BPC`, `AdaptationStates`); here they are
//! slices. `NULL` returns become `Err`. Errors that C reports through `cmsSignalError` also reach the context
//! log sink.
use alloc::vec::Vec;

use super::pcs::{add_conversion, compute_conversion};
use super::registry::{color_space_is_compatible, search_intent, BuiltinLink, IntentRef};
use super::IntentLinker;
use crate::cms_err;
use crate::context::Context;
use crate::error::{signal_error, ErrorCode, Result};
use crate::iccio::luts::{read_devicelink_lut, read_input_lut, read_output_lut};
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::pcs::spaces::channels_of_color_space;
use crate::profile::Profile;
use crate::sig::{
    ColorSpaceSig, ProfileClassSig, FLAGS_NONEGATIVES, INTENT_ABSOLUTE_COLORIMETRIC, INTENT_PERCEPTUAL,
    INTENT_SATURATION,
};

fn check_lens(n: usize, intents: &[u32], bpc: &[bool], adapt: &[f64]) -> Result<()> {
    if intents.len() < n || bpc.len() < n || adapt.len() < n {
        return Err(cms_err!(Range, "linker: parallel arrays shorter than the profile count {}", n));
    }
    Ok(())
}

/// C: `DefaultICCintents`. Default handler for ICC-style intents.
pub fn default_icc_intents(
    ctx: &Context,
    intents: &[u32],
    profiles: &[&Profile],
    bpc: &[bool],
    adapt: &[f64],
    flags: u32,
) -> Result<Pipeline> {
    let n = profiles.len();
    // For safety
    if n == 0 {
        return Err(cms_err!(Range, "DefaultICCintents: no profiles"));
    }
    check_lens(n, intents, bpc, adapt)?;

    // Allocate an empty LUT for holding the result. 0 as channel count means 'undefined'
    let mut result = Pipeline::new(0, 0)?;
    let mut color_space_out = ColorSpaceSig::LAB;
    let mut current = profiles[0].color_space();

    for i in 0..n {
        let profile = profiles[i];
        let class_sig = profile.device_class();
        let is_device_link = class_sig == ProfileClassSig::LINK || class_sig == ProfileClassSig::ABSTRACT;

        // First profile is used as input unless devicelink or abstract; else use profile in the input
        // direction if current space is not PCS
        let is_input = if i == 0 && !is_device_link {
            true
        } else {
            current != ColorSpaceSig::XYZ && current != ColorSpaceSig::LAB
        };

        let intent = intents[i];

        let color_space_in;
        if is_input || is_device_link {
            color_space_in = profile.color_space();
            color_space_out = profile.pcs();
        } else {
            color_space_in = profile.pcs();
            color_space_out = profile.color_space();
        }

        if !color_space_is_compatible(color_space_in, current) {
            return Err(signal_error(ctx, ErrorCode::ColorspaceCheck, "ColorSpace mismatch"));
        }

        // If devicelink is found, then no custom intent is allowed and we can read the LUT to be applied.
        let lut: Pipeline;
        if is_device_link || (class_sig == ProfileClassSig::NAMED_COLOR && n == 1) {
            lut = read_devicelink_lut(profile, intent)
                .ok_or_else(|| cms_err!(Read, "DefaultICCintents: cannot read devicelink LUT"))?;

            // What about abstract profiles?
            let (m, off) = if class_sig == ProfileClassSig::ABSTRACT && i > 0 {
                compute_conversion(i, profiles, intent, bpc[i], adapt[i])
                    .ok_or_else(|| cms_err!(Internal, "DefaultICCintents: ComputeConversion failed"))?
            } else {
                (crate::types::Mat3::identity(), crate::types::Vec3::init(0.0, 0.0, 0.0))
            };
            add_conversion(&mut result, current, color_space_in, &m, &off)?;
        } else if is_input {
            // Input direction means non-pcs connection, so proceed like devicelinks
            lut = read_input_lut(profile, intent)
                .ok_or_else(|| cms_err!(Read, "DefaultICCintents: cannot read input LUT"))?;
        } else {
            // Output direction means PCS connection. Intent may apply here
            lut = read_output_lut(profile, intent)
                .ok_or_else(|| cms_err!(Read, "DefaultICCintents: cannot read output LUT"))?;
            let (m, off) = compute_conversion(i, profiles, intent, bpc[i], adapt[i])
                .ok_or_else(|| cms_err!(Internal, "DefaultICCintents: ComputeConversion failed"))?;
            add_conversion(&mut result, current, color_space_in, &m, &off)?;
        }

        // Concatenate to the output LUT
        result.cat(&lut)?;

        // Update current space
        current = color_space_out;
    }

    // Check for non-negatives clip
    if flags & FLAGS_NONEGATIVES != 0
        && (color_space_out == ColorSpaceSig::GRAY
            || color_space_out == ColorSpaceSig::RGB
            || color_space_out == ColorSpaceSig::CMYK)
    {
        let clip = Stage::alloc_clip_negatives(channels_of_color_space(color_space_out) as u32)?;
        result.insert_stage(StageLoc::End, clip)?;
    }

    if channels_of_color_space(color_space_out) != result.output_channels() as i32 {
        return Err(cms_err!(ColorspaceCheck, "DefaultICCintents: output channel count mismatch"));
    }
    Ok(result)
}

/// C: `_cmsDefaultICCintents`. Wrapper for DLL calling convention.
pub fn cms_default_icc_intents(
    ctx: &Context,
    intents: &[u32],
    profiles: &[&Profile],
    bpc: &[bool],
    adapt: &[f64],
    flags: u32,
) -> Result<Pipeline> {
    default_icc_intents(ctx, intents, profiles, bpc, adapt, flags)
}

/// The built-in ICC linker as an [`IntentLinker`], for plug-ins that want to delegate to
/// `_cmsDefaultICCintents`.
pub struct DefaultIccLinker;

impl IntentLinker for DefaultIccLinker {
    fn link(
        &self,
        ctx: &Context,
        intents: &[u32],
        profiles: &[&Profile],
        bpc: &[bool],
        adapt: &[f64],
        flags: u32,
    ) -> Result<Pipeline> {
        default_icc_intents(ctx, intents, profiles, bpc, adapt, flags)
    }
}

/// C: `_cmsLinkProfiles`. Chains several profiles into a single LUT. It checks the parameters and then calls
/// the handler for the first intent in the chain; the handler deals with the rest. At most 255 profiles.
/// `bpc` is taken by shared slice; the C in-place adjustment of `BPC[]` is applied to a private copy.
pub fn link_profiles(
    ctx: &Context,
    intents: &[u32],
    profiles: &[&Profile],
    bpc: &[bool],
    adapt: &[f64],
    flags: u32,
) -> Result<Pipeline> {
    let n = profiles.len();
    // Make sure a reasonable number of profiles is provided
    if n == 0 || n > 255 {
        return Err(signal_error(ctx, ErrorCode::Range, &alloc::format!("Couldn't link '{}' profiles", n)));
    }
    check_lens(n, intents, bpc, adapt)?;

    let mut bpc: Vec<bool> = bpc[..n].to_vec();
    for i in 0..n {
        // BPC does not apply to devicelink profiles, nor to abs colorimetric, and applies always on V4
        // perceptual and saturation.
        if intents[i] == INTENT_ABSOLUTE_COLORIMETRIC {
            bpc[i] = false;
        }
        if (intents[i] == INTENT_PERCEPTUAL || intents[i] == INTENT_SATURATION)
            && profiles[i].encoded_icc_version() >= 0x4000000
        {
            bpc[i] = true;
        }
    }

    // The first intent in the chain defines the handler.
    let entry = search_intent(ctx, intents[0]).ok_or_else(|| {
        signal_error(ctx, ErrorCode::UnknownExtension, &alloc::format!("Unsupported intent '{}'", intents[0]))
    })?;

    match entry {
        IntentRef::Plugin(e) => e.link.link(ctx, intents, profiles, &bpc, adapt, flags),
        IntentRef::Default(d) => match d.link {
            BuiltinLink::Icc => default_icc_intents(ctx, intents, profiles, &bpc, adapt, flags),
            BuiltinLink::KOnly => {
                super::kpreserve::black_preserving_k_only_intents(ctx, intents, profiles, &bpc, adapt, flags)
            }
            BuiltinLink::KPlane => {
                super::kplane::black_preserving_k_plane_intents(ctx, intents, profiles, &bpc, adapt, flags)
            }
        },
    }
}
