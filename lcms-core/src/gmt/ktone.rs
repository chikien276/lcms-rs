//! K -> L* tone curve for black-preserving intents, and the Lab-terminated chain helper.
//! Unit: gmt-chain-ktone. C: `_cmsChain2Lab`, `ComputeKToLstar`, `_cmsBuildKToneCurve` (src/cmsgmt.c).
use crate::context::Context;
use crate::error::{Error, ErrorCode, Result};
use crate::format::{PixelFormat, TYPE_CMYK_FLT, TYPE_Lab_DBL};
use crate::gamma::ToneCurve;
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, ProfileClassSig, INTENT_RELATIVE_COLORIMETRIC};
use crate::virt::simple::create_lab4_profile;
use crate::xform::Transform;
use alloc::vec::Vec;

/// C: `_cmsChain2Lab` (src/cmsgmt.c). Appends a Lab V4 identity profile (BPC off, adaptation 1.0, relative
/// colorimetric) to the chain and builds an extended transform. The Lab profile is dropped afterwards; the
/// given profiles are only borrowed.
pub fn chain2lab(
    ctx: &Context,
    in_fmt: PixelFormat,
    out_fmt: PixelFormat,
    intents: &[u32],
    profiles: &[&Profile],
    bpc: &[bool],
    adaptation_states: &[f64],
    flags: u32,
) -> Result<Transform> {
    let n = profiles.len();
    // 254 + 1 (the Lab profile) = 255 is the limit.
    if n > 254 {
        return Err(Error::new(ErrorCode::Range, "Too many profiles in chain"));
    }
    if bpc.len() < n || intents.len() < n || adaptation_states.len() < n {
        // C reads the parallel arrays unchecked.
        return Err(Error::new(ErrorCode::Range, "Profile, BPC, intent and adaptation arrays differ in length"));
    }
    let lab = create_lab4_profile(ctx, None)?;

    let mut plist: Vec<&Profile> = Vec::with_capacity(n + 1);
    let mut blist: Vec<bool> = Vec::with_capacity(n + 1);
    let mut alist: Vec<f64> = Vec::with_capacity(n + 1);
    let mut ilist: Vec<u32> = Vec::with_capacity(n + 1);
    for i in 0..n {
        plist.push(profiles[i]);
        blist.push(bpc[i]);
        alist.push(adaptation_states[i]);
        ilist.push(intents[i]);
    }
    plist.push(&lab);
    blist.push(false);
    alist.push(1.0);
    ilist.push(INTENT_RELATIVE_COLORIMETRIC);

    Transform::new_extended(ctx, &plist, &blist, &ilist, &alist, None, 0, in_fmt, out_fmt, flags)
}

/// C: `ComputeKToLstar` (static, src/cmsgmt.c). Samples K = 0..100% (C=M=Y=0) through the chain and records
/// `1 - L/100`.
fn compute_k_to_lstar(
    ctx: &Context,
    n_points: u32,
    intents: &[u32],
    profiles: &[&Profile],
    bpc: &[bool],
    adaptation_states: &[f64],
    flags: u32,
) -> Result<ToneCurve> {
    let xform = chain2lab(ctx, TYPE_CMYK_FLT, TYPE_Lab_DBL, intents, profiles, bpc, adaptation_states, flags)?;

    let mut sampled: Vec<f32> = Vec::new();
    sampled
        .try_reserve_exact(n_points as usize)
        .map_err(|_| Error::new(ErrorCode::Undefined, "Out of memory"))?;
    let denom = n_points.wrapping_sub(1) as f64;
    for i in 0..n_points {
        let k = ((i as f64 * 100.0) / denom) as f32;
        let cmyk = [0.0f32, 0.0, 0.0, k];
        let mut inb = [0u8; 16];
        for (j, v) in cmyk.iter().enumerate() {
            inb[j * 4..j * 4 + 4].copy_from_slice(&v.to_ne_bytes());
        }
        let mut outb = [0u8; 24];
        xform.apply(&inb, &mut outb, 1);
        let l = f64::from_ne_bytes([outb[0], outb[1], outb[2], outb[3], outb[4], outb[5], outb[6], outb[7]]);
        // Negate K for easier operation
        sampled.push((1.0 - l / 100.0) as f32);
    }
    ToneCurve::build_tabulated_f32(ctx, &sampled)
}

/// C: `_cmsBuildKToneCurve` (src/cmsgmt.c). Returns `None` where C returns NULL.
///
/// DIVERGENCE(gmt-chain-ktone): C reads `hProfiles[-1]` when `nProfiles == 0` (UB); Rust returns `None`.
pub fn build_k_tone_curve(
    ctx: &Context,
    n_points: u32,
    intents: &[u32],
    profiles: &[&Profile],
    bpc: &[bool],
    adaptation_states: &[f64],
    flags: u32,
) -> Option<ToneCurve> {
    let n = profiles.len();
    if n == 0 || intents.len() < n || bpc.len() < n || adaptation_states.len() < n {
        return None;
    }
    // Make sure CMYK -> CMYK
    if profiles[0].color_space() != ColorSpaceSig::CMYK || profiles[n - 1].color_space() != ColorSpaceSig::CMYK {
        return None;
    }
    // Make sure last is an output profile
    if profiles[n - 1].device_class() != ProfileClassSig::OUTPUT {
        return None;
    }

    // Create individual curves. BPC works also as each K to L* is computed as a BPC to zero black point in
    // case of L*
    let input = compute_k_to_lstar(ctx, n_points, intents, &profiles[..n - 1], bpc, adaptation_states, flags).ok()?;
    let output = compute_k_to_lstar(
        ctx,
        n_points,
        &intents[n - 1..],
        &profiles[n - 1..],
        &bpc[n - 1..],
        &adaptation_states[n - 1..],
        flags,
    )
    .ok()?;

    // Build the relationship. This effectively limits the maximum accuracy to 16 bits.
    let ktone = ToneCurve::join(ctx, &input, &output, n_points).ok()?;

    // Make sure it is monotonic
    if !ktone.is_monotonic() {
        return None;
    }
    Some(ktone)
}
