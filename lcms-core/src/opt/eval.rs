//! Optimized 16-bit evaluators of `cmsopt.c` (unit opt-evaluators-basic).
//!
//! C installs an evaluator with `_cmsPipelineSetOptimizationParameters(Lut, Eval16Fn, Data, Free, Dup)`.
//! Here each evaluator is a value of [`OptEval`] (or any other [`OptimizedEval16`]), installed with
//! `Pipeline::set_optimized`. `Drop` replaces the free functions and `Clone` replaces the dup functions.
//! Every table is an `Arc<[u16]>` (PLAN D5), so a clone shares the table and never copies it.
//!
//! Ported here: `Eval16nop1D` (the `None` slot of [`Prelin16`]), `CLUTEval16`, `PrelinEval16` with
//! `PrelinOpt16alloc` / `PrelinOpt16free` / `Prelin16dup`, `CurvesAlloc` / `CurvesFree` / `CurvesDup` with
//! `FastEvaluateCurves8` / `FastEvaluateCurves16`, `FastIdentity16`, `IsDegenerated`, `AllCurvesAreLinear`.

use crate::alloc_util::{try_vec, MAX_MEMORY_FOR_ALLOC};
use crate::cms_err;
use crate::error::Result;
use crate::fixed::from_8_to_16;
use crate::gamma::ToneCurve;
use crate::intrp::InterpParams;
use crate::lut::{OptimizedEval16, Stage};
use crate::types::{MAX_CHANNELS, MAX_INPUT_DIMENSIONS};
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

/// A 16-bit interpolator together with the table it reads. `InterpParams` owns no table (PLAN D5), so the
/// C pair of `cmsInterpParams` and its `Table` pointer becomes this struct. `Clone` shares the `Arc`.
#[derive(Clone)]
pub struct Lerp16Table {
    pub params: InterpParams,
    pub table: Arc<[u16]>,
}

impl Lerp16Table {
    /// C: `p->Interpolation.Lerp16(In, Out, p)` for the table held by `p`.
    #[inline]
    pub fn eval16(&self, input: &[u16], out: &mut [u16]) {
        self.params.eval16(&self.table, input, out);
    }

    /// The 16-bit interpolator of a tone curve (C: `In[i]->InterpParams`, with its `Table16`).
    pub fn from_curve(curve: &ToneCurve) -> Self {
        Lerp16Table { params: curve.interp.clone(), table: curve.table16.clone() }
    }
}

/// C: `Prelin16Data`. Curve, CLUT, curve evaluator for 16-bit data. A `None` curve is C's `Eval16nop1D`
/// (copy one value).
#[derive(Clone)]
pub struct Prelin16 {
    n_in: usize,
    n_out: usize,
    curves_in: Vec<Option<Lerp16Table>>,
    clut: Lerp16Table,
    curves_out: Vec<Option<Lerp16Table>>,
}

impl Prelin16 {
    /// C: `PrelinOpt16alloc`. `curves_in` / `curves_out` of `None` are C's NULL arrays (identity curves).
    // DIVERGENCE(opt-evaluators-basic): C indexes past a too-short curve array, or past its fixed
    // `MAX_INPUT_DIMENSIONS` / `cmsMAXCHANNELS` buffers, which is undefined behaviour. Rust returns `Err(Range)`.
    // C also runs the CLUT with whatever channel count it has. Rust requires the CLUT to have `n_in` inputs
    // and at least `n_out` outputs.
    pub fn alloc(
        clut: Lerp16Table,
        n_in: u32,
        curves_in: Option<&[ToneCurve]>,
        n_out: u32,
        curves_out: Option<&[ToneCurve]>,
    ) -> Result<Self> {
        let n_in = n_in as usize;
        let n_out = n_out as usize;
        if n_in > MAX_INPUT_DIMENSIONS || n_out > MAX_CHANNELS {
            return Err(cms_err!(Range, "prelin channels {}/{} out of range", n_in, n_out));
        }
        let clut_in = clut.params.n_inputs as usize;
        let clut_out = clut.params.n_outputs as usize;
        if clut_in != n_in || clut_out < n_out || clut_out > MAX_CHANNELS {
            return Err(cms_err!(
                Range,
                "prelin CLUT channels {}/{} do not match {}/{}",
                clut_in,
                clut_out,
                n_in,
                n_out
            ));
        }
        let curves_in = build_side(curves_in, n_in, "input")?;
        let curves_out = build_side(curves_out, n_out, "output")?;
        Ok(Prelin16 { n_in, n_out, curves_in, clut, curves_out })
    }

    /// C: `PrelinEval16`. `input` needs `n_in` entries and `output` needs `n_out` entries.
    pub fn eval16(&self, input: &[u16], output: &mut [u16]) {
        let mut abc = [0u16; MAX_INPUT_DIMENSIONS];
        let mut def = [0u16; MAX_CHANNELS];
        for i in 0..self.n_in {
            match &self.curves_in[i] {
                None => abc[i] = input[i],
                Some(c) => c.eval16(&input[i..i + 1], &mut abc[i..i + 1]),
            }
        }
        let clut_out = self.clut.params.n_outputs as usize;
        self.clut.eval16(&abc[..self.n_in], &mut def[..clut_out]);
        for i in 0..self.n_out {
            match &self.curves_out[i] {
                None => output[i] = def[i],
                Some(c) => c.eval16(&def[i..i + 1], &mut output[i..i + 1]),
            }
        }
    }
}

/// Builds one side (input or output) of a [`Prelin16`]. `None` curves give identity slots.
fn build_side(curves: Option<&[ToneCurve]>, n: usize, side: &str) -> Result<Vec<Option<Lerp16Table>>> {
    let mut v = Vec::with_capacity(n);
    for i in 0..n {
        v.push(match curves {
            None => None,
            Some(cs) => match cs.get(i) {
                Some(c) => Some(Lerp16Table::from_curve(c)),
                None => return Err(cms_err!(Range, "missing {} prelinearization curve {}", side, i)),
            },
        });
    }
    Ok(v)
}

/// The optimized evaluators of this unit, one variant per C `Eval16Fn`.
#[derive(Clone)]
pub enum OptEval {
    /// C: `FastIdentity16`. C reads `InputChannels` from the pipeline at run time. The count is fixed here.
    Identity { n_channels: u32 },
    /// C: `CLUTEval16`.
    Clut(Lerp16Table),
    /// C: `PrelinEval16`.
    Prelin16(Prelin16),
    /// C: `FastEvaluateCurves8`.
    Curves8(Curves16Data),
    /// C: `FastEvaluateCurves16`.
    Curves16(Curves16Data),
}

impl OptimizedEval16 for OptEval {
    fn eval16(&self, input: &[u16], out: &mut [u16]) {
        match self {
            OptEval::Identity { n_channels } => {
                let n = *n_channels as usize;
                out[..n].copy_from_slice(&input[..n]);
            }
            OptEval::Clut(c) => {
                let n_in = c.params.n_inputs as usize;
                let n_out = c.params.n_outputs as usize;
                c.eval16(&input[..n_in], &mut out[..n_out]);
            }
            OptEval::Prelin16(p) => p.eval16(input, out),
            OptEval::Curves8(c) => c.eval8(input, out),
            OptEval::Curves16(c) => c.eval16(input, out),
        }
    }

    /// Every variant survives a pipeline duplicate. C copies `Eval16Fn` and `Data` as they are, and the
    /// duplicate shares the table through the `Arc`.
    fn box_clone(&self) -> Option<Box<dyn OptimizedEval16>> {
        Some(Box::new(self.clone()))
    }
}

/// C: `Curves16Data`. One table per curve, all of `n_elements` entries.
#[derive(Clone)]
pub struct Curves16Data {
    n_elements: usize,
    curves: Vec<Vec<u16>>,
}

impl Curves16Data {
    /// C: `CurvesAlloc`. A 256-entry table is indexed by 8-bit values, so entry `j` is `G[i]` evaluated at
    /// `FROM_8_TO_16(j)`. Any other size evaluates entry `j` at `(u16) j`.
    pub fn alloc(n_curves: u32, n_elements: u32, g: &[ToneCurve]) -> Result<Self> {
        let n_curves = n_curves as usize;
        let n_el = n_elements as usize;
        if n_curves == 0 || n_el == 0 {
            return Err(cms_err!(Range, "curve table needs at least one curve and one element"));
        }
        if g.len() < n_curves {
            return Err(cms_err!(Range, "{} curves given, {} needed", g.len(), n_curves));
        }
        let mut curves = Vec::with_capacity(n_curves);
        for c in &g[..n_curves] {
            let mut t = try_vec::<u16>(n_el, MAX_MEMORY_FOR_ALLOC)?;
            for (j, slot) in t.iter_mut().enumerate() {
                *slot = if n_el == 256 { c.eval16(from_8_to_16(j as u8)) } else { c.eval16(j as u16) };
            }
            curves.push(t);
        }
        Ok(Curves16Data { n_elements: n_el, curves })
    }

    /// C: `FastEvaluateCurves8`. `Out[i] = Curves[i][In[i] >> 8]`.
    // DIVERGENCE(opt-evaluators-basic): an index past the table (only possible when the table is not the
    // 256 entries this evaluator expects) is clamped to the last entry. C reads out of bounds.
    pub fn eval8(&self, input: &[u16], out: &mut [u16]) {
        for (i, c) in self.curves.iter().enumerate() {
            let idx = ((input[i] >> 8) as usize).min(self.n_elements - 1);
            out[i] = c[idx];
        }
    }

    /// C: `FastEvaluateCurves16`. `Out[i] = Curves[i][In[i]]`.
    // DIVERGENCE(opt-evaluators-basic): same clamp as `eval8` for a table shorter than 65536 entries.
    pub fn eval16(&self, input: &[u16], out: &mut [u16]) {
        for (i, c) in self.curves.iter().enumerate() {
            let idx = (input[i] as usize).min(self.n_elements - 1);
            out[i] = c[idx];
        }
    }
}

/// C: `IsDegenerated` (src/cmsopt.c). A curve with too many 0x0000 or 0xffff entries is not optimizable.
/// A table with exactly one of each is the linear case and is accepted.
pub fn is_degenerated(g: &ToneCurve) -> bool {
    let t = g.table16();
    let n = t.len();
    let mut zeros = 0usize;
    let mut poles = 0usize;
    for &v in t {
        if v == 0x0000 {
            zeros += 1;
        }
        if v == 0xffff {
            poles += 1;
        }
    }
    if zeros == 1 && poles == 1 {
        return false;
    }
    if zeros > n / 20 {
        return true;
    }
    if poles > n / 20 {
        return true;
    }
    false
}

/// C: `AllCurvesAreLinear` (src/cmsopt.c). `false` for a stage that is not a curve set.
// DIVERGENCE(opt-evaluators-basic): a curve set with fewer curves than its output channels is undefined in C
// (it reads past the array). Rust returns `false`, so the optimizer does not treat it as linear.
pub fn all_curves_are_linear(mpe: &Stage) -> bool {
    let curves = match mpe.curve_set() {
        Some(c) => c,
        None => return false,
    };
    let n = mpe.output_channels() as usize;
    for i in 0..n {
        match curves.get(i) {
            Some(c) => {
                if !c.is_linear() {
                    return false;
                }
            }
            None => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;

    fn tab(values: &[u16]) -> ToneCurve {
        ToneCurve::build_tabulated16(&Context::new(), values).unwrap()
    }

    #[test]
    fn identity_copies_first_channels_only() {
        let e = OptEval::Identity { n_channels: 2 };
        let mut out = [9u16; 4];
        e.eval16(&[1, 2, 3, 4], &mut out);
        assert_eq!(out, [1, 2, 9, 9]);
        assert!(e.box_clone().is_some());
    }

    #[test]
    fn clut_eval_matches_interp() {
        let ctx = Context::new();
        let params = InterpParams::new(&ctx, &[2, 2], 2, 1, 0).unwrap();
        let table: Arc<[u16]> = Arc::from(alloc::vec![0u16, 100, 200, 65535]);
        let e = OptEval::Clut(Lerp16Table { params: params.clone(), table: table.clone() });
        let mut want = [0u16; 1];
        params.eval16(&table, &[0x8000, 0x4000], &mut want);
        let mut got = [0u16; 1];
        e.eval16(&[0x8000, 0x4000], &mut got);
        assert_eq!(got, want);
    }

    #[test]
    fn prelin_identity_curves_is_plain_clut() {
        let ctx = Context::new();
        let params = InterpParams::new(&ctx, &[3], 1, 1, 0).unwrap();
        let table: Arc<[u16]> = Arc::from(alloc::vec![0u16, 30000, 65535]);
        let clut = Lerp16Table { params: params.clone(), table: table.clone() };
        let p = Prelin16::alloc(clut.clone(), 1, None, 1, None).unwrap();
        for v in [0u16, 1, 0x4000, 0x8000, 0xfffe, 0xffff] {
            let mut want = [0u16; 1];
            clut.eval16(&[v], &mut want);
            let mut got = [0u16; 1];
            p.eval16(&[v], &mut got);
            assert_eq!(got, want, "input {v:#x}");
        }
    }

    #[test]
    fn prelin_rejects_bad_shapes() {
        let ctx = Context::new();
        let params = InterpParams::new(&ctx, &[2], 1, 1, 0).unwrap();
        let clut = Lerp16Table { params, table: Arc::from(alloc::vec![0u16, 1]) };
        let c = tab(&[0, 65535]);
        assert!(Prelin16::alloc(clut.clone(), 2, None, 1, None).is_err());
        let one = [c.clone()];
        assert!(Prelin16::alloc(clut.clone(), 1, Some(&[][..]), 1, None).is_err());
        assert!(Prelin16::alloc(clut.clone(), 1, Some(&one[..]), 2, None).is_err());
        assert!(Prelin16::alloc(clut, 1, Some(&one[..]), 1, None).is_ok());
    }

    #[test]
    fn curves8_uses_high_byte_and_widened_table() {
        let c = tab(&[0, 1000, 65535]);
        let d = Curves16Data::alloc(1, 256, core::slice::from_ref(&c)).unwrap();
        for x in 0..256u32 {
            let mut out = [0u16; 1];
            d.eval8(&[((x << 8) | 0x7f) as u16], &mut out);
            assert_eq!(out[0], c.eval16(from_8_to_16(x as u8)), "x={x}");
        }
    }

    #[test]
    fn curves16_indexes_whole_range() {
        let c = tab(&[0, 1000, 65535]);
        let d = Curves16Data::alloc(1, 65536, core::slice::from_ref(&c)).unwrap();
        for v in [0u16, 1, 0x1234, 0xffff] {
            let mut out = [0u16; 1];
            d.eval16(&[v], &mut out);
            assert_eq!(out[0], c.eval16(v));
        }
        assert!(Curves16Data::alloc(2, 256, core::slice::from_ref(&c)).is_err());
    }

    #[test]
    fn degenerated_boundaries() {
        // One zero and one pole is the linear case.
        assert!(!is_degenerated(&tab(&[0, 5, 0xffff])));
        // Two zeros in 40 entries: 2 > 40/20 is false.
        let mut t = alloc::vec![7u16; 40];
        t[0] = 0;
        t[1] = 0;
        assert!(!is_degenerated(&tab(&t)));
        // Three zeros in 40 entries: 3 > 2.
        t[2] = 0;
        assert!(is_degenerated(&tab(&t)));
        // Pole-heavy table.
        assert!(is_degenerated(&tab(&[0xffff, 0xffff, 1])));
        // Single zero in a short table: 1 > 19/20 == 0.
        assert!(is_degenerated(&tab(&[0, 9, 8, 7, 6, 5, 4, 3, 2, 1, 1, 2, 3, 4, 5, 6, 7, 8, 9])));
    }

    #[test]
    fn all_linear_on_stages() {
        let ctx = Context::new();
        let lin = ToneCurve::build_gamma(&ctx, 1.0).unwrap();
        let g22 = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
        let cs = [lin.clone(), lin.clone(), lin.clone()];
        let s = Stage::alloc_tone_curves(&ctx, 3, Some(&cs[..])).unwrap();
        assert!(all_curves_are_linear(&s));
        let cs = [lin.clone(), g22, lin];
        let s = Stage::alloc_tone_curves(&ctx, 3, Some(&cs[..])).unwrap();
        assert!(!all_curves_are_linear(&s));
        assert!(!all_curves_are_linear(&Stage::alloc_identity(3).unwrap()));
    }
}
