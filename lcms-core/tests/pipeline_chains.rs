//! Testbed port, pipeline chain checks (unit `test-pipeline-chains`).
//!
//! C: `testbed/testcms2.c` lines 3401-3593 (`Check4StageLUT`, `Check4Stage16LUT`, `Check5StageLUT`,
//! `Check5Stage16LUT`, `Check6StageLUT`, `Check6Stage16LUT`, `CheckLab2LabLUT`, `CheckXYZ2XYZLUT`,
//! `CheckLab2LabMatLUT`, `CheckNamedColorLUT`). The shared sweeps and identity builders come from
//! test-lut-blocks (`lut_blocks.rs`), duplicated here because test binaries do not share modules.
//! Bit-exact comparison against the C pipelines lives in `lcms-diff/tests/pipeline_chains.rs`.
mod common;

use common::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::math::floor;
use lcms_core::named::NamedColorList;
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

/// The stage kinds that the pipeline-chain checks combine.
#[derive(Clone, Copy, Debug)]
enum Kind {
    /// `AddIdentityMatrix`
    Matrix,
    /// `AddIdentityCLUTfloat`
    ClutF,
    /// `AddIdentityCLUT16`
    Clut16,
    /// `Add3GammaCurves(lut, 1.0)`
    Gamma,
    /// `_cmsStageAllocLab2XYZ`
    Lab2Xyz,
    /// `_cmsStageAllocXYZ2Lab`
    Xyz2Lab,
}
use Kind::*;

fn fmt_err(e: lcms_core::Error) -> String {
    format!("{e:?}")
}

/// `cmsPipelineInsertStage(lut, cmsAT_END, stage)`. An error from the insertion is a failure.
fn push(lut: &mut Pipeline, s: lcms_core::Result<Stage>) -> TestResult {
    let s = s.map_err(fmt_err)?;
    lut.insert_stage(StageLoc::End, s).map_err(fmt_err)
}

/// C: `cmsPipelineAlloc(DbgThread(), 3, 3)`.
fn new_3x3() -> Result<Pipeline, String> {
    Pipeline::new(3, 3).map_err(fmt_err)
}

/// Appends one stage of `kind` to `lut`, built the way the matching C `Add*` helper builds it.
fn add(h: &Harness, lut: &mut Pipeline, kind: Kind) -> TestResult {
    match kind {
        Matrix => push(lut, Stage::alloc_matrix(3, 3, &IDENTITY_MATRIX, None)),
        ClutF => push(lut, Stage::alloc_clut_float(&h.ctx, 2, 3, 3, Some(&IDENTITY_CLUT_F32))),
        Clut16 => push(lut, Stage::alloc_clut_16bit(&h.ctx, 2, 3, 3, Some(&IDENTITY_CLUT_16))),
        Gamma => {
            // C: `Add3GammaCurves`. The curve is built once and copied into the three channels.
            let id = ToneCurve::build_gamma(&h.ctx, 1.0).map_err(fmt_err)?;
            let curves = [id.clone(), id.clone(), id];
            push(lut, Stage::alloc_tone_curves(&h.ctx, 3, Some(&curves)))
        }
        Lab2Xyz => lut.insert_stage(StageLoc::End, Stage::alloc_lab2xyz()).map_err(fmt_err),
        Xyz2Lab => lut.insert_stage(StageLoc::End, Stage::alloc_xyz2lab()).map_err(fmt_err),
    }
}

/// Builds a 3x3 pipeline from `kinds`, in order.
fn build(h: &Harness, kinds: &[Kind]) -> Result<Pipeline, String> {
    let mut lut = new_3x3()?;
    for &k in kinds {
        add(h, &mut lut, k)?;
    }
    Ok(lut)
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

/// C: `CheckFullLUT`. Stage count, then the 16-bit sweep, then the float sweep, with short-circuit `&&`.
fn check_full_lut(lut: Pipeline, expected: u32) -> TestResult {
    check_stages_lut(&lut, expected)?;
    check_16_lut(&lut)?;
    check_float_lut(&lut)
}

/// Shared body of the `Check*StageLUT` functions: build `kinds` in C order, then `CheckFullLUT`.
fn full_lut(h: &Harness, kinds: &[Kind], expected: u32) -> TestResult {
    let lut = build(h, kinds)?;
    check_full_lut(lut, expected)
}

/// C: `Check4StageLUT`. Matrix, float CLUT, gamma, matrix.
fn check_4_stage_lut(h: &mut Harness) -> TestResult {
    full_lut(h, &[Matrix, ClutF, Gamma, Matrix], 4)
}

/// C: `Check4Stage16LUT`. Matrix, 16-bit CLUT, gamma, matrix.
fn check_4_stage16_lut(h: &mut Harness) -> TestResult {
    full_lut(h, &[Matrix, Clut16, Gamma, Matrix], 4)
}

/// C: `Check5StageLUT`. Matrix, float CLUT, gamma, matrix, gamma.
fn check_5_stage_lut(h: &mut Harness) -> TestResult {
    full_lut(h, &[Matrix, ClutF, Gamma, Matrix, Gamma], 5)
}

/// C: `Check5Stage16LUT`. Matrix, 16-bit CLUT, gamma, matrix, gamma.
fn check_5_stage16_lut(h: &mut Harness) -> TestResult {
    full_lut(h, &[Matrix, Clut16, Gamma, Matrix, Gamma], 5)
}

/// C: `Check6StageLUT`. Matrix, gamma, float CLUT, gamma, matrix, gamma.
fn check_6_stage_lut(h: &mut Harness) -> TestResult {
    full_lut(h, &[Matrix, Gamma, ClutF, Gamma, Matrix, Gamma], 6)
}

/// C: `Check6Stage16LUT`. Matrix, gamma, 16-bit CLUT, gamma, matrix, gamma.
fn check_6_stage16_lut(h: &mut Harness) -> TestResult {
    full_lut(h, &[Matrix, Gamma, Clut16, Gamma, Matrix, Gamma], 6)
}

/// C: `CheckLab2LabLUT`. Lab2XYZ then XYZ2Lab. The C check runs the float sweep and the stage count only.
fn check_lab2lab_lut(h: &mut Harness) -> TestResult {
    let lut = build(h, &[Lab2Xyz, Xyz2Lab])?;
    check_float_lut(&lut)?;
    check_stages_lut(&lut, 2)
}

/// C: `CheckXYZ2XYZLUT`. XYZ2Lab then Lab2XYZ. Float sweep and stage count only.
fn check_xyz2xyz_lut(h: &mut Harness) -> TestResult {
    let lut = build(h, &[Xyz2Lab, Lab2Xyz])?;
    check_float_lut(&lut)?;
    check_stages_lut(&lut, 2)
}

/// C: `CheckLab2LabMatLUT`. Lab2XYZ, identity matrix, XYZ2Lab. Float sweep and stage count only.
fn check_lab2lab_mat_lut(h: &mut Harness) -> TestResult {
    let lut = build(h, &[Lab2Xyz, Matrix, Xyz2Lab])?;
    check_float_lut(&lut)?;
    check_stages_lut(&lut, 3)
}

/// C: `CheckNamedColorLUT`. A 256-entry list whose entry `i` has PCS and colorants `i`. The named color
/// stage is inserted with `use_pcs = FALSE`, and the stage keeps its own copy of the list. Every index
/// `j` through `cmsPipelineEval16` must come back as `j` on all three outputs.
fn check_named_color_lut() -> TestResult {
    let mut nc = NamedColorList::alloc(256, 3, b"pre", b"post")
        .ok_or_else(|| "cmsAllocNamedColorList returned NULL".to_string())?;
    for i in 0..256u16 {
        let pcs = [i, i, i];
        let colorant = [i, i, i, i];
        let name = format!("#{i}");
        if !nc.append(Some(name.as_bytes()), Some(&pcs), Some(&colorant)) {
            return Err(format!("cmsAppendNamedColor failed at {i}"));
        }
    }

    let mut lut = new_3x3()?;
    lut.insert_stage(StageLoc::End, Stage::alloc_named_color(&nc, false)).map_err(fmt_err)?;
    // C: `cmsFreeNamedColorList(nc)`. The stage kept its own duplicate, so dropping here is safe.
    drop(nc);

    let mut n2 = 0u32;
    for j in 0..256u16 {
        let inw = [j, 0, 0];
        let mut outw = [0u16; 3];
        lut.eval16(&inw, &mut outw);
        for o in outw {
            if o != j {
                n2 += 1;
            }
        }
    }
    if n2 == 0 {
        Ok(())
    } else {
        Err(format!("CheckNamedColorLUT: {n2} outputs differ from their index"))
    }
}

#[test]
fn four_stage_lut() {
    check("4 Stage LUT", check_4_stage_lut);
}

#[test]
fn four_stage_lut_16bit() {
    check("4 Stage LUT (16 bits)", check_4_stage16_lut);
}

#[test]
fn five_stage_lut() {
    check("5 Stage LUT", check_5_stage_lut);
}

#[test]
fn five_stage_lut_16bit() {
    check("5 Stage LUT (16 bits)", check_5_stage16_lut);
}

#[test]
fn six_stage_lut() {
    check("6 Stage LUT", check_6_stage_lut);
}

#[test]
fn six_stage_lut_16bit() {
    check("6 Stage LUT (16 bits)", check_6_stage16_lut);
}

#[test]
fn lab2lab_lut() {
    check("Lab2Lab LUT", check_lab2lab_lut);
}

#[test]
fn xyz2xyz_lut() {
    check("XYZ2XYZ LUT", check_xyz2xyz_lut);
}

#[test]
fn lab2lab_matrix_lut() {
    check("Lab2Lab (matrix) LUT", check_lab2lab_mat_lut);
}

#[test]
fn named_color_lut() {
    check("Named color LUT", |_| check_named_color_lut());
}

#[test]
fn stage_kinds_have_the_expected_chain_shape() {
    // Each chain must have its declared stage count and be three to three channels.
    let h = Harness::new();
    let chains: [(&[Kind], u32); 6] = [
        (&[Matrix, ClutF, Gamma, Matrix], 4),
        (&[Matrix, Clut16, Gamma, Matrix], 4),
        (&[Matrix, ClutF, Gamma, Matrix, Gamma], 5),
        (&[Matrix, Clut16, Gamma, Matrix, Gamma], 5),
        (&[Matrix, Gamma, ClutF, Gamma, Matrix, Gamma], 6),
        (&[Matrix, Gamma, Clut16, Gamma, Matrix, Gamma], 6),
    ];
    for (kinds, n) in chains {
        let lut = build(&h, kinds).unwrap();
        check_stages_lut(&lut, n).unwrap();
    }
}

#[test]
fn lab_and_xyz_chains_keep_their_stage_signatures() {
    let h = Harness::new();
    let lut = build(&h, &[Lab2Xyz, Matrix, Xyz2Lab]).unwrap();
    let sigs: Vec<StageSig> = lut.stages().iter().map(|s| s.stage_type()).collect();
    assert_eq!(sigs, [StageSig::LAB2_XYZ, StageSig::MATRIX, StageSig::XYZ2_LAB]);
}

#[test]
fn named_color_stage_is_one_in_three_out() {
    // C: `cmsPipelineInsertStage` blesses the pipeline, so the one-input stage makes it 1 -> 3.
    let mut nc = NamedColorList::alloc(1, 3, b"", b"").unwrap();
    assert!(nc.append(Some(b"x"), Some(&[1, 2, 3]), Some(&[0, 0, 0])));
    let mut lut = new_3x3().unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_named_color(&nc, true)).unwrap();
    assert_eq!((lut.input_channels(), lut.output_channels()), (1, 3));
    assert_eq!(lut.stage_count(), 1);
}

#[test]
fn named_color_out_of_range_index_gives_zero_outputs() {
    // C: `EvalNamedColorPCS` zeroes the outputs for an index past the list end and signals an error. The
    // pipeline result is therefore 0 on every channel.
    let mut nc = NamedColorList::alloc(2, 3, b"", b"").unwrap();
    assert!(nc.append(Some(b"a"), Some(&[10, 20, 30]), Some(&[0, 0, 0])));
    let mut lut = Pipeline::new(1, 3).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_named_color(&nc, true)).unwrap();
    let mut out = [9u16; 3];
    lut.eval16(&[5u16], &mut out);
    assert_eq!(out, [0, 0, 0]);
    // The in-range entry is still resolved.
    lut.eval16(&[0u16], &mut out);
    assert_eq!(out, [10, 20, 30]);
}

#[test]
fn stage_count_failure_is_reported_for_named_color_chain() {
    // The named color chain has one stage, so asking for three must fail the stage check.
    let nc = NamedColorList::alloc(0, 3, b"", b"").unwrap();
    let mut lut = new_3x3().unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_named_color(&nc, true)).unwrap();
    let err = check_stages_lut(&lut, 3).unwrap_err();
    assert!(err.contains("stages 1 (want 3)"), "{err}");
}
