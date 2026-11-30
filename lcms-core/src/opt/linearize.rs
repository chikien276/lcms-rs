//! Linearization optimization (unit opt-linearize). C: `OptimizeByComputingLinearization` (src/cmsopt.c).
//!
//! For an RGB to RGB pipeline the gray ramp is sampled, slope limited and used as a prelinearization curve set.
//! The pipeline preceded by the inverse curves is resampled into a CLUT. The result is curves plus CLUT, with an
//! 8-bit (`PrelinEval8`) or 16-bit (`PrelinEval16`) evaluator.
use crate::context::Context;
use crate::fixed::quick_saturate_word;
use crate::format::{PixelFormat, PT_RGB};
use crate::gamma::ToneCurve;
use crate::lut::{Pipeline, Stage, StageData, StageLoc};
use crate::opt::eval::{is_degenerated, Lerp16Table, OptEval, Prelin16};
use crate::opt::prelin8::Prelin8;
use crate::opt::resample::{fix_white_misalignment, slope_limiting, xform_sampler16, PRELINEARIZATION_POINTS};
use crate::pcs::spaces::{icc_color_space, reasonable_gridpoints_by_colorspace};
use crate::sig::{
    ColorSpaceSig, StageSig, FLAGS_CLUT_PRE_LINEARIZATION, FLAGS_NOWHITEONWHITEFIXUP, INTENT_ABSOLUTE_COLORIMETRIC,
};
use crate::types::MAX_CHANNELS;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

/// Builds the evaluator of the optimized pipeline from its (curves, CLUT) stages.
fn build_evaluator(opt: &Pipeline, is8: bool) -> Option<OptEval8Or16> {
    let curves = opt.stages().first()?.curve_set()?;
    let clut = match &opt.stages().get(1)?.data {
        StageData::Clut(d) => d,
        _ => return None,
    };
    let table = match &clut.table {
        crate::lut::ClutTable::U16(a) => a.clone(),
        _ => return None,
    };
    let lt = Lerp16Table { params: clut.params.clone(), table };
    if is8 {
        Prelin8::alloc(lt, Some(curves)).ok().map(OptEval8Or16::P8)
    } else {
        Prelin16::alloc(lt, 3, Some(curves), 3, None).ok().map(OptEval8Or16::P16)
    }
}

enum OptEval8Or16 {
    P8(Prelin8),
    P16(Prelin16),
}

fn install(opt: &mut Pipeline, e: OptEval8Or16) {
    match e {
        OptEval8Or16::P8(p) => opt.set_optimized(Box::new(p)),
        OptEval8Or16::P16(p) => opt.set_optimized(Box::new(OptEval::Prelin16(p))),
    }
}

/// C: `OptimizeByComputingLinearization` (src/cmsopt.c). Returns `false` (pipeline untouched) when the
/// optimization does not apply or fails; on success `lut` is replaced and `flags` may gain `NOWHITEONWHITEFIXUP`.
// DIVERGENCE(opt-linearize): allocation or channel mismatch failures return false with `lut` untouched, as the C
// `Error` path does. C hardcodes 3 channels for the 16-bit evaluator; a pipeline whose input is not 3 channels
// returns false here instead of undefined behaviour. The CLUT patched by the white fixup is not shared in place
// with the evaluator (`Arc` table), so the evaluator is rebuilt from the patched CLUT afterwards. Same result.
pub fn optimize_by_computing_linearization(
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
    // Only on chunky RGB
    if in_fmt.colorspace() != PT_RGB || in_fmt.planar() {
        return false;
    }
    if out_fmt.colorspace() != PT_RGB || out_fmt.planar() {
        return false;
    }
    let is8 = in_fmt.bytes() == 1;
    // On 16 bits, user has to specify the feature
    if !is8 && *flags & FLAGS_CLUT_PRE_LINEARIZATION == 0 {
        return false;
    }

    let color_space = icc_color_space(in_fmt.colorspace() as i32);
    let output_color_space = icc_color_space(out_fmt.colorspace() as i32);
    // Color space must be specified
    if color_space == ColorSpaceSig(0) || output_color_space == ColorSpaceSig(0) {
        return false;
    }
    let n_grid_points = reasonable_gridpoints_by_colorspace(color_space, *flags);

    let n_in = lut.input_channels() as usize;
    let n_out = lut.output_channels();
    if n_in == 0 || n_in != 3 {
        return false;
    }

    // If the last stage of the original lut are curves, and those curves are degenerated, it is likely the
    // transform is squeezing and clipping the output from previous CLUT. We cannot optimize this case.
    match lut.last_stage() {
        None => return false,
        Some(last) => {
            if last.ty == StageSig::CURVE_SET {
                if let Some(cs) = last.curve_set() {
                    if cs.iter().any(is_degenerated) {
                        return false;
                    }
                }
            }
        }
    }

    // Populate the curves with the gray ramp
    let mut tables: Vec<Vec<u16>> = vec![vec![0u16; PRELINEARIZATION_POINTS as usize]; n_in];
    let mut in_f = [0f32; MAX_CHANNELS];
    let mut out_f = [0f32; MAX_CHANNELS];
    for i in 0..PRELINEARIZATION_POINTS as usize {
        let v = (i as f64 / (PRELINEARIZATION_POINTS - 1) as f64) as f32;
        for slot in in_f.iter_mut().take(n_in) {
            *slot = v;
        }
        lut.eval_f32(&in_f, &mut out_f);
        for (t, tab) in tables.iter_mut().enumerate() {
            tab[i] = quick_saturate_word(out_f[t] as f64 * 65535.0);
        }
    }
    let mut trans: Vec<ToneCurve> = Vec::with_capacity(n_in);
    for t in &tables {
        match ToneCurve::build_tabulated16(ctx, t) {
            Ok(c) => trans.push(c),
            Err(_) => return false,
        }
    }

    // Slope-limit the obtained curves
    for c in trans.iter_mut() {
        slope_limiting(c);
    }

    // Check for validity
    for c in &trans {
        if !c.is_monotonic() || is_degenerated(c) {
            return false;
        }
    }

    // Invert curves if possible
    let mut trans_reverse: Vec<ToneCurve> = Vec::with_capacity(n_in);
    for c in &trans {
        match c.reverse_ex(ctx, PRELINEARIZATION_POINTS) {
            Ok(r) => trans_reverse.push(r),
            Err(_) => return false,
        }
    }

    // Now insert the reversed curves at the begin of transform
    let mut lut_plus_curves = match lut.dup() {
        Ok(p) => p,
        Err(_) => return false,
    };
    let rev_stage = match Stage::alloc_tone_curves(ctx, n_in as u32, Some(&trans_reverse)) {
        Ok(s) => s,
        Err(_) => return false,
    };
    if lut_plus_curves.insert_stage(StageLoc::Begin, rev_stage).is_err() {
        return false;
    }

    // Create the result LUT
    let mut optimized = match Pipeline::new(n_in as u32, n_out) {
        Ok(p) => p,
        Err(_) => return false,
    };
    let prelin = match Stage::alloc_tone_curves(ctx, n_in as u32, Some(&trans)) {
        Ok(s) => s,
        Err(_) => return false,
    };
    if optimized.insert_stage(StageLoc::Begin, prelin).is_err() {
        return false;
    }

    // Allocate the CLUT for result, and add it to the destination LUT
    let mut clut = match Stage::alloc_clut_16bit(ctx, n_grid_points, n_in as u32, n_out, None) {
        Ok(s) => s,
        Err(_) => return false,
    };
    // Resample the LUT
    {
        let mut sampler = |i: &[u16], o: &mut [u16]| xform_sampler16(i, o, &lut_plus_curves);
        if !clut.sample_clut_16bit(&mut sampler, 0) {
            return false;
        }
    }
    if optimized.insert_stage(StageLoc::End, clut).is_err() {
        return false;
    }
    drop(lut_plus_curves);

    // Set the evaluator
    match build_evaluator(&optimized, is8) {
        Some(e) => install(&mut optimized, e),
        None => return false,
    }

    // Don't fix white on absolute colorimetric
    if intent == INTENT_ABSOLUTE_COLORIMETRIC {
        *flags |= FLAGS_NOWHITEONWHITEFIXUP;
    }
    if *flags & FLAGS_NOWHITEONWHITEFIXUP == 0 {
        if !fix_white_misalignment(ctx, &mut optimized, color_space, output_color_space) {
            return false;
        }
        // The fixup may have patched the CLUT (C patches it in place under the evaluator).
        match build_evaluator(&optimized, is8) {
            Some(e) => install(&mut optimized, e),
            None => return false,
        }
    }

    *lut = optimized;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{TYPE_GRAY_8, TYPE_RGB_16, TYPE_RGB_8, TYPE_RGB_FLT};

    fn gamma_pipe(ctx: &Context, g: f64) -> Pipeline {
        let c = ToneCurve::build_gamma(ctx, g).unwrap();
        let mut p = Pipeline::new(3, 3).unwrap();
        p.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 3, Some(&[c.clone(), c.clone(), c])).unwrap())
            .unwrap();
        p
    }

    #[test]
    fn rejects_formats() {
        let ctx = Context::new();
        for (i, o, f) in [
            (TYPE_RGB_FLT, TYPE_RGB_16, 0u32),
            (TYPE_GRAY_8, TYPE_RGB_8, 0),
            (TYPE_RGB_16, TYPE_RGB_16, 0), // 16 bits needs the flag
        ] {
            let mut p = gamma_pipe(&ctx, 2.2);
            let (mut i, mut o, mut f) = (i, o, f);
            assert!(!optimize_by_computing_linearization(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
            assert_eq!(p.stage_count(), 1);
        }
    }

    #[test]
    fn gamma_8_and_16() {
        let ctx = Context::new();
        for (fmt, fl) in [(TYPE_RGB_8, 0u32), (TYPE_RGB_16, FLAGS_CLUT_PRE_LINEARIZATION)] {
            let mut p = gamma_pipe(&ctx, 2.2);
            let (mut i, mut o, mut f) = (fmt, fmt, fl);
            assert!(optimize_by_computing_linearization(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
            assert_eq!(p.stage_count(), 2);
            let mut out = [0u16; 3];
            p.eval16(&[0x8000; 3], &mut out);
            assert!(out[0] > 0x2000 && out[0] < 0x6000);
        }
    }
}
