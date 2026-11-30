//! Stage constructors, getters, `Clone` and the small non-evaluating helpers of `cmslut.c`.
//! Unit: lut-core-stages. The `Evaluate*` bodies of the curve, matrix, CLUT and PCS stages belong to
//! their own units (lut-stage-clut, lut-stage-eval-pcs); only `EvaluateIdentity` and `Clipper` live here.
//!
//! Naming: `cmsStageAllocX` becomes `Stage::alloc_x`, `_cmsStageAllocX` becomes `Stage::alloc_x` as well.
//! `cmsStageFree` is `Drop`. `cmsStageDup` is `Clone`. Context IDs are gone (PLAN D11).
//! `cmsStageNext` is replaced by slice iteration over `Pipeline::stages()`.
use super::{Stage, StageData, StageImpl};
use crate::cms_err;
use crate::context::Context;
use crate::error::Result;
use crate::gamma::ToneCurve;
use crate::sig::StageSig;
use crate::types::MAX_STAGE_CHANNELS;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// Rejects channel counts above `MAX_STAGE_CHANNELS`. The C evaluators use 128-entry buffers.
/// C only asserts or overflows here. DIVERGENCE(lut-core-stages): see port/DIVERGENCES.md.
fn check_channels(n: u32) -> Result<()> {
    if n as usize > MAX_STAGE_CHANNELS {
        return Err(cms_err!(Range, "stage channel count {} exceeds {}", n, MAX_STAGE_CHANNELS));
    }
    Ok(())
}

/// C: `EvaluateIdentity` (src/cmslut.c). Copies `n` input channels to the output (memmove).
pub(crate) fn evaluate_identity(n: usize, input: &[f32], out: &mut [f32]) {
    out[..n].copy_from_slice(&input[..n]);
}

/// C: `Clipper` (src/cmslut.c). Negative values become 0. NaN and -0.0 pass through, because the
/// C ternary `n < 0 ? 0 : n` is kept as written and `f32::max` is not used.
pub(crate) fn clipper(n: usize, input: &[f32], out: &mut [f32]) {
    for i in 0..n {
        let v = input[i];
        out[i] = if v < 0.0 { 0.0 } else { v };
    }
}

/// C: `CubeSize` (src/cmslut.c). Number of grid nodes of a hypercube with `b` dimensions, where
/// `dims[b-1]` is the last dimension and it varies fastest. Returns 0 for any dimension <= 1, or when
/// the product overflows `UINT_MAX / 15`. An out-of-range `b` returns 0 (C reads past the array here).
pub(crate) fn cube_size(dims: &[u32], b: usize) -> u32 {
    let mut rv: u64 = 1;
    let mut b = b;
    while b > 0 {
        let dim = match dims.get(b - 1) {
            Some(&d) => d,
            None => return 0,
        };
        if dim <= 1 {
            return 0;
        }
        // Overflow check: UINT_MAX / dim is an unsigned int division, promoted to u64 for the compare.
        if rv > (u32::MAX / dim) as u64 {
            return 0;
        }
        rv *= dim as u64;
        b -= 1;
    }
    // Again, prevent overflow.
    if rv > (u32::MAX / 15) as u64 {
        return 0;
    }
    rv as u32
}

/// C: `cmsPipelineCheckAndRetreiveStages` (src/cmslut.c). Matches the stage type sequence `sigs`
/// against `stages`. On a match it returns the stage indices, which are `0..n` in order. The C
/// variadic out-pointers are not needed in Rust. `Pipeline::check_and_retrieve` in `pipeline.rs`
/// (owned by lut-pipeline) should delegate to this function.
pub fn check_and_retrieve_stages(stages: &[Stage], sigs: &[StageSig]) -> Option<Vec<usize>> {
    if stages.len() != sigs.len() {
        return None;
    }
    if stages.iter().zip(sigs.iter()).all(|(s, &t)| s.ty == t) {
        Some((0..stages.len()).collect())
    } else {
        None
    }
}

/// C: `CurveSetDup`, `MatrixElemDup`, `CLUTElemDup`, `IdentitySampler` payload copies. Used by
/// `Clone for Stage`. `Custom` stages use their `box_clone`.
fn dup_data(d: &StageData) -> StageData {
    match d {
        StageData::Identity => StageData::Identity,
        StageData::Curves(c) => StageData::Curves(c.clone()),
        StageData::Matrix { coeffs, offset } => {
            StageData::Matrix { coeffs: coeffs.clone(), offset: offset.clone() }
        }
        StageData::Clut(c) => StageData::Clut(c.clone()),
        StageData::Lab2Xyz => StageData::Lab2Xyz,
        StageData::Xyz2Lab => StageData::Xyz2Lab,
        StageData::ClipNegatives => StageData::ClipNegatives,
        StageData::NamedColor { list, use_pcs } => {
            StageData::NamedColor { list: list.clone(), use_pcs: *use_pcs }
        }
        StageData::Custom(s) => StageData::Custom(s.box_clone()),
    }
}

/// C: `cmsStageDup` (src/cmslut.c). Copies the type, the implements tag, the channels and the payload.
/// C leaves `Data` NULL for stages with no `DupElemPtr`, which is the same as copying a unit payload here.
impl Clone for Stage {
    fn clone(&self) -> Self {
        Stage {
            ty: self.ty,
            implements: self.implements,
            n_in: self.n_in,
            n_out: self.n_out,
            data: dup_data(&self.data),
        }
    }
}

impl Stage {
    /// C: `_cmsStageAllocPlaceholder` (src/cmslut.c). `implements` starts equal to `ty`, as in C.
    /// Allocation cannot fail in Rust, so this returns `Stage` and not `Result`.
    pub(crate) fn alloc_placeholder(ty: StageSig, n_in: u32, n_out: u32, data: StageData) -> Stage {
        Stage { ty, implements: ty, n_in, n_out, data }
    }

    /// C: `cmsStageAllocIdentity` (src/cmslut.c). Identity stage with `n` channels in and out.
    pub fn alloc_identity(n: u32) -> Result<Stage> {
        check_channels(n)?;
        Ok(Stage::alloc_placeholder(StageSig::IDENTITY, n, n, StageData::Identity))
    }

    /// C: `cmsStageAllocToneCurves` (src/cmslut.c). One curve per channel, `n_in == n_out == n`.
    /// `curves == None` builds `n` gamma-1.0 curves. Otherwise the first `n` entries are cloned.
    /// C returns NULL for `n == 0`, because `_cmsCalloc(0)` returns NULL. This returns `Err` as well.
    pub fn alloc_tone_curves(ctx: &Context, n: u32, curves: Option<&[ToneCurve]>) -> Result<Stage> {
        check_channels(n)?;
        if n == 0 {
            return Err(cms_err!(Range, "tone curve set needs at least one channel"));
        }
        let owned: Vec<ToneCurve> = match curves {
            None => {
                let mut v = Vec::with_capacity(n as usize);
                for _ in 0..n {
                    v.push(ToneCurve::build_gamma(ctx, 1.0)?);
                }
                v
            }
            Some(cs) => {
                if cs.len() < n as usize {
                    return Err(cms_err!(Range, "tone curve set needs {} curves, got {}", n, cs.len()));
                }
                cs[..n as usize].to_vec()
            }
        };
        Ok(Stage::alloc_placeholder(StageSig::CURVE_SET, n, n, StageData::Curves(owned)))
    }

    /// C: `_cmsStageAllocIdentityCurves` (src/cmslut.c). Gamma-1.0 curve set whose `implements` is
    /// the identity element.
    pub fn alloc_identity_curves(ctx: &Context, n: u32) -> Result<Stage> {
        let mut s = Stage::alloc_tone_curves(ctx, n, None)?;
        s.implements = StageSig::IDENTITY;
        Ok(s)
    }

    /// C: `cmsStageAllocMatrix` (src/cmslut.c). `matrix` is row-major `rows x cols`, `n_in == cols`
    /// and `n_out == rows`. `offset`, when present, has `rows` entries. Input slices may be longer
    /// than needed. The first `rows*cols` (or `rows`) entries are copied.
    ///
    /// The C overflow checks are kept with the same u32 wrapping, so the accepted sizes match C.
    /// `rows`, `cols` <= `MAX_STAGE_CHANNELS` is additionally required (DIVERGENCE(lut-core-stages)).
    pub fn alloc_matrix(rows: u32, cols: u32, matrix: &[f64], offset: Option<&[f64]>) -> Result<Stage> {
        let n = rows.wrapping_mul(cols);
        // Overflow checks, in C order. A zero dimension makes n == 0 (or a wrapped n), so no division by 0.
        if n == 0 {
            return Err(cms_err!(Range, "matrix has no elements"));
        }
        if n >= u32::MAX / cols {
            return Err(cms_err!(Range, "matrix size overflows"));
        }
        if n >= u32::MAX / rows {
            return Err(cms_err!(Range, "matrix size overflows"));
        }
        if n < rows || n < cols {
            return Err(cms_err!(Range, "matrix size overflows"));
        }
        check_channels(rows)?;
        check_channels(cols)?;
        let n = n as usize;
        if matrix.len() < n {
            return Err(cms_err!(Range, "matrix needs {} coefficients, got {}", n, matrix.len()));
        }
        let coeffs = matrix[..n].to_vec();
        let offset = match offset {
            None => None,
            Some(o) => {
                if o.len() < rows as usize {
                    return Err(cms_err!(Range, "matrix offset needs {} entries, got {}", rows, o.len()));
                }
                Some(o[..rows as usize].to_vec())
            }
        };
        Ok(Stage::alloc_placeholder(StageSig::MATRIX, cols, rows, StageData::Matrix { coeffs, offset }))
    }

    /// C: `_cmsStageClipNegatives` (src/cmslut.c). `n` channels in and out.
    pub fn alloc_clip_negatives(n: u32) -> Result<Stage> {
        check_channels(n)?;
        Ok(Stage::alloc_placeholder(StageSig::CLIP_NEGATIVES, n, n, StageData::ClipNegatives))
    }

    /// C: `cmsStageInputChannels`.
    pub fn input_channels(&self) -> u32 {
        self.n_in
    }

    /// C: `cmsStageOutputChannels`.
    pub fn output_channels(&self) -> u32 {
        self.n_out
    }

    /// C: `cmsStageType`.
    pub fn stage_type(&self) -> StageSig {
        self.ty
    }

    /// C: `cmsStageData`. The payload is an enum, so the C `void*` cast is not needed.
    pub fn data(&self) -> &StageData {
        &self.data
    }

    /// The stage's logical element (`Implements`). It is preserved by `Clone`.
    pub fn implements(&self) -> StageSig {
        self.implements
    }

    /// C: `_cmsStageGetPtrToCurveSet`. `None` for stages that are not curve sets.
    /// C would dereference a non-curve payload here.
    pub fn curve_set(&self) -> Option<&[ToneCurve]> {
        match &self.data {
            StageData::Curves(c) => Some(c.as_slice()),
            _ => None,
        }
    }
}

/// Helper so that a plugin stage can be built from a boxed `StageImpl`.
pub fn custom_stage(ty: StageSig, n_in: u32, n_out: u32, imp: Box<dyn StageImpl>) -> Result<Stage> {
    check_channels(n_in)?;
    check_channels(n_out)?;
    Ok(Stage::alloc_placeholder(ty, n_in, n_out, StageData::Custom(imp)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use core::any::Any;

    #[test]
    fn identity_fields() {
        let s = Stage::alloc_identity(3).unwrap();
        assert_eq!(s.stage_type(), StageSig::IDENTITY);
        assert_eq!(s.implements(), StageSig::IDENTITY);
        assert_eq!(s.input_channels(), 3);
        assert_eq!(s.output_channels(), 3);
        assert!(matches!(s.data(), StageData::Identity));
        assert!(s.curve_set().is_none());
    }

    #[test]
    fn identity_channel_limits() {
        assert_eq!(Stage::alloc_identity(0).unwrap().input_channels(), 0);
        assert_eq!(Stage::alloc_identity(128).unwrap().input_channels(), 128);
        assert!(Stage::alloc_identity(129).is_err());
    }

    #[test]
    fn placeholder_implements_defaults_to_type() {
        let s = Stage::alloc_placeholder(StageSig::CLIP_NEGATIVES, 2, 2, StageData::ClipNegatives);
        assert_eq!(s.implements(), StageSig::CLIP_NEGATIVES);
        assert_eq!(s.stage_type(), StageSig::CLIP_NEGATIVES);
    }

    #[test]
    fn matrix_3x3_with_offset() {
        let m = [1.0, 0.0, 0.5, 0.0, 2.0, 0.0, 0.0, 0.0, 3.0];
        let o = [0.1, 0.2, 0.3];
        let s = Stage::alloc_matrix(3, 3, &m, Some(&o)).unwrap();
        assert_eq!(s.stage_type(), StageSig::MATRIX);
        assert_eq!((s.input_channels(), s.output_channels()), (3, 3));
        match s.data() {
            StageData::Matrix { coeffs, offset } => {
                assert_eq!(coeffs.as_slice(), &m[..]);
                assert_eq!(offset.as_deref(), Some(&o[..]));
            }
            _ => panic!("expected matrix payload"),
        }
    }

    #[test]
    fn matrix_non_square_in_is_cols_out_is_rows() {
        let m = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]; // 2 rows x 3 cols
        let s = Stage::alloc_matrix(2, 3, &m, None).unwrap();
        assert_eq!(s.input_channels(), 3);
        assert_eq!(s.output_channels(), 2);
        match s.data() {
            StageData::Matrix { coeffs, offset } => {
                assert_eq!(coeffs.len(), 6);
                assert!(offset.is_none());
            }
            _ => panic!("expected matrix payload"),
        }
    }

    #[test]
    fn matrix_rejects_bad_sizes() {
        let m = [0.0f64; 16];
        assert!(Stage::alloc_matrix(0, 3, &m, None).is_err());
        assert!(Stage::alloc_matrix(3, 0, &m, None).is_err());
        // Too few coefficients.
        assert!(Stage::alloc_matrix(3, 3, &m[..8], None).is_err());
        // Offset shorter than rows.
        assert!(Stage::alloc_matrix(3, 3, &m, Some(&m[..2])).is_err());
        // Over the channel cap.
        assert!(Stage::alloc_matrix(129, 1, &m, None).is_err());
        assert!(Stage::alloc_matrix(1, 129, &m, None).is_err());
    }

    #[test]
    fn matrix_wrapped_product_is_rejected_like_c() {
        // 65536 * 65536 wraps to 0 in u32, so C returns NULL.
        assert!(Stage::alloc_matrix(65536, 65536, &[], None).is_err());
    }

    #[test]
    fn clip_negatives_fields() {
        let s = Stage::alloc_clip_negatives(3).unwrap();
        assert_eq!(s.stage_type(), StageSig::CLIP_NEGATIVES);
        assert_eq!(s.input_channels(), 3);
        assert!(matches!(s.data(), StageData::ClipNegatives));
    }

    #[test]
    fn clipper_semantics_match_c_ternary() {
        let input = [-1.0f32, 0.5, f32::NAN, -0.0];
        let mut out = [9.0f32; 4];
        clipper(4, &input, &mut out);
        assert_eq!(out[0].to_bits(), 0.0f32.to_bits());
        assert_eq!(out[1].to_bits(), 0.5f32.to_bits());
        assert!(out[2].is_nan());
        // -0.0 < 0 is false in C, so -0.0 is passed through.
        assert_eq!(out[3].to_bits(), (-0.0f32).to_bits());
    }

    #[test]
    fn evaluate_identity_copies_n_channels() {
        let input = [0.25f32, 0.5, 0.75, 1.0];
        let mut out = [0.0f32; 4];
        evaluate_identity(3, &input, &mut out);
        assert_eq!(out, [0.25, 0.5, 0.75, 0.0]);
    }

    #[test]
    fn cube_size_golden_values() {
        // Hand-computed from the C CubeSize loop.
        assert_eq!(cube_size(&[2, 3, 5], 3), 30);
        assert_eq!(cube_size(&[2, 3, 5], 2), 6); // uses dims[0] * dims[1]
        assert_eq!(cube_size(&[2, 3, 5], 0), 1); // empty product
        assert_eq!(cube_size(&[1, 3], 2), 0); // dimension <= 1
        assert_eq!(cube_size(&[0, 3], 2), 0);
        assert_eq!(cube_size(&[17; 15], 15), 0); // 17^15 overflows
        assert_eq!(cube_size(&[2, 3], 5), 0); // b beyond the array
    }

    #[test]
    fn cube_size_limit_boundary() {
        // UINT_MAX / 15 == 286331153.
        assert_eq!(cube_size(&[286331153], 1), 286331153);
        assert_eq!(cube_size(&[286331154], 1), 0);
    }

    #[test]
    fn check_and_retrieve_matches_sequence() {
        let stages = [Stage::alloc_identity(3).unwrap(), Stage::alloc_clip_negatives(3).unwrap()];
        assert_eq!(
            check_and_retrieve_stages(&stages, &[StageSig::IDENTITY, StageSig::CLIP_NEGATIVES]),
            Some(alloc::vec![0, 1])
        );
        assert_eq!(check_and_retrieve_stages(&stages, &[StageSig::IDENTITY]), None);
        assert_eq!(check_and_retrieve_stages(&stages, &[StageSig::CLIP_NEGATIVES, StageSig::IDENTITY]), None);
        let empty: [Stage; 0] = [];
        assert_eq!(check_and_retrieve_stages(&empty, &[]), Some(alloc::vec![]));
    }

    #[test]
    fn check_and_retrieve_uses_type_not_implements() {
        // A matrix that implements IDENTITY still matches on its type (MATRIX), as C does.
        let mut s = Stage::alloc_matrix(1, 1, &[1.0], None).unwrap();
        s.implements = StageSig::IDENTITY;
        let stages = [s];
        assert_eq!(check_and_retrieve_stages(&stages, &[StageSig::MATRIX]), Some(alloc::vec![0]));
        assert_eq!(check_and_retrieve_stages(&stages, &[StageSig::IDENTITY]), None);
    }

    #[test]
    fn clone_keeps_fields_and_payload() {
        let m = [2.0, 0.0, 0.0, 2.0];
        let mut a = Stage::alloc_matrix(2, 2, &m, None).unwrap();
        a.implements = StageSig::IDENTITY;
        let b = a.clone();
        assert_eq!(b.stage_type(), StageSig::MATRIX);
        assert_eq!(b.implements(), StageSig::IDENTITY);
        assert_eq!(b.input_channels(), 2);
        assert_eq!(b.output_channels(), 2);
        match (a.data(), b.data()) {
            (StageData::Matrix { coeffs: ca, .. }, StageData::Matrix { coeffs: cb, .. }) => {
                assert_eq!(ca, cb);
            }
            _ => panic!("expected matrix payloads"),
        }
    }

    #[derive(Clone)]
    struct Doubler;
    impl StageImpl for Doubler {
        fn eval(&self, input: &[f32], out: &mut [f32]) {
            for (o, i) in out.iter_mut().zip(input) {
                *o = *i * 2.0;
            }
        }
        fn box_clone(&self) -> Box<dyn StageImpl> {
            Box::new(self.clone())
        }
        fn as_any(&self) -> &dyn Any {
            self
        }
    }

    #[test]
    fn clone_of_custom_stage_uses_box_clone() {
        let s = custom_stage(StageSig::MATRIX, 1, 1, Box::new(Doubler)).unwrap();
        let c = s.clone();
        match c.data() {
            StageData::Custom(imp) => {
                let mut out = [0.0f32];
                imp.eval(&[3.0], &mut out);
                assert_eq!(out[0], 6.0);
            }
            _ => panic!("expected custom payload"),
        }
    }

    #[test]
    fn tone_curves_gamma_default_and_identity_curves() {
        let ctx = Context::new();
        let s = Stage::alloc_tone_curves(&ctx, 3, None).unwrap();
        assert_eq!(s.stage_type(), StageSig::CURVE_SET);
        assert_eq!(s.curve_set().unwrap().len(), 3);
        let id = Stage::alloc_identity_curves(&ctx, 3).unwrap();
        assert_eq!(id.stage_type(), StageSig::CURVE_SET);
        assert_eq!(id.implements(), StageSig::IDENTITY);
    }

    #[test]
    fn tone_curves_zero_channels_rejected() {
        assert!(Stage::alloc_tone_curves(&Context::new(), 0, None).is_err());
    }
}
