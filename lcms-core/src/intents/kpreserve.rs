//! Black-only preserving CMYK->CMYK intents. C: src/cmscnvrt.c (`GrayOnlyParams`,
//! `BlackPreservingGrayOnlySampler`, `BlackPreservingKOnlyIntents`). Unit: black-preserve-k-only.
//!
//! The C `void*` cargo of the sampler becomes a closure capturing the nested pipeline and the K tone curve.
use alloc::vec::Vec;

use super::link::default_icc_intents;
use super::registry::{is_cmyk_devicelink, translate_non_icc_intents};
use crate::cms_err;
use crate::context::Context;
use crate::error::Result;
use crate::gamma::ToneCurve;
use crate::gmt::ktone::build_k_tone_curve;
use crate::iccio::luts::read_devicelink_lut;
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::pcs::spaces::reasonable_gridpoints_by_colorspace;
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, ProfileClassSig};

/// C: `BlackPreservingGrayOnlySampler`. Preserve black only if that is the only ink used.
fn gray_only_sample(cmyk2cmyk: &Pipeline, k_tone: &ToneCurve, inp: &[u16], out: &mut [u16]) -> bool {
    // If going across black only, keep black only
    if inp[0] == 0 && inp[1] == 0 && inp[2] == 0 {
        // TAC does not apply because it is black ink!
        out[0] = 0;
        out[1] = 0;
        out[2] = 0;
        out[3] = k_tone.eval16(inp[3]);
        return true;
    }
    // Keep normal transform for other colors
    cmyk2cmyk.eval16(inp, out);
    true
}

fn is_cmyk_link(p: &Profile) -> bool {
    is_cmyk_devicelink(p.device_class(), p.color_space())
}

/// C: `BlackPreservingKOnlyIntents`. Entry for black-preserving K-only intents, which are non-ICC.
pub fn black_preserving_k_only_intents(
    ctx: &Context,
    intents: &[u32],
    profiles: &[&Profile],
    bpc: &[bool],
    adapt: &[f64],
    flags: u32,
) -> Result<Pipeline> {
    let n = profiles.len();
    // Sanity check
    if n < 1 || n > 255 {
        return Err(cms_err!(Range, "BlackPreservingKOnlyIntents: bad profile count {}", n));
    }
    if intents.len() < n || bpc.len() < n || adapt.len() < n {
        return Err(cms_err!(Range, "BlackPreservingKOnlyIntents: parallel arrays shorter than {}", n));
    }

    // Translate black-preserving intents to ICC ones
    let icc_intents: Vec<u32> = intents[..n].iter().map(|&i| translate_non_icc_intents(i)).collect();

    // Trim all CMYK devicelinks at the end
    let mut last_pos = n - 1;
    let mut last = profiles[last_pos];
    while is_cmyk_link(last) {
        if last_pos < 2 {
            break;
        }
        last_pos -= 1;
        last = profiles[last_pos];
    }
    let count = last_pos + 1;

    // Check for non-cmyk profiles
    if profiles[0].color_space() != ColorSpaceSig::CMYK
        || !(last.color_space() == ColorSpaceSig::CMYK || last.device_class() == ProfileClassSig::OUTPUT)
    {
        return default_icc_intents(ctx, &icc_intents, profiles, bpc, adapt, flags);
    }

    // Allocate an empty LUT for holding the result
    let mut result = Pipeline::new(4, 4)?;

    // Create a LUT holding normal ICC transform
    let cmyk2cmyk = default_icc_intents(ctx, &icc_intents[..count], &profiles[..count], bpc, adapt, flags)?;

    // Now, compute the tone curve
    let k_tone = build_k_tone_curve(ctx, 4096, &icc_intents[..count], &profiles[..count], bpc, adapt, flags)
        .ok_or_else(|| cms_err!(Internal, "BlackPreservingKOnlyIntents: cannot build K tone curve"))?;

    // How many gridpoints are we going to use?
    let n_grid = reasonable_gridpoints_by_colorspace(ColorSpaceSig::CMYK, flags);

    // Create the CLUT. 16 bits
    let mut clut = Stage::alloc_clut_16bit(ctx, n_grid, 4, 4, None)?;

    // Sample it. We cannot afford pre/post linearization this time.
    let mut sampler = |i: &[u16], o: &mut [u16]| gray_only_sample(&cmyk2cmyk, &k_tone, i, o);
    if !clut.sample_clut_16bit(&mut sampler, 0) {
        return Err(cms_err!(Internal, "BlackPreservingKOnlyIntents: CLUT sampling failed"));
    }

    // This is the one and only MPE in this LUT
    result.insert_stage(StageLoc::Begin, clut)?;

    // Insert possible devicelinks at the end
    for i in last_pos + 1..n {
        let devlink = read_devicelink_lut(profiles[i], icc_intents[i])
            .ok_or_else(|| cms_err!(Read, "BlackPreservingKOnlyIntents: cannot read devicelink LUT"))?;
        result.cat(&devlink)?;
    }
    Ok(result)
}

/// The K-only linker as an [`super::IntentLinker`].
pub struct KOnlyLinker;

impl super::IntentLinker for KOnlyLinker {
    fn link(
        &self,
        ctx: &Context,
        intents: &[u32],
        profiles: &[&Profile],
        bpc: &[bool],
        adapt: &[f64],
        flags: u32,
    ) -> Result<Pipeline> {
        black_preserving_k_only_intents(ctx, intents, profiles, bpc, adapt, flags)
    }
}
