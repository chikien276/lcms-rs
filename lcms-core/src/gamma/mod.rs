//! Tone curves (PLAN 3.6). C: cmsgamma.c. Units: gamma-curve (this file: builders/eval/accessors),
//! gamma-parametric (parametric), gamma-reverse-analysis (reverse: reverse/join/analysis), gamma-smooth.
use self::parametric::{get_parametric_curve_by_type, MINUS_INF, PLUS_INF};
use crate::context::Context;
use crate::error::{signal_error, ErrorCode, Result};
use crate::fixed::quick_saturate_word;
use crate::intrp::InterpParams;
use crate::math::fabs;
use crate::sig::{CMS_LERP_FLAGS_16BITS, CMS_LERP_FLAGS_FLOAT};
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

pub mod parametric;
pub mod reverse;
pub mod smooth;

#[derive(Clone)]
pub enum CurveSegment {
    Parametric { x0: f32, x1: f32, ty: i32, params: [f64; 10] },
    Sampled { x0: f32, x1: f32, points: Vec<f32> },
}

pub type ParamEval = Arc<dyn ParametricCurves>;

pub trait ParametricCurves: Send + Sync {
    /// `(type (positive), number of params)` pairs.
    fn types(&self) -> &[(i32, u32)];
    fn eval(&self, ty: i32, params: &[f64; 10], r: f64) -> f64;
}

#[derive(Clone)]
pub struct ToneCurve {
    pub(crate) interp: InterpParams,
    pub(crate) segments: Vec<CurveSegment>,
    pub(crate) seg_interp: Vec<Option<InterpParams>>,
    pub(crate) evals: Vec<Option<ParamEval>>,
    pub(crate) table16: Arc<[u16]>,
}

/// C: `cmsToneCurve` table limit in `AllocateToneCurveStruct`.
const MAX_TABLE_ENTRIES: usize = 32760;

/// C: `EntriesByGamma`
fn entries_by_gamma(gamma: f64) -> u32 {
    if fabs(gamma - 1.0) < 0.001 {
        return 2;
    }
    4096
}

impl ToneCurve {
    /// C: `AllocateToneCurveStruct` (src/cmsgamma.c). `table` is `Values` (may be empty when `segs`
    /// is given; the table is then zero-filled with `n_entries` entries, to be computed by the caller).
    // DIVERGENCE(gamma-curve): a parametric segment whose type is unknown (no evaluator) is rejected here
    // with `UnknownExtension`; C leaves the evaluator NULL and crashes at evaluation time.
    fn allocate(
        ctx: &Context,
        n_entries: usize,
        segs: &[CurveSegment],
        values: Option<&[u16]>,
    ) -> Result<Self> {
        if n_entries > MAX_TABLE_ENTRIES {
            return Err(signal_error(
                ctx,
                ErrorCode::Range,
                "Couldn't create tone curve of more than 32760 entries",
            ));
        }
        if n_entries == 0 && segs.is_empty() {
            return Err(signal_error(
                ctx,
                ErrorCode::Range,
                "Couldn't create tone curve with zero segments and no table",
            ));
        }

        let mut table: Vec<u16> = vec![0u16; n_entries];
        if let Some(v) = values {
            for (d, s) in table.iter_mut().zip(v.iter()) {
                *d = *s;
            }
        }

        let mut segments = Vec::with_capacity(segs.len());
        let mut seg_interp = Vec::with_capacity(segs.len());
        let mut evals: Vec<Option<ParamEval>> = Vec::with_capacity(segs.len());
        for sg in segs {
            match sg {
                CurveSegment::Sampled { points, .. } => {
                    seg_interp.push(Some(InterpParams::new_uniform(
                        ctx,
                        points.len() as u32,
                        1,
                        1,
                        CMS_LERP_FLAGS_FLOAT,
                    )?));
                    evals.push(None);
                }
                CurveSegment::Parametric { ty, .. } => {
                    seg_interp.push(None);
                    match get_parametric_curve_by_type(ctx, *ty) {
                        Some((c, _)) => evals.push(Some(c)),
                        None => {
                            return Err(signal_error(
                                ctx,
                                ErrorCode::UnknownExtension,
                                &alloc::format!("Invalid parametric curve type {}", ty),
                            ))
                        }
                    }
                }
            }
            segments.push(sg.clone());
        }

        let interp = InterpParams::new_uniform(ctx, n_entries as u32, 1, 1, CMS_LERP_FLAGS_16BITS)?;
        Ok(ToneCurve { interp, segments, seg_interp, evals, table16: Arc::from(table) })
    }

    /// C: `EvalSegmentedFn` (src/cmsgamma.c). Returns -Inf (`MINUS_INF`) if no valid segment is found.
    fn eval_segmented_fn(&self, r: f64) -> f64 {
        for i in (0..self.segments.len()).rev() {
            match &self.segments[i] {
                CurveSegment::Sampled { x0, x1, points } => {
                    if (r > *x0 as f64) && (r <= *x1 as f64) {
                        let r1: f32 = ((r - *x0 as f64) as f32) / (*x1 - *x0);
                        let mut out32 = [0.0f32; 1];
                        match &self.seg_interp[i] {
                            Some(ip) => ip.eval_f32(points, &[r1], &mut out32),
                            None => return MINUS_INF as f64,
                        }
                        return Self::clamp_inf(out32[0] as f64);
                    }
                }
                CurveSegment::Parametric { x0, x1, ty, params } => {
                    if (r > *x0 as f64) && (r <= *x1 as f64) {
                        let out = match &self.evals[i] {
                            Some(e) => e.eval(*ty, params, r),
                            None => return MINUS_INF as f64,
                        };
                        return Self::clamp_inf(out);
                    }
                }
            }
        }
        MINUS_INF as f64
    }

    /// C quirk replicated: `isinf(Out)` is true for both infinities, so -Inf also becomes `PLUS_INF`
    /// (the C `isinf(-Out)` branch is dead code).
    #[inline]
    fn clamp_inf(out: f64) -> f64 {
        if out.is_infinite() {
            PLUS_INF as f64
        } else {
            out
        }
    }

    /// C: `cmsBuildTabulatedToneCurve16`
    pub fn build_tabulated16(ctx: &Context, values: &[u16]) -> Result<Self> {
        Self::allocate(ctx, values.len(), &[], Some(values))
    }

    /// C: `cmsBuildSegmentedToneCurve`
    pub fn build_segmented(ctx: &Context, segs: &[CurveSegment]) -> Result<Self> {
        let mut n_grid_points = 4096usize;
        // Optimization for identity curves.
        if segs.len() == 1 {
            if let CurveSegment::Parametric { ty: 1, params, .. } = &segs[0] {
                n_grid_points = entries_by_gamma(params[0]) as usize;
            }
        }
        let mut g = Self::allocate(ctx, n_grid_points, segs, None)?;
        let mut table = alloc::vec![0u16; n_grid_points];
        for (i, t) in table.iter_mut().enumerate() {
            let r = (i as f64) / ((n_grid_points - 1) as f64);
            let val = g.eval_segmented_fn(r);
            // Round and saturate
            *t = quick_saturate_word(val * 65535.0);
        }
        g.table16 = Arc::from(table);
        Ok(g)
    }

    /// C: `cmsBuildTabulatedToneCurveFloat`
    // DIVERGENCE(gamma-curve): empty `values` returns `Err(Range)` instead of NULL.
    pub fn build_tabulated_f32(ctx: &Context, values: &[f32]) -> Result<Self> {
        if values.is_empty() {
            return Err(signal_error(ctx, ErrorCode::Range, "Couldn't create tone curve with no entries"));
        }
        let mut p0 = [0.0f64; 10];
        p0[0] = 1.0;
        p0[3] = values[0] as f64;
        let mut p2 = [0.0f64; 10];
        p2[0] = 1.0;
        p2[3] = values[values.len() - 1] as f64;
        let seg = [
            CurveSegment::Parametric { x0: MINUS_INF, x1: 0.0, ty: 6, params: p0 },
            CurveSegment::Sampled { x0: 0.0, x1: 1.0, points: values.to_vec() },
            CurveSegment::Parametric { x0: 1.0, x1: PLUS_INF, ty: 6, params: p2 },
        ];
        Self::build_segmented(ctx, &seg)
    }

    /// C: `cmsBuildParametricToneCurve`. Fewer parameters than the type needs is an error.
    // DIVERGENCE(gamma-curve): C reads past the end of `Params` in that case; Rust returns `Err(Range)`.
    pub fn build_parametric(ctx: &Context, ty: i32, params: &[f64]) -> Result<Self> {
        let (c, pos) = match get_parametric_curve_by_type(ctx, ty) {
            Some(x) => x,
            None => {
                return Err(signal_error(
                    ctx,
                    ErrorCode::UnknownExtension,
                    &alloc::format!("Invalid parametric curve type {}", ty),
                ))
            }
        };
        let count = c.types()[pos].1 as usize;
        if count > 10 || params.len() < count {
            return Err(signal_error(ctx, ErrorCode::Range, "Not enough parameters for parametric curve"));
        }
        let mut p = [0.0f64; 10];
        p[..count].copy_from_slice(&params[..count]);
        let seg = CurveSegment::Parametric { x0: MINUS_INF, x1: PLUS_INF, ty, params: p };
        Self::build_segmented(ctx, core::slice::from_ref(&seg))
    }

    /// C: `cmsBuildGamma`
    pub fn build_gamma(ctx: &Context, g: f64) -> Result<Self> {
        Self::build_parametric(ctx, 1, &[g])
    }

    /// C: `cmsDupToneCurve`
    pub fn dup(&self) -> Self {
        self.clone()
    }

    /// C: `cmsEvalToneCurveFloat`
    pub fn eval_f32(&self, v: f32) -> f32 {
        // Pure 16 bits table: limited-precision tone curve
        if self.segments.is_empty() {
            let i = quick_saturate_word((v as f64) * 65535.0);
            let o = self.eval16(i);
            return (o as f64 / 65535.0) as f32;
        }
        self.eval_segmented_fn(v as f64) as f32
    }

    /// C: `cmsEvalToneCurve16`
    pub fn eval16(&self, v: u16) -> u16 {
        let mut out = [0u16; 1];
        self.interp.eval16(&self.table16, &[v], &mut out);
        out[0]
    }

    /// C: `cmsGetToneCurveEstimatedTableEntries`
    pub fn estimated_table_entries(&self) -> u32 {
        self.table16.len() as u32
    }

    /// C: `cmsGetToneCurveEstimatedTable`
    pub fn estimated_table(&self) -> &[u16] {
        &self.table16
    }

    /// C: `cmsGetToneCurveSegment` (`None` when `n` is out of range)
    pub fn segment(&self, n: i32) -> Option<&CurveSegment> {
        if n < 0 {
            return None;
        }
        self.segments.get(n as usize)
    }

    /// C: `cmsGetToneCurveParametricType`: 0 unless the curve has exactly one parametric segment
    /// (a single sampled segment has type 0 as well).
    pub fn parametric_type(&self) -> i32 {
        if self.segments.len() != 1 {
            return 0;
        }
        match &self.segments[0] {
            CurveSegment::Parametric { ty, .. } => *ty,
            CurveSegment::Sampled { .. } => 0,
        }
    }

    /// C: `cmsIsToneCurveMultisegment`
    pub fn is_multisegment(&self) -> bool {
        self.segments.len() > 1
    }

    /// C: `cmsEstimateGamma`, `cmsIsToneCurveLinear`, ... are added by gamma-curve / gamma-reverse-analysis.
    pub fn table16(&self) -> &[u16] {
        &self.table16
    }
    /// Test-only poke (copy-on-write when the table is shared).
    #[doc(hidden)]
    pub fn table16_mut(&mut self) -> &mut [u16] {
        if Arc::get_mut(&mut self.table16).is_none() {
            self.table16 = Arc::from(self.table16.to_vec());
        }
        Arc::get_mut(&mut self.table16).expect("unique after copy")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gamma_one_is_two_entries() {
        let ctx = Context::new();
        let c = ToneCurve::build_gamma(&ctx, 1.0).unwrap();
        assert_eq!(c.estimated_table_entries(), 2);
        assert_eq!(c.table16(), &[0, 65535]);
        assert_eq!(c.eval16(32768), 32768);
        assert_eq!(c.parametric_type(), 1);
        assert!(!c.is_multisegment());
        let g = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
        assert_eq!(g.estimated_table_entries(), 4096);
        assert!(g.segment(1).is_none());
    }

    #[test]
    fn tabulated16_roundtrip_and_errors() {
        let ctx = Context::new();
        let c = ToneCurve::build_tabulated16(&ctx, &[0, 65535]).unwrap();
        assert_eq!(c.eval16(0x8000), 0x8000);
        assert_eq!(c.eval_f32(1.0), 1.0);
        assert_eq!(c.parametric_type(), 0);
        assert!(ToneCurve::build_tabulated16(&ctx, &[]).is_err());
        assert!(ToneCurve::build_parametric(&ctx, 99, &[1.0]).is_err());
    }
}
