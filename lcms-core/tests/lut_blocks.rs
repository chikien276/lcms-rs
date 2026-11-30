//! Testbed port, LUT building-block checks (unit `test-lut-blocks`).
//!
//! C: `testbed/testcms2.c` lines 3155-3411 (`CheckLUTcreation`, `AddIdentityMatrix`,
//! `AddIdentityCLUTfloat`, `AddIdentityCLUT16`, `Add3GammaCurves`, `CheckFloatLUT`, `Check16LUT`,
//! `CheckStagesLUT`, `CheckFullLUT`, `Check1StageLUT`..`Check3Stage16LUT`). `Check4StageLUT` belongs to
//! test-pipeline-chains.
//! Bit-exact comparison against the C pipelines lives in `lcms-diff/tests/lut_blocks.rs`.
mod common;

use common::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::math::floor;
use lcms_core::sig::StageSig;

/// C: `AddIdentityMatrix` array. The 4th row (the offset) is dropped because the C call passes `NULL`.
#[rustfmt::skip]
const IDENTITY_MATRIX: [f64; 12] = [
    1.0, 0.0, 0.0,
    0.0, 1.0, 0.0,
    0.0, 0.0, 1.0,
    0.0, 0.0, 0.0,
];

/// C: `AddIdentityCLUTfloat` table, 2 grid points, 3 -> 3 channels.
#[rustfmt::skip]
const IDENTITY_CLUT_F32: [f32; 24] = [
    0.0, 0.0, 0.0,   0.0, 0.0, 1.0,
    0.0, 1.0, 0.0,   0.0, 1.0, 1.0,
    1.0, 0.0, 0.0,   1.0, 0.0, 1.0,
    1.0, 1.0, 0.0,   1.0, 1.0, 1.0,
];

/// C: `AddIdentityCLUT16` table, 2 grid points, 3 -> 3 channels.
#[rustfmt::skip]
const IDENTITY_CLUT_16: [u16; 24] = [
    0, 0, 0,             0, 0, 0xffff,
    0, 0xffff, 0,        0, 0xffff, 0xffff,
    0xffff, 0, 0,        0xffff, 0, 0xffff,
    0xffff, 0xffff, 0,   0xffff, 0xffff, 0xffff,
];

fn fmt_err(e: lcms_core::Error) -> String {
    format!("{e:?}")
}

/// `cmsPipelineInsertStage(lut, cmsAT_END, stage)`. The C return value is ignored; here an error is a failure.
fn push(lut: &mut Pipeline, s: lcms_core::Result<Stage>) -> TestResult {
    let s = s.map_err(fmt_err)?;
    lut.insert_stage(StageLoc::End, s).map_err(fmt_err)
}

/// C: `cmsPipelineAlloc(DbgThread(), 3, 3)`.
fn new_3x3() -> Result<Pipeline, String> {
    Pipeline::new(3, 3).map_err(fmt_err)
}

/// C: `AddIdentityMatrix`
fn add_identity_matrix(lut: &mut Pipeline) -> TestResult {
    push(lut, Stage::alloc_matrix(3, 3, &IDENTITY_MATRIX, None))
}

/// C: `AddIdentityCLUTfloat`
fn add_identity_clut_float(h: &Harness, lut: &mut Pipeline) -> TestResult {
    push(lut, Stage::alloc_clut_float(&h.ctx, 2, 3, 3, Some(&IDENTITY_CLUT_F32)))
}

/// C: `AddIdentityCLUT16`
fn add_identity_clut16(h: &Harness, lut: &mut Pipeline) -> TestResult {
    push(lut, Stage::alloc_clut_16bit(&h.ctx, 2, 3, 3, Some(&IDENTITY_CLUT_16)))
}

/// C: `Add3GammaCurves`. One curve set of three copies of `cmsBuildGamma(curve)`. The C code frees its
/// curve after the stage is built; the Rust stage owns its own copies.
fn add_3_gamma_curves(h: &Harness, lut: &mut Pipeline, curve: f64) -> TestResult {
    let id = ToneCurve::build_gamma(&h.ctx, curve).map_err(fmt_err)?;
    let curves = [id.clone(), id.clone(), id];
    push(lut, Stage::alloc_tone_curves(&h.ctx, 3, Some(&curves)))
}

/// C: `CheckLUTcreation`. A 1x1 pipeline and its duplicate both have zero stages.
fn check_lut_creation() -> TestResult {
    let lut = Pipeline::new(1, 1).map_err(fmt_err)?;
    let n1 = lut.stage_count();
    let lut2 = lut.dup().map_err(fmt_err)?;
    let n2 = lut2.stage_count();
    if n1 == 0 && n2 == 0 {
        Ok(())
    } else {
        Err(format!("stage counts {n1} and {n2} (duplicate), expected 0 and 0"))
    }
}

/// C: `CheckFloatLUT`. Every `j` in 0..65535, fed as `j / 65535` on all three channels, must come back
/// as `j` through `floor(out * 65535 + 0.5)`. The product is taken in double, as in C.
fn check_float_lut(lut: &Pipeline) -> TestResult {
    let mut n1 = 0u32;
    for j in 0..65535i32 {
        let inf = [(j as f32) / 65535.0f32; 3];
        let mut outf = [0f32; 3];
        lut.eval_f32(&inf, &mut outf);
        for o in outf {
            let af = floor((o as f64) * 65535.0 + 0.5) as i32;
            if af != j {
                n1 += 1;
            }
        }
    }
    if n1 == 0 {
        Ok(())
    } else {
        Err(format!("CheckFloatLUT: {n1} channel values did not round-trip"))
    }
}

/// C: `Check16LUT`. Every `j` in 0..65535 through the 16-bit path must come back exactly as `j`.
/// The C loop stops before 65535, and so does this one.
fn check_16_lut(lut: &Pipeline) -> TestResult {
    let mut n2 = 0u32;
    for j in 0..65535u32 {
        let inw = [j as u16; 3];
        let mut outw = [0u16; 3];
        lut.eval16(&inw, &mut outw);
        for o in outw {
            if o as u32 != j {
                n2 += 1;
            }
        }
    }
    if n2 == 0 {
        Ok(())
    } else {
        Err(format!("Check16LUT: {n2} channel values did not round-trip"))
    }
}

/// C: `CheckStagesLUT`. Three input and three output channels, and the expected stage count.
fn check_stages_lut(lut: &Pipeline, expected: u32) -> TestResult {
    let n_in = lut.input_channels();
    let n_out = lut.output_channels();
    let n_stages = lut.stage_count();
    if n_in == 3 && n_out == 3 && n_stages == expected {
        Ok(())
    } else {
        Err(format!(
            "CheckStagesLUT: channels {n_in}/{n_out} (want 3/3), stages {n_stages} (want {expected})"
        ))
    }
}

/// C: `CheckFullLUT`. Runs the three checks in C order with short-circuit `&&`. Takes ownership and
/// frees the pipeline, as the C version does.
fn check_full_lut(lut: Pipeline, expected: u32) -> TestResult {
    check_stages_lut(&lut, expected)?;
    check_16_lut(&lut)?;
    check_float_lut(&lut)
}

/// C: `Check1StageLUT`
fn check_1_stage_lut(_h: &mut Harness) -> TestResult {
    let mut lut = new_3x3()?;
    add_identity_matrix(&mut lut)?;
    check_full_lut(lut, 1)
}

/// C: `Check2StageLUT`
fn check_2_stage_lut(h: &mut Harness) -> TestResult {
    let mut lut = new_3x3()?;
    add_identity_matrix(&mut lut)?;
    add_identity_clut_float(h, &mut lut)?;
    check_full_lut(lut, 2)
}

/// C: `Check2Stage16LUT`
fn check_2_stage16_lut(h: &mut Harness) -> TestResult {
    let mut lut = new_3x3()?;
    add_identity_matrix(&mut lut)?;
    add_identity_clut16(h, &mut lut)?;
    check_full_lut(lut, 2)
}

/// C: `Check3StageLUT`
fn check_3_stage_lut(h: &mut Harness) -> TestResult {
    let mut lut = new_3x3()?;
    add_identity_matrix(&mut lut)?;
    add_identity_clut_float(h, &mut lut)?;
    add_3_gamma_curves(h, &mut lut, 1.0)?;
    check_full_lut(lut, 3)
}

/// C: `Check3Stage16LUT`
fn check_3_stage16_lut(h: &mut Harness) -> TestResult {
    let mut lut = new_3x3()?;
    add_identity_matrix(&mut lut)?;
    add_identity_clut16(h, &mut lut)?;
    add_3_gamma_curves(h, &mut lut, 1.0)?;
    check_full_lut(lut, 3)
}

#[test]
fn lut_creation_and_dup() {
    check("LUT creation & dup", |_| check_lut_creation());
}

#[test]
fn one_stage_lut() {
    check("1 Stage LUT ", check_1_stage_lut);
}

#[test]
fn two_stage_lut() {
    check("2 Stage LUT ", check_2_stage_lut);
}

#[test]
fn two_stage_lut_16bit() {
    check("2 Stage LUT (16 bits)", check_2_stage16_lut);
}

#[test]
fn three_stage_lut() {
    check("3 Stage LUT ", check_3_stage_lut);
}

#[test]
fn three_stage_lut_16bit() {
    check("3 Stage LUT (16 bits)", check_3_stage16_lut);
}

#[test]
fn add_3_gamma_curves_builds_a_three_channel_curve_set() {
    let h = Harness::new();
    let mut lut = new_3x3().unwrap();
    add_3_gamma_curves(&h, &mut lut, 1.0).unwrap();
    assert_eq!(lut.stage_count(), 1);
    let s = lut.first_stage().unwrap();
    assert_eq!(s.stage_type(), StageSig::CURVE_SET);
    assert_eq!((s.input_channels(), s.output_channels()), (3, 3));
}

#[test]
fn stage_check_rejects_wrong_stage_count() {
    let mut lut = new_3x3().unwrap();
    add_identity_matrix(&mut lut).unwrap();
    let err = check_stages_lut(&lut, 2).unwrap_err();
    assert!(err.contains("stages 1 (want 2)"), "{err}");
    // The full check stops at the stage count and never reaches the sweeps.
    let err = check_full_lut(lut, 2).unwrap_err();
    assert!(err.contains("CheckStagesLUT"), "{err}");
}

#[test]
fn stage_check_rejects_wrong_channel_count() {
    let mut lut = Pipeline::new(4, 3).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_clip_negatives(4).unwrap()).unwrap();
    assert!(check_stages_lut(&lut, 1).is_err());
}

#[test]
fn identity_matrix_passes_both_sweeps() {
    // Sanity of the sweeps on the simplest layout, independent of the Check* wrappers.
    let mut lut = new_3x3().unwrap();
    add_identity_matrix(&mut lut).unwrap();
    assert!(check_float_lut(&lut).is_ok());
    assert!(check_16_lut(&lut).is_ok());
}

#[test]
fn sweep_detects_a_non_identity_pipeline() {
    // A pipeline that halves its input must fail the float round-trip.
    let mut lut = new_3x3().unwrap();
    let half = [0.5f64, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5];
    lut.insert_stage(StageLoc::End, Stage::alloc_matrix(3, 3, &half, None).unwrap()).unwrap();
    assert!(check_float_lut(&lut).is_err());
    assert!(check_16_lut(&lut).is_err());
}
