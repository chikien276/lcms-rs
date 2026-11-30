//! Transform constructors. C: cmsCreateTransformTHR, cmsCreateMultiprofileTransformTHR,
//! cmsCreateExtendedTransform, cmsCreateProofingTransformTHR. Unit: xform-create.
//!
//! The non-THR C variants only differ by taking the context of the first profile; Rust always passes the
//! context explicitly.
use super::create_helpers::{alloc_empty_transform, get_xform_color_spaces, is_proper_color_space, set_white_point};
use super::run::transform_one_pixel_with_gamut_check;
use super::Transform;
use crate::context::Context;
use crate::error::{signal_error, ErrorCode, Result};
use crate::format::PixelFormat;
use crate::intents::link::link_profiles;
use crate::iccio::seq::compile_profile_sequence;
use crate::lut::Pipeline;
use crate::named::NamedColorList;
use crate::pack::registry::formatter_is_float;
use crate::pcs::spaces::channels_of;
use crate::profile::Profile;
use crate::sig::{
    ColorSpaceSig, ProfileClassSig, TagSig, FLAGS_BLACKPOINTCOMPENSATION, FLAGS_GAMUTCHECK, FLAGS_KEEP_SEQUENCE,
    FLAGS_NOCACHE, FLAGS_NOOPTIMIZE, FLAGS_NULLTRANSFORM, FLAGS_SOFTPROOFING, INTENT_PERCEPTUAL,
    INTENT_RELATIVE_COLORIMETRIC,
};
use crate::tagtypes::TagValue;
use crate::types::{CieXyz, MAX_CHANNELS};
use alloc::format;

/// STUB(gmt-math-detect): `cmsDetectRGBProfileGamma` is not ported yet. -1 is its "could not estimate" result,
/// so the linear-RGB NOOPTIMIZE rule never fires until that unit lands.
fn detect_rgb_profile_gamma(_p: &Profile, _threshold: f64) -> f64 {
    -1.0
}

/// STUB(gmt-gamut-check): `_cmsCreateGamutCheckPipeline` is not ported yet.
fn create_gamut_check_pipeline(
    _ctx: &Context,
    _ps: &[&Profile],
    _bpc: &[bool],
    _intents: &[u32],
    _adapt: &[f64],
    _gamut_pcs_pos: u32,
    _gamut: &Profile,
) -> Option<Pipeline> {
    todo!("STUB(gmt-gamut-check)")
}

fn read_xyz(p: &Profile, sig: TagSig) -> Option<CieXyz> {
    match p.read_tag(sig).ok().flatten().as_deref() {
        Some(TagValue::Xyz(x)) => Some(*x),
        _ => None,
    }
}

/// `cmsDupNamedColorList(cmsReadTag(..))`; NULL (None) when the tag does not read.
fn read_colorants(p: &Profile, sig: TagSig) -> Option<NamedColorList> {
    match p.read_tag(sig).ok().flatten().as_deref() {
        Some(TagValue::NamedColors(l)) => Some(l.dup()),
        _ => None,
    }
}

fn range_err(ctx: &Context, n: usize) -> crate::error::Error {
    signal_error(
        ctx,
        ErrorCode::Range,
        &format!("Wrong number of profiles. 1..255 expected, {} found.", n),
    )
}

impl Transform {
    /// C: `cmsCreateTransformTHR` (and `cmsCreateTransform`). `output == None` is the one-profile form.
    pub fn new(
        ctx: &Context,
        input: &Profile,
        in_fmt: PixelFormat,
        output: Option<&Profile>,
        out_fmt: PixelFormat,
        intent: u32,
        flags: u32,
    ) -> Result<Self> {
        match output {
            Some(o) => Self::new_multiprofile(ctx, &[input, o], in_fmt, out_fmt, intent, flags),
            None => Self::new_multiprofile(ctx, &[input], in_fmt, out_fmt, intent, flags),
        }
    }

    /// C: `cmsCreateMultiprofileTransformTHR` (and the non-THR form). 1..=255 profiles.
    pub fn new_multiprofile(
        ctx: &Context,
        ps: &[&Profile],
        in_fmt: PixelFormat,
        out_fmt: PixelFormat,
        intent: u32,
        flags: u32,
    ) -> Result<Self> {
        let n = ps.len();
        if n == 0 || n > 255 {
            return Err(range_err(ctx, n));
        }
        let bpc = alloc::vec![flags & FLAGS_BLACKPOINTCOMPENSATION != 0; n];
        let intents = alloc::vec![intent; n];
        let adapt = alloc::vec![ctx.set_adaptation_state(-1.0); n];
        Self::new_extended(ctx, ps, &bpc, &intents, &adapt, None, 0, in_fmt, out_fmt, flags)
    }

    /// C: `cmsCreateExtendedTransform`
    pub fn new_extended(
        ctx: &Context,
        ps: &[&Profile],
        bpc: &[bool],
        intents: &[u32],
        adapt: &[f64],
        gamut: Option<&Profile>,
        gamut_pcs_pos: u32,
        in_fmt: PixelFormat,
        out_fmt: PixelFormat,
        flags: u32,
    ) -> Result<Self> {
        let n = ps.len();
        // Safeguard
        if n == 0 || n > 255 {
            return Err(range_err(ctx, n));
        }
        // C reads the parallel arrays unchecked; a short slice is a Range error here.
        if bpc.len() < n || intents.len() < n || adapt.len() < n {
            return Err(signal_error(ctx, ErrorCode::Range, "Profile, BPC, intent and adaptation arrays differ in length"));
        }
        let (mut in_fmt, mut out_fmt, mut flags) = (in_fmt, out_fmt, flags);
        let last_intent = intents[n - 1];

        // If it is a fake transform
        if flags & FLAGS_NULLTRANSFORM != 0 {
            return alloc_empty_transform(ctx, None, INTENT_PERCEPTUAL, &mut in_fmt, &mut out_fmt, &mut flags);
        }

        // If gamut check is requested, make sure we have a gamut profile
        if flags & FLAGS_GAMUTCHECK != 0 && gamut.is_none() {
            flags &= !FLAGS_GAMUTCHECK;
        }
        if flags & FLAGS_GAMUTCHECK != 0 && (gamut_pcs_pos == 0 || gamut_pcs_pos as usize > n - 1) {
            return Err(signal_error(ctx, ErrorCode::Range, &format!("Wrong gamut PCS position '{}'", gamut_pcs_pos)));
        }

        // On floating point transforms, inhibit cache
        if formatter_is_float(in_fmt) || formatter_is_float(out_fmt) {
            flags |= FLAGS_NOCACHE;
        }

        // Mark entry/exit spaces
        let Some((entry_cs, exit_cs)) = get_xform_color_spaces(ps) else {
            return Err(signal_error(ctx, ErrorCode::Null, "NULL input profiles on transform"));
        };

        // Check if proper colorspaces
        if !is_proper_color_space(entry_cs, in_fmt) {
            return Err(signal_error(ctx, ErrorCode::ColorspaceCheck, "Wrong input color space on transform"));
        }
        if !is_proper_color_space(exit_cs, out_fmt) {
            return Err(signal_error(ctx, ErrorCode::ColorspaceCheck, "Wrong output color space on transform"));
        }

        // 16 bits involving linear RGB in the first profile: disable optimizations
        if entry_cs == ColorSpaceSig::RGB && in_fmt.bytes() == 2 && flags & FLAGS_NOOPTIMIZE == 0 {
            let gamma = detect_rgb_profile_gamma(ps[0], 0.1);
            if gamma > 0.0 && gamma < 1.6 {
                flags |= FLAGS_NOOPTIMIZE;
            }
        }

        // Create a pipeline with all transformations
        let Ok(lut) = link_profiles(ctx, intents, ps, bpc, adapt, flags) else {
            return Err(signal_error(ctx, ErrorCode::NotSuitable, "Couldn't link the profiles"));
        };

        // Check channel count
        if channels_of(entry_cs) as i32 != lut.input_channels() as i32
            || channels_of(exit_cs) as i32 != lut.output_channels() as i32
        {
            return Err(signal_error(ctx, ErrorCode::NotSuitable, "Channel count doesn't match. Profile is corrupted"));
        }

        // All seems ok
        let mut x = alloc_empty_transform(ctx, Some(lut), last_intent, &mut in_fmt, &mut out_fmt, &mut flags)?;

        // Keep values
        x.entry_cs = entry_cs;
        x.exit_cs = exit_cs;
        x.rendering_intent = intents[n - 1];

        // Take white points
        set_white_point(&mut x.entry_wp, read_xyz(ps[0], TagSig::MEDIA_WHITE_POINT).as_ref());
        set_white_point(&mut x.exit_wp, read_xyz(ps[n - 1], TagSig::MEDIA_WHITE_POINT).as_ref());

        // Create a gamut check LUT if requested
        if let Some(g) = gamut {
            if flags & FLAGS_GAMUTCHECK != 0 {
                x.gamut_check = create_gamut_check_pipeline(ctx, ps, bpc, intents, adapt, gamut_pcs_pos, g);
                if x.gamut_check.is_none() {
                    return Err(signal_error(ctx, ErrorCode::Null, "Could't create gamut check on transform"));
                }
            }
        }

        // Try to read input and output colorant table
        if ps[0].is_tag(TagSig::COLORANT_TABLE) {
            x.input_colorants = read_colorants(ps[0], TagSig::COLORANT_TABLE);
        }
        // Output is a little bit more complex.
        let last = ps[n - 1];
        if last.device_class() == ProfileClassSig::LINK {
            // This tag may exist only on devicelink profiles.
            if last.is_tag(TagSig::COLORANT_TABLE_OUT) {
                x.output_colorants = read_colorants(last, TagSig::COLORANT_TABLE_OUT);
            }
        } else if last.is_tag(TagSig::COLORANT_TABLE) {
            x.output_colorants = read_colorants(last, TagSig::COLORANT_TABLE);
        }

        // Store the sequence of profiles
        x.sequence = if flags & FLAGS_KEEP_SEQUENCE != 0 { compile_profile_sequence(ps) } else { None };

        // If this is a cached transform, init first value, which is zero (16 bits only)
        if flags & FLAGS_NOCACHE == 0 {
            x.cache_in = [0; MAX_CHANNELS];
            let mut out = [0u16; MAX_CHANNELS];
            if x.gamut_check.is_some() {
                transform_one_pixel_with_gamut_check(&x, &x.cache_in, &mut out);
            } else {
                x.lut.as_ref().expect("lut").eval16(&x.cache_in, &mut out);
            }
            x.cache_out = out;
        }
        Ok(x)
    }

    /// C: `cmsCreateProofingTransformTHR` (and the non-THR form).
    pub fn new_proofing(
        ctx: &Context,
        input: &Profile,
        in_fmt: PixelFormat,
        output: &Profile,
        out_fmt: PixelFormat,
        proofing: &Profile,
        intent: u32,
        proofing_intent: u32,
        flags: u32,
    ) -> Result<Self> {
        let do_bpc = flags & FLAGS_BLACKPOINTCOMPENSATION != 0;
        let ps = [input, proofing, proofing, output];
        let intents = [intent, intent, INTENT_RELATIVE_COLORIMETRIC, proofing_intent];
        let bpc = [do_bpc, do_bpc, false, false];
        let a = ctx.set_adaptation_state(-1.0);
        let adapt = [a; 4];

        if flags & (FLAGS_SOFTPROOFING | FLAGS_GAMUTCHECK) == 0 {
            return Self::new(ctx, input, in_fmt, Some(output), out_fmt, intent, flags);
        }
        Self::new_extended(ctx, &ps, &bpc, &intents, &adapt, Some(proofing), 1, in_fmt, out_fmt, flags)
    }

    /// C: `cmsChangeBuffersFormat`
    pub fn change_buffers_format(&mut self, in_fmt: PixelFormat, out_fmt: PixelFormat) -> Result<()> {
        super::create_helpers::change_buffers_format(self, in_fmt, out_fmt)
    }
}
