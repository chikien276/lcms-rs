//! K-plane preserving CMYK->CMYK intents. C: src/cmscnvrt.c (`PreserveKPlaneParams`, `BlackPreservingSampler`,
//! `BlackPreservingKPlaneIntents`). Unit: black-preserve-k-plane.
//!
//! The C `void*` cargo becomes a struct owned by the linker and borrowed by the sampler closure. The
//! `DefaultIntents` static table lives in `registry.rs` (`BuiltinLink::KPlane` dispatches here).
use alloc::vec::Vec;

use super::link::default_icc_intents;
use super::registry::{is_cmyk_devicelink, translate_non_icc_intents};
use crate::cms_err;
use crate::context::Context;
use crate::error::Result;
use crate::fixed::quick_saturate_word;
use crate::format::{bytes_sh, channels_sh, float_sh, PixelFormat, TYPE_Lab_DBL};
use crate::gamma::ToneCurve;
use crate::gmt::detect::detect_tac;
use crate::gmt::ktone::build_k_tone_curve;
use crate::iccio::luts::{read_devicelink_lut, read_input_lut};
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::pcs::delta::delta_e;
use crate::pcs::spaces::reasonable_gridpoints_by_colorspace;
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, ProfileClassSig, FLAGS_NOCACHE, FLAGS_NOOPTIMIZE, INTENT_RELATIVE_COLORIMETRIC};
use crate::types::CieLab;
use crate::virt::simple::create_lab4_profile;
use crate::xform::Transform;

/// C: `PreserveKPlaneParams`.
struct PreserveKPlaneParams {
    /// The original transform
    cmyk2cmyk: Pipeline,
    /// Output CMYK to Lab (last profile)
    proof_output: Transform,
    /// The input chain
    cmyk2lab: Transform,
    /// Black-to-black tone curve
    k_tone: ToneCurve,
    /// The output profile
    labk2cmyk: Pipeline,
    /// Debug only
    max_error: f64,
    max_tac: f64,
}

fn lab_from_bytes(b: &[u8; 24]) -> CieLab {
    let f = |i: usize| f64::from_ne_bytes([b[i], b[i + 1], b[i + 2], b[i + 3], b[i + 4], b[i + 5], b[i + 6], b[i + 7]]);
    CieLab { L: f(0), a: f(8), b: f(16) }
}

fn cmyk16_to_lab(t: &Transform, v: &[u16]) -> CieLab {
    let mut inb = [0u8; 8];
    for i in 0..4 {
        inb[i * 2..i * 2 + 2].copy_from_slice(&v[i].to_ne_bytes());
    }
    let mut outb = [0u8; 24];
    t.apply(&inb, &mut outb, 1);
    lab_from_bytes(&outb)
}

/// C: `BlackPreservingSampler`. The CLUT is stored at 16 bits, but calculations are performed at f32 precision.
fn black_preserving_sample(bp: &mut PreserveKPlaneParams, inp: &[u16], out: &mut [u16]) -> bool {
    let mut inf = [0.0f32; 4];
    let mut outf = [0.0f32; 4];
    let mut labk = [0.0f32; 4];

    // Convert from 16 bits to floating point
    for i in 0..4 {
        inf[i] = (inp[i] as f64 / 65535.0) as f32;
    }

    // Get the K across Tone curve
    labk[3] = bp.k_tone.eval_f32(inf[3]);

    // If going across black only, keep black only
    if inp[0] == 0 && inp[1] == 0 && inp[2] == 0 {
        out[0] = 0;
        out[1] = 0;
        out[2] = 0;
        out[3] = quick_saturate_word(labk[3] as f64 * 65535.0);
        return true;
    }

    // Try the original transform
    bp.cmyk2cmyk.eval_f32(&inf, &mut outf);

    // Store a copy of the floating point result into 16-bit
    for i in 0..4 {
        out[i] = quick_saturate_word(outf[i] as f64 * 65535.0);
    }

    // Maybe K is already ok (mostly on K=0)
    if (crate::math::fabsf(outf[3] - labk[3]) as f64) < (3.0 / 65535.0) {
        return true;
    }

    // K differ, measure and keep Lab measurement for further usage (relative colorimetric)
    let colorimetric_lab = cmyk16_to_lab(&bp.proof_output, out);

    // Obtain the Lab of output CMYK. After that we have Lab + K
    {
        let mut inb = [0u8; 16];
        for i in 0..4 {
            inb[i * 4..i * 4 + 4].copy_from_slice(&outf[i].to_ne_bytes());
        }
        let mut outb = [0u8; 12];
        bp.cmyk2lab.apply(&inb, &mut outb, 1);
        for i in 0..3 {
            labk[i] = f32::from_ne_bytes([outb[i * 4], outb[i * 4 + 1], outb[i * 4 + 2], outb[i * 4 + 3]]);
        }
    }

    // Obtain the corresponding CMY using reverse interpolation (K is fixed in LabK[3]). The hint is the
    // previous Outf, which the callee copies before writing.
    let hint = outf;
    if !bp.labk2cmyk.eval_reverse_f32(&labk, &mut outf, Some(&hint)) {
        // Cannot find a suitable value, so use colorimetric xform which is already stored in Out[]
        return true;
    }

    // Make sure to pass through K (which now is fixed)
    outf[3] = labk[3];

    // Apply TAC if needed
    let sum_cmy = outf[0] as f64 + outf[1] as f64 + outf[2] as f64;
    let sum_cmyk = sum_cmy + outf[3] as f64;

    let ratio = if sum_cmyk > bp.max_tac {
        let r = 1.0 - ((sum_cmyk - bp.max_tac) / sum_cmy);
        if r < 0.0 {
            0.0
        } else {
            r
        }
    } else {
        1.0
    };

    out[0] = quick_saturate_word(outf[0] as f64 * ratio * 65535.0); // C
    out[1] = quick_saturate_word(outf[1] as f64 * ratio * 65535.0); // M
    out[2] = quick_saturate_word(outf[2] as f64 * ratio * 65535.0); // Y
    out[3] = quick_saturate_word(outf[3] as f64 * 65535.0);

    // Estimate the error (this goes 16 bits to Lab DBL)
    let bp_lab = cmyk16_to_lab(&bp.proof_output, out);
    let error = delta_e(&colorimetric_lab, &bp_lab);
    if error > bp.max_error {
        bp.max_error = error;
    }
    true
}

fn is_cmyk_link(p: &Profile) -> bool {
    is_cmyk_devicelink(p.device_class(), p.color_space())
}

/// C: `BlackPreservingKPlaneIntents`. Entry for black-plane preserving intents, which are non-ICC.
/// Failures of nested pieces return `Err` where C returns NULL.
pub fn black_preserving_k_plane_intents(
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
        return Err(cms_err!(Range, "BlackPreservingKPlaneIntents: bad profile count {}", n));
    }
    if intents.len() < n || bpc.len() < n || adapt.len() < n {
        return Err(cms_err!(Range, "BlackPreservingKPlaneIntents: parallel arrays shorter than {}", n));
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

    // We need the input LUT of the last profile, assuming this one is responsible of black generation.
    // This LUT will be searched in inverse order.
    let labk2cmyk = read_input_lut(last, INTENT_RELATIVE_COLORIMETRIC)
        .ok_or_else(|| cms_err!(Read, "BlackPreservingKPlaneIntents: cannot read input LUT"))?;

    // Get total area coverage (in 0..1 domain)
    let max_tac = detect_tac(last) / 100.0;
    if max_tac <= 0.0 {
        return Err(cms_err!(Internal, "BlackPreservingKPlaneIntents: TAC not estimable"));
    }

    // Create a LUT holding normal ICC transform
    let cmyk2cmyk = default_icc_intents(ctx, &icc_intents[..count], &profiles[..count], bpc, adapt, flags)?;

    // Now the tone curve
    let k_tone = build_k_tone_curve(ctx, 4096, &icc_intents[..count], &profiles[..count], bpc, adapt, flags)
        .ok_or_else(|| cms_err!(Internal, "BlackPreservingKPlaneIntents: cannot build K tone curve"))?;

    // To measure the output, Last profile to Lab
    let lab = create_lab4_profile(ctx, None)?;
    let proof_output = Transform::new(
        ctx,
        last,
        PixelFormat(channels_sh(4) | bytes_sh(2)),
        Some(&lab),
        TYPE_Lab_DBL,
        INTENT_RELATIVE_COLORIMETRIC,
        FLAGS_NOCACHE | FLAGS_NOOPTIMIZE,
    )?;

    // Same as anterior, but lab in the 0..1 range
    let cmyk2lab = Transform::new(
        ctx,
        last,
        PixelFormat(float_sh(1) | channels_sh(4) | bytes_sh(4)),
        Some(&lab),
        PixelFormat(float_sh(1) | channels_sh(3) | bytes_sh(4)),
        INTENT_RELATIVE_COLORIMETRIC,
        FLAGS_NOCACHE | FLAGS_NOOPTIMIZE,
    )?;
    drop(lab);

    // Error estimation (for debug only)
    let mut bp = PreserveKPlaneParams { cmyk2cmyk, proof_output, cmyk2lab, k_tone, labk2cmyk, max_error: 0.0, max_tac };

    // How many gridpoints are we going to use?
    let n_grid = reasonable_gridpoints_by_colorspace(ColorSpaceSig::CMYK, flags);

    let mut clut = Stage::alloc_clut_16bit(ctx, n_grid, 4, 4, None)?;

    // Allocate an empty LUT for holding the result
    let mut result = Pipeline::new(4, 4)?;

    // C ignores the sampler's return value here.
    let mut sampler = |i: &[u16], o: &mut [u16]| black_preserving_sample(&mut bp, i, o);
    let _ = clut.sample_clut_16bit(&mut sampler, 0);

    result.insert_stage(StageLoc::Begin, clut)?;

    // Insert possible devicelinks at the end
    for i in last_pos + 1..n {
        let devlink = read_devicelink_lut(profiles[i], icc_intents[i])
            .ok_or_else(|| cms_err!(Read, "BlackPreservingKPlaneIntents: cannot read devicelink LUT"))?;
        result.cat(&devlink)?;
    }
    Ok(result)
}

/// The K-plane linker as an [`super::IntentLinker`].
pub struct KPlaneLinker;

impl super::IntentLinker for KPlaneLinker {
    fn link(
        &self,
        ctx: &Context,
        intents: &[u32],
        profiles: &[&Profile],
        bpc: &[bool],
        adapt: &[f64],
        flags: u32,
    ) -> Result<Pipeline> {
        black_preserving_k_plane_intents(ctx, intents, profiles, bpc, adapt, flags)
    }
}
