//! Stage evaluators for curve sets and matrices, plus the Lab/XYZ PCS stages of `cmslut.c`.
//! Unit: lut-stage-eval-pcs.
//!
//! The evaluators are free functions taking the stage (the C `EvalPtr` convention), like
//! `evaluate_clut_float` in `clut.rs`. The pipeline unit dispatches on `StageData`.
//! Constructors are `Stage::alloc_*` / `Stage::normalize_*` associated functions.
use super::{Stage, StageData};
use crate::context::Context;
use crate::error::Result;
use crate::gamma::ToneCurve;
use crate::pcs::lab::{lab_to_xyz, xyz_to_lab, MAX_ENCODEABLE_XYZ};
use crate::sig::StageSig;
use crate::types::{CieLab, CieXyz};
use alloc::vec::Vec;

/// C: `EvaluateCurves` (src/cmslut.c). One tone curve per channel.
/// C silently returns when the payload is NULL, which cannot happen for a Rust curve-set stage.
pub fn evaluate_curves(input: &[f32], out: &mut [f32], mpe: &Stage) {
    match &mpe.data {
        StageData::Curves(curves) => {
            for (i, c) in curves.iter().enumerate() {
                out[i] = c.eval_f32(input[i]);
            }
        }
        _ => debug_assert!(false, "EvaluateCurves on a stage without curves"),
    }
}

/// C: `EvaluateMatrix` (src/cmslut.c). The accumulator is `f64`: `Tmp += In[j] * M[i*cols+j]` with the
/// float input promoted to double, in column order, then the offset, then one cast to `f32`.
pub fn evaluate_matrix(input: &[f32], out: &mut [f32], mpe: &Stage) {
    match &mpe.data {
        StageData::Matrix { coeffs, offset } => {
            let n_in = mpe.n_in as usize;
            for i in 0..mpe.n_out as usize {
                let mut tmp: f64 = 0.0;
                for j in 0..n_in {
                    tmp += (input[j] as f64) * coeffs[i * n_in + j];
                }
                if let Some(o) = offset {
                    tmp += o[i];
                }
                out[i] = tmp as f32;
            }
        }
        _ => debug_assert!(false, "EvaluateMatrix on a stage without a matrix"),
    }
}

/// C: `EvaluateLab2XYZ` (src/cmslut.c). V4 Lab in 0..1 to XYZ scaled by `1/MAX_ENCODEABLE_XYZ`.
pub fn evaluate_lab2xyz(input: &[f32], out: &mut [f32], _mpe: &Stage) {
    let xyz_adj: f64 = MAX_ENCODEABLE_XYZ;
    // V4 rules
    let lab = CieLab {
        L: (input[0] as f64) * 100.0,
        a: (input[1] as f64) * 255.0 - 128.0,
        b: (input[2] as f64) * 255.0 - 128.0,
    };
    let xyz = lab_to_xyz(None, &lab);
    // From XYZ, range 0..1.99997 to 0..1.0
    out[0] = (xyz.X / xyz_adj) as f32;
    out[1] = (xyz.Y / xyz_adj) as f32;
    out[2] = (xyz.Z / xyz_adj) as f32;
}

/// C: `EvaluateXYZ2Lab` (src/cmslut.c). XYZ scaled to 0..1 to V4 Lab in 0..1.
pub fn evaluate_xyz2lab(input: &[f32], out: &mut [f32], _mpe: &Stage) {
    let xyz_adj: f64 = MAX_ENCODEABLE_XYZ;
    // From 0..1.0 to XYZ
    let xyz = CieXyz {
        X: (input[0] as f64) * xyz_adj,
        Y: (input[1] as f64) * xyz_adj,
        Z: (input[2] as f64) * xyz_adj,
    };
    let lab = xyz_to_lab(None, &xyz);
    // From V4 Lab to 0..1.0
    out[0] = (lab.L / 100.0) as f32;
    out[1] = ((lab.a + 128.0) / 255.0) as f32;
    out[2] = ((lab.b + 128.0) / 255.0) as f32;
}

fn diag3(d: f64) -> [f64; 9] {
    [d, 0.0, 0.0, 0.0, d, 0.0, 0.0, 0.0, d]
}

impl Stage {
    /// C: `_cmsStageAllocLab2XYZ` (src/cmslut.c).
    pub fn alloc_lab2xyz() -> Stage {
        Stage::alloc_placeholder(StageSig::LAB2_XYZ, 3, 3, StageData::Lab2Xyz)
    }

    /// C: `_cmsStageAllocXYZ2Lab` (src/cmslut.c).
    pub fn alloc_xyz2lab() -> Stage {
        Stage::alloc_placeholder(StageSig::XYZ2_LAB, 3, 3, StageData::Xyz2Lab)
    }

    /// C: `_cmsStageAllocLabV2ToV4curves` (src/cmslut.c). Three 258-entry tabulated curves that map
    /// v2 L=100 (0xFF00) onto 0xFFFF. `implements` is `LabV2toV4`.
    pub fn alloc_lab_v2_to_v4_curves(ctx: &Context) -> Result<Stage> {
        let mut table: Vec<u16> = Vec::with_capacity(258);
        for i in 0..257i32 {
            table.push(((i * 0xffff + 0x80) >> 8) as u16);
        }
        table.push(0xffff);
        let c0 = ToneCurve::build_tabulated16(ctx, &table)?;
        let curves = [c0.clone(), c0.clone(), c0];
        let mut mpe = Stage::alloc_tone_curves(ctx, 3, Some(&curves))?;
        mpe.implements = StageSig::LAB_V2TO_V4;
        Ok(mpe)
    }

    /// C: `_cmsStageAllocLabV2ToV4` (src/cmslut.c). Diagonal matrix 65535/65280.
    pub fn alloc_lab_v2_to_v4() -> Result<Stage> {
        let mut mpe = Stage::alloc_matrix(3, 3, &diag3(65535.0 / 65280.0), None)?;
        mpe.implements = StageSig::LAB_V2TO_V4;
        Ok(mpe)
    }

    /// C: `_cmsStageAllocLabV4ToV2` (src/cmslut.c). Diagonal matrix 65280/65535.
    pub fn alloc_lab_v4_to_v2() -> Result<Stage> {
        let mut mpe = Stage::alloc_matrix(3, 3, &diag3(65280.0 / 65535.0), None)?;
        mpe.implements = StageSig::LAB_V4TO_V2;
        Ok(mpe)
    }

    /// C: `_cmsStageNormalizeFromLabFloat` (src/cmslut.c). L/100 and (ab+128)/255.
    pub fn normalize_from_lab_float() -> Result<Stage> {
        let a1 = [1.0 / 100.0, 0.0, 0.0, 0.0, 1.0 / 255.0, 0.0, 0.0, 0.0, 1.0 / 255.0];
        let o1 = [0.0, 128.0 / 255.0, 128.0 / 255.0];
        let mut mpe = Stage::alloc_matrix(3, 3, &a1, Some(&o1))?;
        mpe.implements = StageSig::LAB2_FLOAT_PCS;
        Ok(mpe)
    }

    /// C: `_cmsStageNormalizeFromXyzFloat` (src/cmslut.c).
    pub fn normalize_from_xyz_float() -> Result<Stage> {
        let mut mpe = Stage::alloc_matrix(3, 3, &diag3(32768.0 / 65535.0), None)?;
        mpe.implements = StageSig::XYZ2_FLOAT_PCS;
        Ok(mpe)
    }

    /// C: `_cmsStageNormalizeToLabFloat` (src/cmslut.c).
    pub fn normalize_to_lab_float() -> Result<Stage> {
        let a1 = [100.0, 0.0, 0.0, 0.0, 255.0, 0.0, 0.0, 0.0, 255.0];
        let o1 = [0.0, -128.0, -128.0];
        let mut mpe = Stage::alloc_matrix(3, 3, &a1, Some(&o1))?;
        mpe.implements = StageSig::FLOAT_PCS2_LAB;
        Ok(mpe)
    }

    /// C: `_cmsStageNormalizeToXyzFloat` (src/cmslut.c).
    pub fn normalize_to_xyz_float() -> Result<Stage> {
        let mut mpe = Stage::alloc_matrix(3, 3, &diag3(65535.0 / 32768.0), None)?;
        mpe.implements = StageSig::FLOAT_PCS2_XYZ;
        Ok(mpe)
    }

    /// C: `_cmsStageAllocLabPrelin` (src/cmslut.c). Gamma 1.0 on L, parametric type 108 (2.4) on a and b.
    /// C leaks the three curves. Drop frees them here.
    pub fn alloc_lab_prelin(ctx: &Context) -> Result<Stage> {
        let params = [2.4f64];
        let curves = [
            ToneCurve::build_gamma(ctx, 1.0)?,
            ToneCurve::build_parametric(ctx, 108, &params)?,
            ToneCurve::build_parametric(ctx, 108, &params)?,
        ];
        Stage::alloc_tone_curves(ctx, 3, Some(&curves))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v2_to_v4_curve_table_endpoints() {
        let ctx = Context::new();
        let s = Stage::alloc_lab_v2_to_v4_curves(&ctx).unwrap();
        assert_eq!(s.implements(), StageSig::LAB_V2TO_V4);
        assert_eq!(s.stage_type(), StageSig::CURVE_SET);
        let c = &s.curve_set().unwrap()[1];
        let t = c.table16();
        assert_eq!(t.len(), 258);
        assert_eq!(t[0], 0);
        assert_eq!(t[256], ((256 * 0xffff + 0x80) >> 8) as u16);
        assert_eq!(t[256], 0xffff);
        assert_eq!(t[257], 0xffff);
        assert_eq!(t[1], 256);
    }

    #[test]
    fn matrix_constants_and_implements() {
        let m = Stage::alloc_lab_v2_to_v4().unwrap();
        assert_eq!(m.implements(), StageSig::LAB_V2TO_V4);
        let mut o = [0.0f32; 3];
        evaluate_matrix(&[1.0, 0.5, 0.0], &mut o, &m);
        assert_eq!(o[0], (65535.0f64 / 65280.0) as f32);
        assert_eq!(Stage::alloc_lab_v4_to_v2().unwrap().implements(), StageSig::LAB_V4TO_V2);
        assert_eq!(Stage::normalize_from_lab_float().unwrap().implements(), StageSig::LAB2_FLOAT_PCS);
        assert_eq!(Stage::normalize_to_lab_float().unwrap().implements(), StageSig::FLOAT_PCS2_LAB);
        assert_eq!(Stage::normalize_from_xyz_float().unwrap().implements(), StageSig::XYZ2_FLOAT_PCS);
        assert_eq!(Stage::normalize_to_xyz_float().unwrap().implements(), StageSig::FLOAT_PCS2_XYZ);
    }

    #[test]
    fn lab_normalizers_roundtrip() {
        let f = Stage::normalize_from_lab_float().unwrap();
        let t = Stage::normalize_to_lab_float().unwrap();
        let mut a = [0.0f32; 3];
        evaluate_matrix(&[100.0, 127.0, -128.0], &mut a, &f);
        assert!((a[0] - 1.0).abs() < 1e-6 && (a[1] - 1.0).abs() < 1e-6 && a[2].abs() < 1e-6);
        let mut b = [0.0f32; 3];
        evaluate_matrix(&a, &mut b, &t);
        assert!((b[0] - 100.0).abs() < 1e-4 && (b[1] - 127.0).abs() < 1e-4 && (b[2] + 128.0).abs() < 1e-4);
    }

    #[test]
    fn lab2xyz_white_and_roundtrip() {
        let l = Stage::alloc_lab2xyz();
        let x = Stage::alloc_xyz2lab();
        assert_eq!((l.stage_type(), l.input_channels(), l.output_channels()), (StageSig::LAB2_XYZ, 3, 3));
        assert_eq!(x.stage_type(), StageSig::XYZ2_LAB);
        let lab_in = [0.5f32, 0.5, 0.5];
        let mut xyz = [0.0f32; 3];
        evaluate_lab2xyz(&lab_in, &mut xyz, &l);
        let mut back = [0.0f32; 3];
        evaluate_xyz2lab(&xyz, &mut back, &x);
        for k in 0..3 {
            assert!((back[k] - lab_in[k]).abs() < 1e-5, "{k}: {} vs {}", back[k], lab_in[k]);
        }
        // L=100, a=b=0 (encoded 1.0, 128/255) is D50 white scaled by 1/MAX_ENCODEABLE_XYZ.
        evaluate_lab2xyz(&[1.0, 128.0 / 255.0, 128.0 / 255.0], &mut xyz, &l);
        assert!((xyz[1] as f64 - 1.0 / MAX_ENCODEABLE_XYZ).abs() < 1e-6);
    }

    #[test]
    fn prelin_curves() {
        let ctx = Context::new();
        let s = Stage::alloc_lab_prelin(&ctx).unwrap();
        let cs = s.curve_set().unwrap();
        assert_eq!(cs.len(), 3);
        assert_eq!(cs[0].parametric_type(), 1);
        assert_eq!(cs[1].parametric_type(), 108);
        let mut o = [0.0f32; 3];
        evaluate_curves(&[0.25, 0.5, 0.75], &mut o, &s);
        assert_eq!(o[0], 0.25);
        assert!(o[1] > 0.0 && o[1] < 1.0 && o[2] > o[1]);
    }
}
