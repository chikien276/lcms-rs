//! Resampling support of `cmsopt.c` (unit opt-resample-support): the 16-bit sampler over a pipeline, the white
//! point fixup (`PatchLUT`, `WhitesAreEqual`, `FixWhiteMisalignment`) and `SlopeLimiting`.
//! `OptimizeByResampling` (unit opt-resample) lives at the end of this file.
//! `OptimizeByComputingLinearization` belongs to opt-linearize.
//!
//! `PatchLUT` runs on the CLUT table owned by the stage. The table is an `Arc<[u16]>` (PLAN D5), so the patch
//! un-shares it first when needed. A caller that has already wrapped the table in an evaluator must patch the
//! stage before building that evaluator (see the PLAN note for opt-resample).
use crate::context::Context;
use crate::fixed::quick_saturate_word;
use crate::format::PixelFormat;
use crate::gamma::ToneCurve;
use crate::lut::{ClutTable, Pipeline, Stage, StageData, StageLoc};
use crate::opt::eval::{all_curves_are_linear, Lerp16Table, OptEval, Prelin16};
use crate::pcs::spaces::{end_points_by_space, icc_color_space, reasonable_gridpoints_by_colorspace};
use crate::sig::{
    ColorSpaceSig, StageSig, FLAGS_CLUT_POST_LINEARIZATION, FLAGS_CLUT_PRE_LINEARIZATION, FLAGS_FORCE_CLUT,
    FLAGS_NOWHITEONWHITEFIXUP, INTENT_ABSOLUTE_COLORIMETRIC,
};
use crate::types::MAX_CHANNELS;
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// C: `PRELINEARIZATION_POINTS` (src/cmsopt.c).
pub const PRELINEARIZATION_POINTS: u32 = 4096;

/// C: `XFormSampler16` (src/cmsopt.c). Sampler implemented by another pipeline: 16 bits to float, the float
/// evaluator of `lut`, then back to 16 bits. Always succeeds (returns true). `input` must hold the input
/// channels of `lut` and `out` its output channels.
pub fn xform_sampler16(input: &[u16], out: &mut [u16], lut: &Pipeline) -> bool {
    let n_in = lut.input_channels() as usize;
    let n_out = lut.output_channels() as usize;
    debug_assert!(n_in < MAX_CHANNELS && n_out < MAX_CHANNELS);
    let mut in_f = [0f32; MAX_CHANNELS];
    let mut out_f = [0f32; MAX_CHANNELS];

    // From 16 bit to floating point. The division is done in double, then rounded to float.
    for i in 0..n_in {
        in_f[i] = (input[i] as f64 / 65535.0) as f32;
    }

    // Evaluate in floating point
    lut.eval_f32(&in_f, &mut out_f);

    // Back to 16 bits representation. The float is promoted to double for the product.
    for i in 0..n_out {
        out[i] = quick_saturate_word(out_f[i] as f64 * 65535.0);
    }
    true
}

/// Splits the node position of one input. `None` when the position is not exactly on a node.
fn node_index(at: u16, domain: u32) -> Option<i32> {
    let p = (at as f64 * domain as f64) / 65535.0;
    let x0 = libm::floor(p) as i32;
    if p - x0 as f64 != 0.0 {
        return None;
    }
    Some(x0)
}

/// C: `PatchLUT` (src/cmsopt.c). Replaces the node `at` of a 16-bit CLUT stage by `value`. Works on 1, 3 and 4
/// inputs. Returns false when the stage is not a 16-bit CLUT, `at` is not exactly on a node, the channel
/// count is unsupported, or the node lies outside the table.
// DIVERGENCE(opt-resample-support): a node index outside the table (or short `at`/`value` slices) returns
// false where C would read or write out of bounds. A float CLUT is refused (C reads the wrong union member).
pub fn patch_lut(clut: &mut Stage, at: &[u16], value: &[u16], n_channels_out: u32, n_channels_in: u32) -> bool {
    if clut.ty != StageSig::C_LUT {
        return false;
    }
    let data = match &mut clut.data {
        StageData::Clut(d) => d,
        _ => return false,
    };
    let n_in = n_channels_in as usize;
    let n_out = n_channels_out as usize;
    if at.len() < n_in || value.len() < n_out {
        return false;
    }
    let p = &data.params;

    let index: i32 = match n_channels_in {
        4 => {
            let (x0, y0, z0, w0) = match (
                node_index(at[0], p.domain[0]),
                node_index(at[1], p.domain[1]),
                node_index(at[2], p.domain[2]),
                node_index(at[3], p.domain[3]),
            ) {
                (Some(x), Some(y), Some(z), Some(w)) => (x, y, z, w),
                _ => return false, // Not on exact node
            };
            (p.opta[3] as i32)
                .wrapping_mul(x0)
                .wrapping_add((p.opta[2] as i32).wrapping_mul(y0))
                .wrapping_add((p.opta[1] as i32).wrapping_mul(z0))
                .wrapping_add((p.opta[0] as i32).wrapping_mul(w0))
        }
        3 => {
            let (x0, y0, z0) = match (
                node_index(at[0], p.domain[0]),
                node_index(at[1], p.domain[1]),
                node_index(at[2], p.domain[2]),
            ) {
                (Some(x), Some(y), Some(z)) => (x, y, z),
                _ => return false,
            };
            (p.opta[2] as i32)
                .wrapping_mul(x0)
                .wrapping_add((p.opta[1] as i32).wrapping_mul(y0))
                .wrapping_add((p.opta[0] as i32).wrapping_mul(z0))
        }
        1 => match node_index(at[0], p.domain[0]) {
            Some(x0) => (p.opta[0] as i32).wrapping_mul(x0),
            None => return false,
        },
        _ => return false, // C signals "(internal) %d Channels are not supported on PatchLUT"
    };

    let tab = match &mut data.table {
        ClutTable::U16(a) => a,
        ClutTable::F32(_) => return false,
    };
    if index < 0 || index as usize + n_out > tab.len() {
        return false;
    }
    let index = index as usize;
    if Arc::get_mut(tab).is_none() {
        *tab = Arc::from(tab.to_vec());
    }
    let t = Arc::get_mut(tab).expect("unique after copy");
    t[index..index + n_out].copy_from_slice(&value[..n_out]);
    true
}

/// C: `WhitesAreEqual` (src/cmsopt.c). True when the whites match, or when they differ so much (more than
/// 0xf000 at the first differing index checked) that the fixup should be avoided. Order matters: for each
/// index the big-difference test comes before the plain inequality test.
pub fn whites_are_equal(n: u32, white1: &[u16], white2: &[u16]) -> bool {
    for i in 0..n as usize {
        // C computes this in int after promotion of the unsigned shorts.
        if (white1[i] as i32 - white2[i] as i32).abs() > 0xf000 {
            return true; // Values are so extremely different that the fixup should be avoided
        }
        if white1[i] != white2[i] {
            return false;
        }
    }
    true
}

/// C: `FixWhiteMisalignment` (src/cmsopt.c). Locates the node for the white point and fixes it to pure white
/// in order to avoid scum dots. Returns true for "already fine or patched", false when the colour spaces have
/// no end points, the channel counts do not match, or the stage pattern is not Prelin/CLUT/Postlin in any of
/// the four accepted combinations. A failing `patch_lut` is ignored, as in C. `ctx` is needed to reverse the
/// post-linearization curves.
pub fn fix_white_misalignment(
    ctx: &Context,
    lut: &mut Pipeline,
    entry_color_space: ColorSpaceSig,
    exit_color_space: ColorSpaceSig,
) -> bool {
    let ep_in = match end_points_by_space(entry_color_space) {
        Some(e) => e,
        None => return false,
    };
    let ep_out = match end_points_by_space(exit_color_space) {
        Some(e) => e,
        None => return false,
    };
    let n_ins = ep_in.n_outputs;
    let n_outs = ep_out.n_outputs;
    let white_point_in = ep_in.white;
    let white_point_out = ep_out.white;

    // It needs to be fixed?
    if lut.input_channels() != n_ins {
        return false;
    }
    if lut.output_channels() != n_outs {
        return false;
    }

    let mut obtained_out = [0u16; MAX_CHANNELS];
    lut.eval16(white_point_in, &mut obtained_out);

    if whites_are_equal(n_outs, white_point_out, &obtained_out) {
        return true; // whites already match
    }

    // Check if the LUT comes as Prelin, CLUT or Postlin. We allow all combinations
    let cs = StageSig::CURVE_SET;
    let cl = StageSig::C_LUT;
    let (pre, clut_idx, post): (Option<usize>, usize, Option<usize>) =
        if lut.check_and_retrieve(&[cs, cl, cs]).is_some() {
            (Some(0), 1, Some(2))
        } else if lut.check_and_retrieve(&[cs, cl]).is_some() {
            (Some(0), 1, None)
        } else if lut.check_and_retrieve(&[cl, cs]).is_some() {
            (None, 0, Some(1))
        } else if lut.check_and_retrieve(&[cl]).is_some() {
            (None, 0, None)
        } else {
            return false;
        };

    let mut white_in = [0u16; MAX_CHANNELS];
    let mut white_out = [0u16; MAX_CHANNELS];

    // We need to interpolate white points of both, pre and post curves
    match pre.and_then(|i| lut.stages()[i].curve_set()) {
        Some(curves) => {
            for i in 0..n_ins as usize {
                white_in[i] = match curves.get(i) {
                    Some(c) => c.eval16(white_point_in[i]),
                    None => white_point_in[i],
                };
            }
        }
        None => {
            for i in 0..n_ins as usize {
                white_in[i] = white_point_in[i];
            }
        }
    }

    // If any post-linearization, we need to find how is represented white before the curve, do
    // a reverse interpolation in this case.
    match post.and_then(|i| lut.stages()[i].curve_set()) {
        Some(curves) => {
            for i in 0..n_outs as usize {
                let inverse = curves.get(i).and_then(|c| c.reverse(ctx).ok());
                white_out[i] = match inverse {
                    None => white_point_out[i],
                    Some(inv) => inv.eval16(white_point_out[i]),
                };
            }
        }
        None => {
            for i in 0..n_outs as usize {
                white_out[i] = white_point_out[i];
            }
        }
    }

    // Ok, proceed with patching. May fail and we don't care if it fails
    let _ = patch_lut(&mut lut.stages_mut()[clut_idx], &white_in, &white_out, n_outs, n_ins);

    true
}

/// C: `SlopeLimiting` (src/cmsopt.c). Normalizes the endpoints of a tabulated curve by slope limiting the
/// first and last 2%. Descending curves are handled as well. Mutates the 16-bit table in place.
pub fn slope_limiting(g: &mut ToneCurve) {
    let n_entries = g.table16().len() as i32;
    let at_begin = libm::floor(n_entries as f64 * 0.02 + 0.5) as i32; // Cutoff at 2%
    let at_end = n_entries - at_begin - 1; // And 98%

    let (begin_val, end_val): (i32, i32) = if g.is_descending() { (0xffff, 0) } else { (0, 0xffff) };

    let t = g.table16_mut();

    // Compute slope and offset for begin of curve
    let val = t[at_begin as usize] as f64;
    let slope = (val - begin_val as f64) / at_begin as f64;
    let beta = val - slope * at_begin as f64;

    for i in 0..at_begin {
        t[i as usize] = quick_saturate_word(i as f64 * slope + beta);
    }

    // Compute slope and offset for the end
    let val = t[at_end as usize] as f64;
    let slope = (end_val as f64 - val) / at_begin as f64; // at_begin holds the X interval, which is same in both cases
    let beta = val - slope * at_end as f64;

    for i in at_end..n_entries {
        t[i as usize] = quick_saturate_word(i as f64 * slope + beta);
    }
}

/// Puts the stages unlinked from `src` back where they were (C: the `Error:` label of `OptimizeByResampling`).
fn restore_stages(src: &mut Pipeline, keep_pre: Option<Stage>, keep_post: Option<Stage>) {
    if let Some(s) = keep_pre {
        let _ = src.insert_stage(StageLoc::Begin, s);
    }
    if let Some(s) = keep_post {
        let _ = src.insert_stage(StageLoc::End, s);
    }
}

/// Builds the optimized evaluator of the resampled pipeline: the plain CLUT evaluator, or the
/// pre-curves/CLUT/post-curves one. C: the tail of `OptimizeByResampling`. `None` when `PrelinOpt16alloc` fails.
fn build_resample_eval(dest: &Pipeline, clut_idx: usize, pre_idx: Option<usize>, post_idx: Option<usize>) -> Option<OptEval> {
    let (params, table) = match &dest.stages()[clut_idx].data {
        StageData::Clut(d) => match &d.table {
            ClutTable::U16(t) => (d.params.clone(), t.clone()),
            ClutTable::F32(_) => return None,
        },
        _ => return None,
    };
    let clut = Lerp16Table { params, table };
    if pre_idx.is_none() && post_idx.is_none() {
        return Some(OptEval::Clut(clut));
    }
    let set_in = pre_idx.and_then(|i| dest.stages()[i].curve_set());
    let set_out = post_idx.and_then(|i| dest.stages()[i].curve_set());
    Prelin16::alloc(clut, dest.input_channels(), set_in, dest.output_channels(), set_out).ok().map(OptEval::Prelin16)
}

/// C: `OptimizeByResampling` (src/cmsopt.c). Replaces `lut` by a CLUT (plus optional kept pre/post curves)
/// sampled from the original pipeline. Returns false and leaves `lut` as it was (stages restored in order)
/// for float formats, unknown colour spaces, 16-bit Lab input (unless forced) or an allocation/sampling failure.
// DIVERGENCE(opt-resample): C installs the evaluator (sharing the CLUT table by pointer), runs
// FixWhiteMisalignment (which patches that table in place), and the evaluator sees the patch. Tables are
// `Arc<[u16]>` here (PLAN D5), so the white fixup copies the table; the evaluator is therefore rebuilt from the
// patched stage after the fixup. The fixup itself still evaluates through the first evaluator, as in C.
// A `PrelinOpt16alloc` failure returns false with `lut` restored (C has already freed the source then).
pub fn optimize_by_resampling(
    ctx: &Context,
    lut: &mut Pipeline,
    intent: u32,
    in_fmt: &mut PixelFormat,
    out_fmt: &mut PixelFormat,
    flags: &mut u32,
) -> bool {
    // This is a lossy optimization! does not apply in floating-point cases
    if in_fmt.is_float() || out_fmt.is_float() {
        return false;
    }

    let color_space = icc_color_space(in_fmt.colorspace() as i32);
    let output_color_space = icc_color_space(out_fmt.colorspace() as i32);

    // Color space must be specified
    if color_space.0 == 0 || output_color_space.0 == 0 {
        return false;
    }

    // For empty LUTs, 2 points are enough
    let n_grid_points = if lut.stage_count() == 0 {
        2
    } else {
        let n = reasonable_gridpoints_by_colorspace(color_space, *flags);
        // Lab16 as input cannot be optimized by a CLUT due to centering issues
        if *flags & FLAGS_FORCE_CLUT == 0 && color_space == ColorSpaceSig::LAB && in_fmt.bytes() == 2 {
            return false;
        }
        n
    };

    // Allocate an empty LUT
    let mut dest = match Pipeline::new(lut.input_channels(), lut.output_channels()) {
        Ok(p) => p,
        Err(_) => return false,
    };

    let mut keep_pre: Option<Stage> = None;
    let mut keep_post: Option<Stage> = None;
    let mut pre_idx: Option<usize> = None;
    let mut post_idx: Option<usize> = None;

    // Prelinearization tables are kept unless indicated by flags
    if *flags & FLAGS_CLUT_PRE_LINEARIZATION != 0 {
        if let Some(pre) = lut.first_stage() {
            if pre.ty == StageSig::CURVE_SET && !all_curves_are_linear(pre) {
                let new_pre = pre.clone();
                if dest.insert_stage(StageLoc::Begin, new_pre).is_err() {
                    return false; // nothing unlinked yet
                }
                pre_idx = Some(0);
                // Remove prelinearization. The sampling is applied after this stage.
                keep_pre = lut.unlink_stage(StageLoc::Begin);
            }
        }
    }

    // Allocate the CLUT and add it to the destination LUT
    let clut = match Stage::alloc_clut_16bit(ctx, n_grid_points, lut.input_channels(), lut.output_channels(), None) {
        Ok(c) => c,
        Err(_) => {
            restore_stages(lut, keep_pre, keep_post);
            return false;
        }
    };
    if dest.insert_stage(StageLoc::End, clut).is_err() {
        restore_stages(lut, keep_pre, keep_post);
        return false;
    }
    let clut_idx = dest.stage_count() as usize - 1;

    // Postlinearization tables are kept unless indicated by flags
    if *flags & FLAGS_CLUT_POST_LINEARIZATION != 0 {
        if let Some(post) = lut.last_stage() {
            if post.ty == StageSig::CURVE_SET && !all_curves_are_linear(post) {
                let new_post = post.clone();
                if dest.insert_stage(StageLoc::End, new_post).is_err() {
                    restore_stages(lut, keep_pre, keep_post);
                    return false;
                }
                post_idx = Some(dest.stage_count() as usize - 1);
                keep_post = lut.unlink_stage(StageLoc::End);
            }
        }
    }

    // Now its time to do the sampling. The source LUT without pre/post curves is the sampled function.
    let sampled = {
        let src: &Pipeline = lut;
        let mut sampler = |i: &[u16], o: &mut [u16]| xform_sampler16(i, o, src);
        dest.stages_mut()[clut_idx].sample_clut_16bit(&mut sampler, 0)
    };
    if !sampled {
        restore_stages(lut, keep_pre, keep_post);
        return false;
    }

    let eval = match build_resample_eval(&dest, clut_idx, pre_idx, post_idx) {
        Some(e) => e,
        None => {
            restore_stages(lut, keep_pre, keep_post);
            return false;
        }
    };
    dest.set_optimized(Box::new(eval));

    // Don't fix white on absolute colorimetric
    if intent == INTENT_ABSOLUTE_COLORIMETRIC {
        *flags |= FLAGS_NOWHITEONWHITEFIXUP;
    }

    if *flags & FLAGS_NOWHITEONWHITEFIXUP == 0 {
        let _ = fix_white_misalignment(ctx, &mut dest, color_space, output_color_space);
        // See DIVERGENCE above: make the evaluator see a patched table.
        if let Some(e) = build_resample_eval(&dest, clut_idx, pre_idx, post_idx) {
            dest.set_optimized(Box::new(e));
        }
    }

    // Done: the old source pipeline and the kept stages are dropped.
    drop(keep_pre);
    drop(keep_post);
    *lut = dest;
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whites_equal_cases() {
        assert!(whites_are_equal(3, &[1, 2, 3], &[1, 2, 3]));
        assert!(!whites_are_equal(3, &[1, 2, 3], &[1, 2, 4]));
        assert!(whites_are_equal(3, &[0, 5, 3], &[0xf001, 9, 3]));
        assert!(!whites_are_equal(3, &[0, 5, 3], &[0xf000, 9, 3]));
    }

    #[test]
    fn slope_limiting_ascending_pins_ends() {
        let ctx = Context::new();
        let tab: alloc::vec::Vec<u16> = (0..4096u32).map(|i| (i * 16).min(65535) as u16).collect();
        let mut g = ToneCurve::build_tabulated16(&ctx, &tab).unwrap();
        slope_limiting(&mut g);
        assert_eq!(g.table16()[0], 0);
        assert_eq!(g.table16()[4095], 0xffff);
    }

    #[test]
    fn resampling_rejects_float_and_restores_prelin() {
        use crate::format::{TYPE_RGB_16, TYPE_RGB_FLT};
        let ctx = Context::new();
        let g = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
        let mut p = Pipeline::new(3, 3).unwrap();
        p.insert_stage(
            StageLoc::End,
            Stage::alloc_tone_curves(&ctx, 3, Some(&[g.clone(), g.clone(), g])).unwrap(),
        )
        .unwrap();
        let (mut i, mut o, mut f) = (TYPE_RGB_FLT, TYPE_RGB_16, 0u32);
        assert!(!optimize_by_resampling(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!(p.stage_count(), 1);
        let (mut i, mut o, mut f) = (TYPE_RGB_16, TYPE_RGB_16, FLAGS_CLUT_PRE_LINEARIZATION);
        assert!(optimize_by_resampling(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        // pre-curves kept + CLUT
        assert_eq!(p.stage_count(), 2);
    }
}
