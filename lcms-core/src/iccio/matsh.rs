//! Matrix-shaper pipeline builders (gray and RGB, input and output). C: `BuildGrayInputMatrixPipeline`,
//! `BuildRGBInputMatrixShaper`, `BuildGrayOutputPipeline`, `BuildRGBOutputMatrixShaper` in src/cmsio1.c.
//! Unit: io1-matrix-shaper.
//!
//! These are static in C. They are `pub` here so the LUT readers (io1-lut-readers) can call them. Every function
//! returns `None` where C returns NULL. Failures inside stage allocation (C `goto Error`) also give `None`, and the
//! partly built pipeline is dropped. C's early returns that leak (reverse curves in the RGB output builder) have no
//! counterpart.
use crate::gamma::ToneCurve;
use crate::iccio::info::{
    read_icc_matrix_rgb2xyz, GRAY_INPUT_MATRIX, INP_ADJ, ONE_TO_THREE_INPUT_MATRIX, OUTP_ADJ, PICK_LSTAR_MATRIX,
    PICK_Y_MATRIX,
};
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, TagSig};
use crate::tagtypes::TagValue;
use crate::types::Mat3;
use alloc::vec::Vec;

/// `cmsReadTag` for a tone curve tag. `None` for a missing, unreadable or non-curve tag (C NULL).
fn read_curve(p: &Profile, sig: TagSig) -> Option<ToneCurve> {
    let t = match p.read_tag(sig) {
        Ok(v) => v?,
        Err(e) => {
            p.context().warn(e.code, &e.msg);
            return None;
        }
    };
    match &*t {
        TagValue::Curve(c) => Some(c.clone()),
        _ => None,
    }
}

fn flatten(m: &Mat3) -> [f64; 9] {
    let mut o = [0.0; 9];
    for i in 0..3 {
        for j in 0..3 {
            o[3 * i + j] = m.0[i].0[j];
        }
    }
    o
}

/// C: `BuildGrayInputMatrixPipeline`. Gray to XYZ or Lab. On Lab PCS: matrix 3x1 of ones, then curves
/// `{GrayTRC, empty, empty}`. Otherwise: GrayTRC, then the 3x1 D50 matrix.
pub fn build_gray_input_matrix_pipeline(p: &Profile) -> Option<Pipeline> {
    let ctx = p.context();
    let gray_trc = read_curve(p, TagSig::GRAY_TRC)?;
    let mut lut = Pipeline::new(1, 3).ok()?;

    if p.pcs() == ColorSpaceSig::LAB {
        // Identity matrix plus 3 tone curves. 0x8080 is a/b = 0 in the V2 16 bit Lab encoding.
        let zero: [u16; 2] = [0x8080, 0x8080];
        let empty = ToneCurve::build_tabulated16(ctx, &zero).ok()?;
        let curves = [gray_trc, empty.clone(), empty];
        lut.insert_stage(StageLoc::End, Stage::alloc_matrix(3, 1, &ONE_TO_THREE_INPUT_MATRIX, None).ok()?).ok()?;
        lut.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 3, Some(&curves)).ok()?).ok()?;
    } else {
        lut.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 1, Some(&[gray_trc])).ok()?).ok()?;
        lut.insert_stage(StageLoc::End, Stage::alloc_matrix(3, 1, &GRAY_INPUT_MATRIX, None).ok()?).ok()?;
    }
    Some(lut)
}

/// C: `BuildRGBInputMatrixShaper`. Curves(3), then the colorant matrix times `InpAdj`, then XYZ2Lab on a Lab PCS.
pub fn build_rgb_input_matrix_shaper(p: &Profile) -> Option<Pipeline> {
    let ctx = p.context();
    let mut mat = read_icc_matrix_rgb2xyz(p)?;

    // XYZ PCS is encoded in 1.15 format; the matrix output is in 0..0xffff, so scale by 65536/(65535*2).
    for i in 0..3 {
        for j in 0..3 {
            mat.0[i].0[j] *= INP_ADJ;
        }
    }

    let shapes: [ToneCurve; 3] = [
        read_curve(p, TagSig::RED_TRC)?,
        read_curve(p, TagSig::GREEN_TRC)?,
        read_curve(p, TagSig::BLUE_TRC)?,
    ];

    let mut lut = Pipeline::new(3, 3).ok()?;
    lut.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 3, Some(&shapes)).ok()?).ok()?;
    lut.insert_stage(StageLoc::End, Stage::alloc_matrix(3, 3, &flatten(&mat), None).ok()?).ok()?;

    // A profile may carry a Lab-PCS LUT and a matrix-shaper fallback; the spec forbids it, C tolerates it.
    if p.pcs() == ColorSpaceSig::LAB {
        lut.insert_stage(StageLoc::End, Stage::alloc_xyz2lab()).ok()?;
    }
    Some(lut)
}

/// C: `BuildGrayOutputPipeline`. Matrix 1x3 (L* pick on Lab, scaled Y pick on XYZ), then the reversed GrayTRC.
pub fn build_gray_output_pipeline(p: &Profile) -> Option<Pipeline> {
    let ctx = p.context();
    let gray_trc = read_curve(p, TagSig::GRAY_TRC)?;
    let rev = gray_trc.reverse(ctx).ok()?;

    let mut lut = Pipeline::new(3, 1).ok()?;
    let m: &[f64; 3] = if p.pcs() == ColorSpaceSig::LAB { &PICK_LSTAR_MATRIX } else { &PICK_Y_MATRIX };
    lut.insert_stage(StageLoc::End, Stage::alloc_matrix(1, 3, m, None).ok()?).ok()?;
    lut.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 1, Some(&[rev])).ok()?).ok()?;
    Some(lut)
}

/// C: `BuildRGBOutputMatrixShaper`. [Lab2XYZ on Lab PCS], then `inverse(colorants) * OutpAdj`, then reversed curves.
/// The inverse is taken of the UNSCALED matrix; `None` when it is singular.
pub fn build_rgb_output_matrix_shaper(p: &Profile) -> Option<Pipeline> {
    let ctx = p.context();
    let mat = read_icc_matrix_rgb2xyz(p)?;
    let mut inv = Mat3::inverse(&mat)?;

    // Input comes as 1.15; scale by (2*65535)/65536 to reach 0..0xffff.
    for i in 0..3 {
        for j in 0..3 {
            inv.0[i].0[j] *= OUTP_ADJ;
        }
    }

    let shapes: [ToneCurve; 3] = [
        read_curve(p, TagSig::RED_TRC)?,
        read_curve(p, TagSig::GREEN_TRC)?,
        read_curve(p, TagSig::BLUE_TRC)?,
    ];
    let inv_shapes: Vec<ToneCurve> = {
        let a = shapes[0].reverse(ctx).ok()?;
        let b = shapes[1].reverse(ctx).ok()?;
        let c = shapes[2].reverse(ctx).ok()?;
        alloc::vec![a, b, c]
    };

    let mut lut = Pipeline::new(3, 3).ok()?;
    if p.pcs() == ColorSpaceSig::LAB {
        lut.insert_stage(StageLoc::End, Stage::alloc_lab2xyz()).ok()?;
    }
    lut.insert_stage(StageLoc::End, Stage::alloc_matrix(3, 3, &flatten(&inv), None).ok()?).ok()?;
    lut.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 3, Some(&inv_shapes)).ok()?).ok()?;
    Some(lut)
}
