//! Join-curves optimization. Unit: opt-join-curves. C: `OptimizeByJoiningCurves` (src/cmsopt.c).
//!
//! A pipeline that holds only curve stages is sampled along a 4096-point gray ramp in float, and the result
//! becomes one tabulated curve per channel. The optimized pipeline then evaluates through 8-bit or 16-bit
//! lookup tables, or is the identity when every joined curve is linear.
use crate::context::Context;
use crate::fixed::quick_saturate_word;
use crate::format::PixelFormat;
use crate::gamma::ToneCurve;
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::opt::eval::{all_curves_are_linear, Curves16Data, OptEval};
use crate::sig::{StageSig, FLAGS_NOCACHE};
use crate::types::MAX_CHANNELS;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// C: `PRELINEARIZATION_POINTS`.
const PRELINEARIZATION_POINTS: usize = 4096;

/// C: `OptimizeByJoiningCurves` (src/cmsopt.c). Returns `false` (pipeline untouched) for float formats or when
/// a stage is not a curve set. On success `lut` is replaced and `flags` gains `NOCACHE`.
// DIVERGENCE(opt-join-curves): any allocation failure returns `false` with `lut` untouched, as the C `Error` path does.
pub fn optimize_by_joining_curves(
    ctx: &Context,
    lut: &mut Pipeline,
    _intent: u32,
    in_fmt: &mut PixelFormat,
    out_fmt: &mut PixelFormat,
    flags: &mut u32,
) -> bool {
    // This is a lossy optimization! does not apply in floating-point cases
    if in_fmt.is_float() || out_fmt.is_float() {
        return false;
    }
    // Only curves in this LUT?
    if lut.stages().iter().any(|s| s.implements() != StageSig::CURVE_SET) {
        return false;
    }
    let n_in = lut.input_channels() as usize;
    if n_in == 0 || n_in >= MAX_CHANNELS {
        return false;
    }
    let mut dest = match Pipeline::new(lut.input_channels(), lut.output_channels()) {
        Ok(p) => p,
        Err(_) => return false,
    };

    // Compute 16 bit result by using floating point
    let mut tables: Vec<Vec<u16>> = Vec::with_capacity(n_in);
    for _ in 0..n_in {
        let mut v = Vec::new();
        if v.try_reserve_exact(PRELINEARIZATION_POINTS).is_err() {
            return false;
        }
        tables.push(v);
    }
    let mut in_f = [0f32; MAX_CHANNELS];
    let mut out_f = [0f32; MAX_CHANNELS];
    for i in 0..PRELINEARIZATION_POINTS {
        let x = (i as f64 / (PRELINEARIZATION_POINTS - 1) as f64) as f32;
        for slot in in_f.iter_mut().take(n_in) {
            *slot = x;
        }
        lut.eval_f32(&in_f, &mut out_f);
        for (j, t) in tables.iter_mut().enumerate() {
            t.push(quick_saturate_word(out_f[j] as f64 * 65535.0));
        }
    }
    let mut gamma: Vec<ToneCurve> = Vec::with_capacity(n_in);
    for t in &tables {
        match ToneCurve::build_tabulated16(ctx, t) {
            Ok(c) => gamma.push(c),
            Err(_) => return false,
        }
    }
    let obtained = match Stage::alloc_tone_curves(ctx, n_in as u32, Some(&gamma)) {
        Ok(s) => s,
        Err(_) => return false,
    };

    // Maybe the curves are linear at the end
    if !all_curves_are_linear(&obtained) {
        let is8 = in_fmt.bytes() == 1;
        let n_curves = n_in as u32;
        // C builds the tables from the curves held by the inserted stage; they are the same curves.
        let c16 = match Curves16Data::alloc(n_curves, if is8 { 256 } else { 65536 }, &gamma) {
            Ok(c) => c,
            Err(_) => return false,
        };
        if dest.insert_stage(StageLoc::Begin, obtained).is_err() {
            return false;
        }
        *flags |= FLAGS_NOCACHE;
        dest.set_optimized(Box::new(if is8 { OptEval::Curves8(c16) } else { OptEval::Curves16(c16) }));
    } else {
        // LUT optimizes to nothing. Set the identity LUT
        let id = match Stage::alloc_identity(n_in as u32) {
            Ok(s) => s,
            Err(_) => return false,
        };
        if dest.insert_stage(StageLoc::Begin, id).is_err() {
            return false;
        }
        *flags |= FLAGS_NOCACHE;
        dest.set_optimized(Box::new(OptEval::Identity { n_channels: dest.input_channels() }));
    }
    *lut = dest;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{TYPE_GRAY_8, TYPE_RGB_16, TYPE_RGB_FLT};

    fn curve_pipe(ctx: &Context, g: f64) -> Pipeline {
        let c = ToneCurve::build_gamma(ctx, g).unwrap();
        let mut p = Pipeline::new(3, 3).unwrap();
        p.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 3, Some(&[c.clone(), c.clone(), c])).unwrap())
            .unwrap();
        p
    }

    #[test]
    fn linear_becomes_identity() {
        let ctx = Context::new();
        let mut p = curve_pipe(&ctx, 1.0);
        let (mut i, mut o, mut f) = (TYPE_RGB_16, TYPE_RGB_16, 0u32);
        assert!(optimize_by_joining_curves(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!(f & FLAGS_NOCACHE, FLAGS_NOCACHE);
        assert_eq!(p.stage_count(), 1);
        let mut out = [0u16; 3];
        p.eval16(&[1, 2, 3], &mut out);
        assert_eq!(out, [1, 2, 3]);
    }

    #[test]
    fn gamma_joined_8_and_16() {
        let ctx = Context::new();
        for fmt in [TYPE_GRAY_8, TYPE_RGB_16] {
            let mut p = curve_pipe(&ctx, 2.2);
            let (mut i, mut o, mut f) = (fmt, fmt, 0u32);
            assert!(optimize_by_joining_curves(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
            let mut out = [0u16; 3];
            p.eval16(&[0x8000; 3], &mut out);
            assert!(out[0] > 0x2000 && out[0] < 0x6000);
        }
    }

    #[test]
    fn rejects_float_and_non_curves() {
        let ctx = Context::new();
        let mut p = curve_pipe(&ctx, 2.2);
        let (mut i, mut o, mut f) = (TYPE_RGB_FLT, TYPE_RGB_16, 0u32);
        assert!(!optimize_by_joining_curves(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!(f, 0);
        p.insert_stage(StageLoc::End, Stage::alloc_identity(3).unwrap()).unwrap();
        let (mut i, mut o) = (TYPE_RGB_16, TYPE_RGB_16);
        assert!(!optimize_by_joining_curves(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!(p.stage_count(), 2);
    }
}
