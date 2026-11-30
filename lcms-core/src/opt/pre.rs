//! Pipeline pre-optimization: removal of no-op stage pairs and folding of adjacent 3x3 matrices.
//! Unit: opt-simple. C: `_RemoveElement`, `_Remove1Op`, `_Remove2Op`, `CloseEnoughFloat`,
//! `isFloatMatrixIdentity`, `_MultiplyMatrix`, `PreOptimize` (src/cmsopt.c).
//!
//! The C linked list of stages is `Pipeline::stages` (a `Vec<Stage>`). The C pointer-to-pointer walk becomes an
//! index walk. Where C removes an element and leaves its cursor in place, the index does not advance either.
//! Removing a stage drops it (C `cmsStageFree`). Like C, these passes unlink and relink stages directly and never
//! recompute the pipeline channel counts (C `BlessLUT` is not called).
use crate::lut::{Pipeline, Stage, StageData};
use crate::math::fabs;
use crate::sig::StageSig;
use crate::types::{Mat3, Vec3};
use alloc::vec::Vec;

/// C: `CloseEnoughFloat` threshold. The C literal `0.00001f` is a float, and the compare promotes it to double.
const CLOSE_ENOUGH_FLOAT: f64 = 0.00001_f32 as f64;

/// C: `CloseEnoughFloat` (src/cmsopt.c). Note the threshold is 1e-5 as f32, not the 1/65535 of `_cmsMAT3isIdentity`.
pub fn close_enough_float(a: f64, b: f64) -> bool {
    fabs(b - a) < CLOSE_ENOUGH_FLOAT
}

/// C: `isFloatMatrixIdentity` (src/cmsopt.c). Every element within `CLOSE_ENOUGH_FLOAT` of the identity.
pub fn is_float_matrix_identity(a: &Mat3) -> bool {
    let id = Mat3::identity();
    for i in 0..3 {
        for j in 0..3 {
            if !close_enough_float(a.0[i].0[j], id.0[i].0[j]) {
                return false;
            }
        }
    }
    true
}

/// C: `_RemoveElement` (src/cmsopt.c). Unlinks element `idx` and frees it. The caller guarantees `idx` is valid.
pub fn remove_element(stages: &mut Vec<Stage>, idx: usize) {
    stages.remove(idx);
}

/// C: `_Remove1Op` (src/cmsopt.c). Removes every stage whose `Implements` is `op`. Returns whether any was removed.
pub fn remove_1op(lut: &mut Pipeline, op: StageSig) -> bool {
    let before = lut.stages.len();
    lut.stages.retain(|s| s.implements != op);
    lut.stages.len() != before
}

/// C: `_Remove2Op` (src/cmsopt.c). Removes each adjacent pair (`op1`, `op2`). After a removal the cursor stays
/// where it is, so the same position is tested again. Returns whether any pair was removed.
pub fn remove_2op(lut: &mut Pipeline, op1: StageSig, op2: StageSig) -> bool {
    let st = &mut lut.stages;
    let mut any = false;
    let mut i = 0usize;
    while i < st.len() {
        if i + 1 >= st.len() {
            return any;
        }
        if st[i].implements == op1 && st[i + 1].implements == op2 {
            remove_element(st, i + 1);
            remove_element(st, i);
            any = true;
        } else {
            i += 1;
        }
    }
    any
}

/// The matrix payload of a stage: coefficients (row-major) and optional offset. `None` for other payloads.
/// C reads `cmsStageData` as `_cmsStageMatrixData` whenever `Implements == cmsSigMatrixElemType`, so a stage
/// whose `implements` is MATRIX but whose payload is not a matrix is UB in C. Here it is treated as a non-matrix
/// stage. DIVERGENCE(opt-simple): see port/DIVERGENCES.md.
fn matrix_payload(s: &Stage) -> Option<(&[f64], Option<&[f64]>)> {
    match &s.data {
        StageData::Matrix { coeffs, offset } => Some((coeffs.as_slice(), offset.as_deref())),
        _ => None,
    }
}

/// Reads the first nine row-major coefficients as a `cmsMAT3`.
fn mat3_from_coeffs(c: &[f64]) -> Mat3 {
    Mat3([Vec3([c[0], c[1], c[2]]), Vec3([c[3], c[4], c[5]]), Vec3([c[6], c[7], c[8]])])
}

/// Flattens a `cmsMAT3` to nine row-major coefficients (the C `(const cmsFloat64Number*)&res` view).
fn flatten_mat3(m: &Mat3) -> [f64; 9] {
    [
        m.0[0].0[0],
        m.0[0].0[1],
        m.0[0].0[2], //
        m.0[1].0[0],
        m.0[1].0[1],
        m.0[1].0[2], //
        m.0[2].0[0],
        m.0[2].0[1],
        m.0[2].0[2], //
    ]
}

/// C: `_MultiplyMatrix` (src/cmsopt.c). Folds each adjacent pair of matrix stages into one 3x3 product
/// `m2 * m1` (`_cmsMAT3per(&res, m2, m1)`). If the product is a float identity both stages are removed, and
/// otherwise the product replaces them at the position of the first. The cursor is not advanced after a fold, so
/// three matrices in a row fold completely.
///
/// If either matrix has an offset, or any of the four channel counts is not 3, the whole pass returns `false`
/// right there. Folds done earlier in the same call stay in place, and the `false` discards them from the
/// result, as in C.
pub fn multiply_matrix(lut: &mut Pipeline) -> bool {
    let st = &mut lut.stages;
    let mut any = false;
    let mut i = 0usize;
    while i < st.len() {
        if i + 1 >= st.len() {
            return any;
        }
        // Compute the product while both stages are borrowed. Non-matrix pairs advance the cursor.
        let res = {
            let (s1, s2) = (&st[i], &st[i + 1]);
            if s1.implements != StageSig::MATRIX || s2.implements != StageSig::MATRIX {
                i += 1;
                continue;
            }
            match (matrix_payload(s1), matrix_payload(s2)) {
                (Some((c1, o1)), Some((c2, o2))) => {
                    if o1.is_some()
                        || o2.is_some()
                        || s1.n_in != 3
                        || s1.n_out != 3
                        || s2.n_in != 3
                        || s2.n_out != 3
                    {
                        return false;
                    }
                    // Only reachable for a 3x3 payload built by hand with too few coefficients (DIVERGENCE(opt-simple)).
                    if c1.len() < 9 || c2.len() < 9 {
                        i += 1;
                        continue;
                    }
                    Mat3::per(&mat3_from_coeffs(c2), &mat3_from_coeffs(c1))
                }
                _ => {
                    i += 1;
                    continue;
                }
            }
        };

        // Remove both matrices (second first, as in C), then put the product back at the same position.
        remove_element(st, i + 1);
        remove_element(st, i);
        if !is_float_matrix_identity(&res) {
            match Stage::alloc_matrix(3, 3, &flatten_mat3(&res), None) {
                Ok(m) => st.insert(i, m),
                // C: `if (Multmat == NULL) return FALSE;`. Both matrices stay removed, as in C.
                Err(_) => return false,
            }
        }
        any = true;
    }
    any
}

/// C: `PreOptimize` (src/cmsopt.c). Runs the removal and folding passes until none of them changes the pipeline.
/// The passes run in this fixed order: Identity, XYZ2Lab+Lab2XYZ, Lab2XYZ+XYZ2Lab, LabV4toV2+LabV2toV4,
/// LabV2toV4+LabV4toV2, Lab2FloatPCS+FloatPCS2Lab, XYZ2FloatPCS+FloatPCS2XYZ, then matrix folding.
/// Returns whether any pass reported a change. A pipeline that becomes empty is still a valid pipeline.
pub fn pre_optimize(lut: &mut Pipeline) -> bool {
    let mut any = false;
    loop {
        let mut opt = false;
        opt |= remove_1op(lut, StageSig::IDENTITY);
        opt |= remove_2op(lut, StageSig::XYZ2_LAB, StageSig::LAB2_XYZ);
        opt |= remove_2op(lut, StageSig::LAB2_XYZ, StageSig::XYZ2_LAB);
        opt |= remove_2op(lut, StageSig::LAB_V4TO_V2, StageSig::LAB_V2TO_V4);
        opt |= remove_2op(lut, StageSig::LAB_V2TO_V4, StageSig::LAB_V4TO_V2);
        opt |= remove_2op(lut, StageSig::LAB2_FLOAT_PCS, StageSig::FLOAT_PCS2_LAB);
        opt |= remove_2op(lut, StageSig::XYZ2_FLOAT_PCS, StageSig::FLOAT_PCS2_XYZ);
        opt |= multiply_matrix(lut);
        if opt {
            any = true;
        }
        if !opt {
            break;
        }
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::gamma::ToneCurve;
    use alloc::vec;

    fn mat_stage(m: [f64; 9], off: Option<[f64; 3]>) -> Stage {
        Stage::alloc_matrix(3, 3, &m, off.as_ref().map(|o| &o[..])).unwrap()
    }

    fn sigs(p: &Pipeline) -> Vec<StageSig> {
        p.stages().iter().map(|s| s.implements()).collect()
    }

    const SCALE2: [f64; 9] = [2.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 2.0];
    const HALF: [f64; 9] = [0.5, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.5];

    #[test]
    fn close_enough_threshold_is_f32_literal() {
        // 1e-5 as f32 promoted to f64 is slightly below the f64 literal 1e-5.
        assert!(close_enough_float(0.0, 9.99999e-6));
        assert!(!close_enough_float(0.0, 1.0e-5));
        assert!(!close_enough_float(1.0, f64::NAN));
        assert!(close_enough_float(0.5, 0.5));
    }

    #[test]
    fn float_identity_tolerance() {
        let mut m = Mat3::identity();
        assert!(is_float_matrix_identity(&m));
        m.0[1].0[2] = 5.0e-6;
        assert!(is_float_matrix_identity(&m));
        m.0[1].0[2] = 2.0e-5;
        assert!(!is_float_matrix_identity(&m));
    }

    #[test]
    fn remove_1op_drops_identities_only() {
        let mut p = Pipeline::new(3, 3).unwrap();
        p.stages_mut().push(Stage::alloc_identity(3).unwrap());
        p.stages_mut().push(Stage::alloc_clip_negatives(3).unwrap());
        p.stages_mut().push(Stage::alloc_identity(3).unwrap());
        assert!(remove_1op(&mut p, StageSig::IDENTITY));
        assert_eq!(sigs(&p), vec![StageSig::CLIP_NEGATIVES]);
        assert!(!remove_1op(&mut p, StageSig::IDENTITY));
    }

    #[test]
    fn remove_2op_pairs_and_no_advance() {
        let mut p = Pipeline::new(3, 3).unwrap();
        for _ in 0..2 {
            p.stages_mut().push(Stage::alloc_lab2xyz());
            p.stages_mut().push(Stage::alloc_xyz2lab());
        }
        p.stages_mut().push(Stage::alloc_xyz2lab());
        assert!(remove_2op(&mut p, StageSig::LAB2_XYZ, StageSig::XYZ2_LAB));
        assert_eq!(sigs(&p), vec![StageSig::XYZ2_LAB]);
        assert!(!remove_2op(&mut p, StageSig::LAB2_XYZ, StageSig::XYZ2_LAB));
    }

    #[test]
    fn remove_2op_keeps_trailing_partner() {
        // A matching first element at the end of the list has no partner and stays.
        let mut p = Pipeline::new(3, 3).unwrap();
        p.stages_mut().push(Stage::alloc_xyz2lab());
        p.stages_mut().push(Stage::alloc_lab2xyz());
        p.stages_mut().push(Stage::alloc_lab2xyz());
        assert!(remove_2op(&mut p, StageSig::XYZ2_LAB, StageSig::LAB2_XYZ));
        assert_eq!(sigs(&p), vec![StageSig::LAB2_XYZ]);
    }

    #[test]
    fn multiply_matrix_folds_pair() {
        let mut p = Pipeline::new(3, 3).unwrap();
        p.stages_mut().push(mat_stage(SCALE2, None));
        p.stages_mut().push(mat_stage([1.0, 0.0, 0.0, 0.0, 3.0, 0.0, 0.0, 0.0, 1.0], None));
        assert!(multiply_matrix(&mut p));
        assert_eq!(p.stage_count(), 1);
        match p.stages()[0].data() {
            StageData::Matrix { coeffs, offset } => {
                assert_eq!(coeffs.as_slice(), &[2.0, 0.0, 0.0, 0.0, 6.0, 0.0, 0.0, 0.0, 2.0][..]);
                assert!(offset.is_none());
            }
            _ => panic!("expected matrix"),
        }
    }

    #[test]
    fn multiply_matrix_identity_product_removes_both() {
        let mut p = Pipeline::new(3, 3).unwrap();
        p.stages_mut().push(mat_stage(SCALE2, None));
        p.stages_mut().push(mat_stage(HALF, None));
        p.stages_mut().push(Stage::alloc_clip_negatives(3).unwrap());
        assert!(multiply_matrix(&mut p));
        assert_eq!(sigs(&p), vec![StageSig::CLIP_NEGATIVES]);
    }

    #[test]
    fn multiply_matrix_refuses_offset_and_discards_earlier_folds() {
        let mut p = Pipeline::new(3, 3).unwrap();
        p.stages_mut().push(mat_stage(SCALE2, None));
        p.stages_mut().push(mat_stage(HALF, None));
        p.stages_mut().push(mat_stage(SCALE2, Some([0.1, 0.0, 0.0])));
        p.stages_mut().push(mat_stage(HALF, None));
        // The first pair folds into an identity and is removed, but the pass then reports `false`.
        assert!(!multiply_matrix(&mut p));
        assert_eq!(p.stage_count(), 2);
    }

    #[test]
    fn multiply_matrix_refuses_non_3x3() {
        let mut p = Pipeline::new(3, 4).unwrap();
        p.stages_mut().push(Stage::alloc_matrix(4, 3, &[1.0; 12], None).unwrap());
        p.stages_mut().push(mat_stage(SCALE2, None));
        assert!(!multiply_matrix(&mut p));
        assert_eq!(p.stage_count(), 2);
    }

    #[test]
    fn pre_optimize_cascades_and_reports_change() {
        // Lab2XYZ, XYZ2Lab, then two matrices: the pair goes first, then the matrices fold away.
        let mut p = Pipeline::new(3, 3).unwrap();
        p.stages_mut().push(Stage::alloc_lab2xyz());
        p.stages_mut().push(Stage::alloc_xyz2lab());
        p.stages_mut().push(mat_stage(SCALE2, None));
        p.stages_mut().push(mat_stage(HALF, None));
        assert!(pre_optimize(&mut p));
        assert_eq!(p.stage_count(), 0);
        assert_eq!(p.input_channels(), 3);
        assert_eq!(p.output_channels(), 3);
        assert!(!pre_optimize(&mut p));
    }

    #[test]
    fn pre_optimize_keeps_other_stages() {
        let ctx = Context::new();
        let g = ToneCurve::build_gamma(&ctx, 1.0).unwrap();
        let mut p = Pipeline::new(3, 3).unwrap();
        p.stages_mut().push(Stage::alloc_tone_curves(&ctx, 3, Some(&[g.clone(), g.clone(), g])).unwrap());
        p.stages_mut().push(Stage::alloc_identity(3).unwrap());
        assert!(pre_optimize(&mut p));
        assert_eq!(sigs(&p), vec![StageSig::CURVE_SET]);
    }

    #[test]
    fn pre_optimize_nothing_to_do() {
        let mut p = Pipeline::new(3, 3).unwrap();
        p.stages_mut().push(Stage::alloc_clip_negatives(3).unwrap());
        assert!(!pre_optimize(&mut p));
        assert_eq!(p.stage_count(), 1);
    }
}
