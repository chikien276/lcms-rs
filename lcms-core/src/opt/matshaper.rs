//! Matrix-shaper optimization. Unit: opt-matshaper. C: `OptimizeMatrixShaper` and helpers (src/cmsopt.c).
//!
//! A Curves-Matrix-Curves or Curves-Matrix-Matrix-Curves RGB pipeline with 8-bit input is turned into a
//! 1.14 fixed-point evaluator: three 256-entry input shapers, a 3x3 integer matrix, and three 16385-entry
//! output shapers. Tables are shared through `Arc`, so a clone of the evaluator (C `DupMatShaper`) is cheap
//! and `Drop` replaces `FreeMatShaper`.
use crate::context::Context;
use crate::fixed::{from_16_to_8, from_8_to_16, quick_saturate_word};
use crate::format::{optimized_sh, PixelFormat};
use crate::gamma::ToneCurve;
use crate::lut::{OptimizedEval16, Pipeline, Stage, StageData, StageLoc};
use crate::math::floor;
use crate::types::{Mat3, Vec3};
use crate::opt::curves::optimize_by_joining_curves;
use crate::pack::registry::formatter_is_8bit;
use crate::sig::{StageSig, FLAGS_NOCACHE};
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// C: `DOUBLE_TO_1FIXED14`. The `as i32` cast saturates (PLAN D9) where C is undefined.
#[inline]
fn double_to_1fixed14(x: f64) -> i32 {
    floor(x * 16384.0 + 0.5) as i32
}

/// C: `MatShaper8Data`. Shared tables, so `Clone` is the C `DupMatShaper`.
#[derive(Clone)]
pub struct MatShaper8 {
    shaper1: [Arc<[i32]>; 3],
    mat: [[i32; 3]; 3],
    off: [i32; 3],
    shaper2: [Arc<[u16]>; 3],
}

impl MatShaper8 {
    /// C: `MatShaperEval16`. Only the low byte of each input is used (the input comes from an 8-bit value).
    // C is UB on signed overflow here (CMS_NO_SANITIZE), so the arithmetic wraps.
    pub fn eval(&self, input: &[u16], out: &mut [u16]) {
        let ri = (input[0] & 0xff) as usize;
        let gi = (input[1] & 0xff) as usize;
        let bi = (input[2] & 0xff) as usize;

        let r = self.shaper1[0][ri];
        let g = self.shaper1[1][gi];
        let b = self.shaper1[2][bi];

        let m = &self.mat;
        let o = &self.off;
        let row = |i: usize| -> i32 {
            m[i][0]
                .wrapping_mul(r)
                .wrapping_add(m[i][1].wrapping_mul(g))
                .wrapping_add(m[i][2].wrapping_mul(b))
                .wrapping_add(o[i])
                .wrapping_add(0x2000)
                >> 14
        };
        let l1 = row(0);
        let l2 = row(1);
        let l3 = row(2);

        let clip = |l: i32| -> usize {
            if l < 0 {
                0
            } else if l > 16384 {
                16384
            } else {
                l as usize
            }
        };
        out[0] = self.shaper2[0][clip(l1)];
        out[1] = self.shaper2[1][clip(l2)];
        out[2] = self.shaper2[2][clip(l3)];
    }
}

impl OptimizedEval16 for MatShaper8 {
    fn eval16(&self, input: &[u16], out: &mut [u16]) {
        self.eval(input, out)
    }
    /// C: `DupMatShaper`.
    fn box_clone(&self) -> Option<Box<dyn OptimizedEval16>> {
        Some(Box::new(self.clone()))
    }
}

/// C: `FillFirstShaper` (src/cmsopt.c). Converts 8 bits to 1.14 after applying the curve.
pub fn fill_first_shaper(curve: &ToneCurve) -> Vec<i32> {
    let mut table = Vec::with_capacity(256);
    for i in 0..256 {
        let r = (i as f64 / 255.0) as f32;
        let y = curve.eval_f32(r);
        if (y as f64) < 131072.0 {
            table.push(double_to_1fixed14(y as f64));
        } else {
            table.push(0x7fffffff);
        }
    }
    table
}

/// C: `FillSecondShaper` (src/cmsopt.c). Converts 1.14 (0x4000 is the last entry) to 16 bits after applying the curve.
pub fn fill_second_shaper(curve: &ToneCurve, is_8bits_output: bool) -> Vec<u16> {
    let mut table = Vec::with_capacity(16385);
    for i in 0..16385 {
        let r = (i as f64 / 16384.0) as f32;
        let mut val = curve.eval_f32(r);
        if val < 0.0 {
            val = 0.0;
        }
        if val > 1.0 {
            val = 1.0;
        }
        if is_8bits_output {
            let w = quick_saturate_word(val as f64 * 65535.0);
            let b = from_16_to_8(w);
            table.push(from_8_to_16(b));
        } else {
            table.push(quick_saturate_word(val as f64 * 65535.0));
        }
    }
    table
}

/// C: `SetMatShaper` (src/cmsopt.c). Installs the evaluator on `dest`. Returns `false` for premultiplied
/// formats (nothing is changed). With an 8-bit output, `out_fmt` gains `OPTIMIZED_SH(1)`.
pub fn set_mat_shaper(
    dest: &mut Pipeline,
    curve1: &[ToneCurve],
    mat: &Mat3,
    off: Option<&[f64]>,
    curve2: &[ToneCurve],
    in_fmt: &PixelFormat,
    out_fmt: &mut PixelFormat,
) -> bool {
    let is8 = formatter_is_8bit(*out_fmt);

    // Cannot use the 8 bit reduction trick here
    if in_fmt.premul() || out_fmt.premul() {
        return false;
    }
    // DIVERGENCE(opt-matshaper): C indexes a curve set shorter than 3, or an offset shorter than 3, out of bounds.
    if curve1.len() < 3 || curve2.len() < 3 || off.map_or(false, |o| o.len() < 3) {
        return false;
    }

    let s1 = |c: &ToneCurve| -> Arc<[i32]> { Arc::from(fill_first_shaper(c)) };
    let s2 = |c: &ToneCurve| -> Arc<[u16]> { Arc::from(fill_second_shaper(c, is8)) };
    let shaper1 = [s1(&curve1[0]), s1(&curve1[1]), s1(&curve1[2])];
    let shaper2 = [s2(&curve2[0]), s2(&curve2[1]), s2(&curve2[2])];

    let mut m = [[0i32; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = double_to_1fixed14(mat.0[i].0[j]);
        }
    }
    let mut o = [0i32; 3];
    if let Some(off) = off {
        for i in 0..3 {
            o[i] = double_to_1fixed14(off[i]);
        }
    }

    // Mark as optimized for faster formatter
    if is8 {
        out_fmt.0 |= optimized_sh(1);
    }
    dest.set_optimized(Box::new(MatShaper8 { shaper1, mat: m, off: o, shaper2 }));
    true
}

/// Reads the 3x3 coefficients of a matrix stage. `None` if it is not a 3x3 matrix stage.
fn matrix_of(s: &Stage) -> Option<(Mat3, Option<Vec<f64>>)> {
    if s.input_channels() != 3 || s.output_channels() != 3 {
        return None;
    }
    match s.data() {
        StageData::Matrix { coeffs, offset } if coeffs.len() >= 9 => {
            let c = coeffs;
            let m = Mat3([
                Vec3([c[0], c[1], c[2]]),
                Vec3([c[3], c[4], c[5]]),
                Vec3([c[6], c[7], c[8]]),
            ]);
            Some((m, offset.clone()))
        }
        _ => None,
    }
}

/// C: `OptimizeMatrixShaper` (src/cmsopt.c). 3-channel, 8-bit input pipelines shaped Curves-Matrix-Curves or
/// Curves-Matrix-Matrix-Curves. On success `lut` is replaced. The results of `OptimizeByJoiningCurves` and
/// `SetMatShaper` are ignored, as in C (a premultiplied format leaves a plain curve-matrix-curve pipeline).
pub fn optimize_matrix_shaper(
    ctx: &Context,
    lut: &mut Pipeline,
    intent: u32,
    in_fmt: &mut PixelFormat,
    out_fmt: &mut PixelFormat,
    flags: &mut u32,
) -> bool {
    // Only works on RGB to RGB
    if in_fmt.channels() != 3 || out_fmt.channels() != 3 {
        return false;
    }
    // Only works on 8 bit input
    if !formatter_is_8bit(*in_fmt) {
        return false;
    }

    let res: Mat3;
    let offset: Option<Vec<f64>>;
    let curve1: usize;
    let curve2: usize;
    let identity_mat;

    let stages = lut.stages();
    if let Some(ix) = crate::lut::stage::check_and_retrieve_stages(
        stages,
        &[StageSig::CURVE_SET, StageSig::MATRIX, StageSig::MATRIX, StageSig::CURVE_SET],
    ) {
        let (m1, off1) = match matrix_of(&stages[ix[1]]) {
            Some(v) => v,
            None => return false,
        };
        let (m2, off2) = match matrix_of(&stages[ix[2]]) {
            Some(v) => v,
            None => return false,
        };
        // Input offset should be zero
        if off1.is_some() {
            return false;
        }
        // Multiply both matrices to get the result
        res = Mat3::per(&m2, &m1);
        // Only 2nd matrix has offset, or it is zero
        offset = off2;
        identity_mat = res.is_identity() && offset.is_none();
        curve1 = ix[0];
        curve2 = ix[3];
    } else if let Some(ix) = crate::lut::stage::check_and_retrieve_stages(
        stages,
        &[StageSig::CURVE_SET, StageSig::MATRIX, StageSig::CURVE_SET],
    ) {
        let (m, off) = match matrix_of(&stages[ix[1]]) {
            Some(v) => v,
            None => return false,
        };
        res = m;
        offset = off;
        identity_mat = res.is_identity() && offset.is_none();
        curve1 = ix[0];
        curve2 = ix[2];
    } else {
        return false; // Not optimizeable this time
    }

    // Allocate an empty LUT
    let mut dest = match Pipeline::new(lut.input_channels(), lut.output_channels()) {
        Ok(p) => p,
        Err(_) => return false,
    };

    // Assemble the new LUT. Leave Src unchanged on failure.
    if dest.insert_stage(StageLoc::Begin, stages[curve1].clone()).is_err() {
        return false;
    }
    if !identity_mat {
        let flat: [f64; 9] = [
            res.0[0].0[0], res.0[0].0[1], res.0[0].0[2],
            res.0[1].0[0], res.0[1].0[1], res.0[1].0[2],
            res.0[2].0[0], res.0[2].0[1], res.0[2].0[2],
        ];
        let st = match Stage::alloc_matrix(3, 3, &flat, offset.as_deref()) {
            Ok(s) => s,
            Err(_) => return false,
        };
        if dest.insert_stage(StageLoc::End, st).is_err() {
            return false;
        }
    }
    if dest.insert_stage(StageLoc::End, stages[curve2].clone()).is_err() {
        return false;
    }

    // If identity on matrix, we can further optimize the curves, so call the join curves routine
    if identity_mat {
        let _ = optimize_by_joining_curves(ctx, &mut dest, intent, in_fmt, out_fmt, flags);
    } else {
        // In this particular optimization, cache does not help as it takes more time to deal with
        // the cache than with the pixel handling
        *flags |= FLAGS_NOCACHE;

        let c1 = stages[curve1].curve_set().unwrap_or(&[]);
        let c2 = stages[curve2].curve_set().unwrap_or(&[]);
        let _ = set_mat_shaper(&mut dest, c1, &res, offset.as_deref(), c2, in_fmt, out_fmt);
    }

    *lut = dest;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{TYPE_ARGB_8_PREMUL, TYPE_RGB_16, TYPE_RGB_8, TYPE_RGB_FLT};

    fn gamma_stage(ctx: &Context, g: f64) -> Stage {
        let c = ToneCurve::build_gamma(ctx, g).unwrap();
        Stage::alloc_tone_curves(ctx, 3, Some(&[c.clone(), c.clone(), c])).unwrap()
    }

    fn pipe(ctx: &Context, mats: &[[f64; 9]]) -> Pipeline {
        let mut p = Pipeline::new(3, 3).unwrap();
        p.insert_stage(StageLoc::End, gamma_stage(ctx, 2.2)).unwrap();
        for m in mats {
            p.insert_stage(StageLoc::End, Stage::alloc_matrix(3, 3, m, None).unwrap()).unwrap();
        }
        p.insert_stage(StageLoc::End, gamma_stage(ctx, 1.0 / 2.2)).unwrap();
        p
    }

    const M: [f64; 9] = [0.9, 0.05, 0.05, 0.1, 0.8, 0.1, 0.0, 0.2, 0.8];

    #[test]
    fn first_shaper_endpoints() {
        let ctx = Context::new();
        let lin = ToneCurve::build_gamma(&ctx, 1.0).unwrap();
        let t = fill_first_shaper(&lin);
        assert_eq!(t.len(), 256);
        assert_eq!(t[0], 0);
        assert_eq!(t[255], 16384);
    }

    #[test]
    fn second_shaper_8bit_is_byte_replicated() {
        let ctx = Context::new();
        let lin = ToneCurve::build_gamma(&ctx, 1.0).unwrap();
        let t = fill_second_shaper(&lin, true);
        assert_eq!(t.len(), 16385);
        assert_eq!(t[0], 0);
        assert_eq!(t[16384], 0xffff);
        assert!(t.iter().all(|&v| (v & 0xff) == (v >> 8)));
    }

    #[test]
    fn optimizes_and_sets_format_bit() {
        let ctx = Context::new();
        let mut p = pipe(&ctx, &[M]);
        let (mut i, mut o, mut f) = (TYPE_RGB_8, TYPE_RGB_8, 0u32);
        assert!(optimize_matrix_shaper(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!(f & FLAGS_NOCACHE, FLAGS_NOCACHE);
        assert!(o.optimized());
        assert!(!i.optimized());
        let mut out = [0u16; 3];
        p.eval16(&[0, 0, 0], &mut out);
        assert_eq!(out, [0, 0, 0]);
        p.eval16(&[0xffff, 0xffff, 0xffff], &mut out);
        assert!(out[1] > 0xe000);
    }

    #[test]
    fn four_stage_with_identity_product_joins_curves() {
        let ctx = Context::new();
        let inv = Mat3::inverse(&Mat3([Vec3([M[0], M[1], M[2]]), Vec3([M[3], M[4], M[5]]), Vec3([M[6], M[7], M[8]])]))
            .unwrap();
        let invf = [
            inv.0[0].0[0], inv.0[0].0[1], inv.0[0].0[2], inv.0[1].0[0], inv.0[1].0[1], inv.0[1].0[2],
            inv.0[2].0[0], inv.0[2].0[1], inv.0[2].0[2],
        ];
        let mut p = pipe(&ctx, &[M, invf]);
        let (mut i, mut o, mut f) = (TYPE_RGB_8, TYPE_RGB_8, 0u32);
        assert!(optimize_matrix_shaper(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert!(!o.optimized());
        assert_eq!(p.stage_count(), 1);
    }

    #[test]
    fn rejects_unsuitable() {
        let ctx = Context::new();
        let (mut f,) = (0u32,);
        let mut p = pipe(&ctx, &[M]);
        let (mut i, mut o) = (TYPE_RGB_16, TYPE_RGB_8);
        assert!(!optimize_matrix_shaper(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        let (mut i, mut o) = (TYPE_RGB_FLT, TYPE_RGB_8);
        assert!(!optimize_matrix_shaper(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        let mut p = pipe(&ctx, &[]);
        let (mut i, mut o) = (TYPE_RGB_8, TYPE_RGB_8);
        assert!(!optimize_matrix_shaper(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
    }

    #[test]
    fn premul_keeps_plain_pipeline() {
        let ctx = Context::new();
        let mut p = pipe(&ctx, &[M]);
        let _ = TYPE_ARGB_8_PREMUL;
        let (mut i, mut o, mut f) = (PixelFormat(TYPE_RGB_8.0 | crate::format::premul_sh(1)), TYPE_RGB_8, 0u32);
        assert!(optimize_matrix_shaper(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!(p.stage_count(), 3);
        assert!(!o.optimized());
    }
}
