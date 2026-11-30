//! `Pipeline` operations. C: cmsPipelineAlloc/Insert/Unlink/Cat/Eval/CheckAndRetrieveStages (src/cmslut.c).
//! Unit: lut-pipeline. The C linked list of stages is a `Vec<Stage>`; `Eval16Fn`/`Data`/`DupDataFn` become
//! `Option<Box<dyn OptimizedEval16>>`. Context IDs are gone (PLAN D11) and `cmsPipelineFree` is `Drop`.
use super::clut::{evaluate_clut_float, evaluate_clut_float_in16};
use super::eval::{evaluate_curves, evaluate_lab2xyz, evaluate_matrix, evaluate_xyz2lab};
use super::stage::{check_and_retrieve_stages, clipper, evaluate_identity};
use super::{ClutTable, OptimizedEval16, Pipeline, Stage, StageData, StageLoc};
use crate::cms_err;
use crate::error::Result;
use crate::fixed::{from_16_to_float, from_float_to_16};
use crate::sig::StageSig;
use crate::types::{MAX_CHANNELS, MAX_STAGE_CHANNELS};
use alloc::boxed::Box;
use alloc::vec::Vec;

/// Runs one stage's `EvalPtr`. `input` and `out` never alias.
fn eval_stage(mpe: &Stage, input: &[f32], out: &mut [f32]) {
    match &mpe.data {
        StageData::Identity => evaluate_identity(mpe.n_in as usize, input, out),
        StageData::Curves(_) => evaluate_curves(input, out, mpe),
        StageData::Matrix { .. } => evaluate_matrix(input, out, mpe),
        StageData::Clut(c) => match c.table {
            ClutTable::U16(_) => evaluate_clut_float_in16(input, out, mpe),
            ClutTable::F32(_) => evaluate_clut_float(input, out, mpe),
        },
        StageData::Lab2Xyz => evaluate_lab2xyz(input, out, mpe),
        StageData::Xyz2Lab => evaluate_xyz2lab(input, out, mpe),
        StageData::ClipNegatives => clipper(mpe.n_in as usize, input, out),
        // The range error that C signals is dropped here; outputs are already zeroed by the evaluator.
        StageData::NamedColor { .. } => {
            let _ = mpe.eval_named_color(input, out);
        }
        StageData::Custom(imp) => imp.eval(input, out),
    }
}

/// Ping-pong evaluation of all stages. Returns which buffer holds the result.
fn run_stages(stages: &[Stage], st: &mut [[f32; MAX_STAGE_CHANNELS]; 2]) -> usize {
    let mut phase = 0usize;
    for mpe in stages {
        let (a, b) = st.split_at_mut(1);
        if phase == 0 {
            eval_stage(mpe, &a[0], &mut b[0]);
        } else {
            eval_stage(mpe, &b[0], &mut a[0]);
        }
        phase ^= 1;
    }
    phase
}

impl Pipeline {
    /// C: `BlessLUT` (static). Recomputes the channel counts from the first and last stage and checks the
    /// chain. On a mismatch the counts are already stored and the stages stay, as in C. An empty pipeline
    /// keeps its counts.
    fn bless(&mut self) -> bool {
        let (first, last) = match (self.stages.first(), self.stages.last()) {
            (Some(f), Some(l)) => (f, l),
            _ => return true,
        };
        self.n_in = first.n_in;
        self.n_out = last.n_out;
        self.stages.windows(2).all(|w| w[1].n_in == w[0].n_out)
    }

    /// C: `cmsPipelineAlloc`. Zero channels are allowed (placeholder); 16 or more is rejected.
    pub fn new(n_in: u32, n_out: u32) -> Result<Self> {
        if n_in as usize >= MAX_CHANNELS || n_out as usize >= MAX_CHANNELS {
            return Err(cms_err!(Range, "pipeline channel count {}/{} out of range", n_in, n_out));
        }
        Ok(Pipeline { stages: Vec::new(), n_in, n_out, eval16: None, save_as_8bits: false })
    }

    /// C: `cmsPipelineInsertStage`. The stage is inserted even when the chain turns out to be
    /// inconsistent (C semantics: the channel counts are updated and `Err` is returned). The gamut-check
    /// pipeline of cmsgmt relies on this.
    pub fn insert_stage(&mut self, at: StageLoc, s: Stage) -> Result<()> {
        match at {
            StageLoc::Begin => self.stages.insert(0, s),
            StageLoc::End => self.stages.push(s),
        }
        if self.bless() {
            Ok(())
        } else {
            Err(cms_err!(Internal, "pipeline stage channel mismatch"))
        }
    }

    /// C: `cmsPipelineUnlinkStage`. `None` for an empty pipeline. The bless result is ignored.
    pub fn unlink_stage(&mut self, at: StageLoc) -> Option<Stage> {
        if self.stages.is_empty() {
            return None;
        }
        let s = match at {
            StageLoc::Begin => self.stages.remove(0),
            StageLoc::End => self.stages.pop()?,
        };
        self.bless();
        Some(s)
    }

    /// C: `cmsPipelineCat`. Appends a copy of each stage of `other`. On a failing insert the earlier
    /// stages (and the failing one) stay in `self`, as in C.
    pub fn cat(&mut self, other: &Pipeline) -> Result<()> {
        if self.stages.is_empty() && other.stages.is_empty() {
            self.n_in = other.n_in;
            self.n_out = other.n_out;
        }
        for mpe in &other.stages {
            self.insert_stage(StageLoc::End, mpe.clone())?;
        }
        if self.bless() {
            Ok(())
        } else {
            Err(cms_err!(Internal, "pipeline stage channel mismatch"))
        }
    }

    /// C: `cmsPipelineDup`. An optimized evaluator whose `box_clone` returns `None` (C `DupDataFn` NULL)
    /// is dropped and the copy evaluates its stages.
    pub fn dup(&self) -> Result<Pipeline> {
        let mut n = Pipeline::new(self.n_in, self.n_out)?;
        n.stages = self.stages.clone();
        n.eval16 = self.eval16.as_ref().and_then(|e| e.box_clone());
        n.save_as_8bits = self.save_as_8bits;
        if n.bless() {
            Ok(n)
        } else {
            Err(cms_err!(Internal, "pipeline stage channel mismatch"))
        }
    }

    /// C: `cmsPipelineInputChannels`
    pub fn input_channels(&self) -> u32 {
        self.n_in
    }
    /// C: `cmsPipelineOutputChannels`
    pub fn output_channels(&self) -> u32 {
        self.n_out
    }
    /// C: `cmsPipelineStageCount`
    pub fn stage_count(&self) -> u32 {
        self.stages.len() as u32
    }
    /// C: `cmsPipelineGetPtrToFirstStage`
    pub fn first_stage(&self) -> Option<&Stage> {
        self.stages.first()
    }
    /// C: `cmsPipelineGetPtrToLastStage`
    pub fn last_stage(&self) -> Option<&Stage> {
        self.stages.last()
    }
    /// C: `cmsPipelineSetSaveAs8bitsFlag`. Returns the previous value.
    pub fn set_save_as_8bits(&mut self, on: bool) -> bool {
        core::mem::replace(&mut self.save_as_8bits, on)
    }
    /// The `SaveAs8Bits` flag.
    pub fn save_as_8bits(&self) -> bool {
        self.save_as_8bits
    }

    /// C: `_LUTeval16` (default evaluator): 16 bits to float, ping-pong through the stages, back to 16 bits.
    fn default_eval16(&self, i: &[u16], o: &mut [u16]) {
        let mut st = [[0f32; MAX_STAGE_CHANNELS]; 2];
        from_16_to_float(i, &mut st[0], self.n_in as usize);
        let ph = run_stages(&self.stages, &mut st);
        from_float_to_16(&st[ph], o, self.n_out as usize);
    }

    /// C: `cmsPipelineEval16`. Uses the optimized evaluator when one is installed.
    pub fn eval16(&self, i: &[u16], o: &mut [u16]) {
        match &self.eval16 {
            Some(e) => e.eval16(i, o),
            None => self.default_eval16(i, o),
        }
    }

    /// C: `cmsPipelineEvalFloat` (`_LUTevalFloat`). Always the stage evaluator, even for an optimized pipeline.
    pub fn eval_f32(&self, i: &[f32], o: &mut [f32]) {
        let mut st = [[0f32; MAX_STAGE_CHANNELS]; 2];
        let n_in = self.n_in as usize;
        st[0][..n_in].copy_from_slice(&i[..n_in]);
        let ph = run_stages(&self.stages, &mut st);
        let n_out = self.n_out as usize;
        o[..n_out].copy_from_slice(&st[ph][..n_out]);
    }

    pub fn stages(&self) -> &[Stage] {
        &self.stages
    }
    pub fn stages_mut(&mut self) -> &mut Vec<Stage> {
        &mut self.stages
    }
    /// C: `cmsPipelineCheckAndRetreiveStages`. Returns stage indices.
    pub fn check_and_retrieve(&self, sigs: &[StageSig]) -> Option<Vec<usize>> {
        check_and_retrieve_stages(&self.stages, sigs)
    }
    /// Installs an optimized 16-bit evaluator (`_cmsPipelineSetOptimizationParameters`).
    pub fn set_optimized(&mut self, e: Box<dyn OptimizedEval16>) {
        self.eval16 = Some(e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alloc_limits() {
        assert!(Pipeline::new(0, 0).is_ok());
        assert!(Pipeline::new(15, 15).is_ok());
        assert!(Pipeline::new(16, 3).is_err());
        assert!(Pipeline::new(3, 16).is_err());
    }

    #[test]
    fn insert_mismatch_keeps_stage() {
        let mut p = Pipeline::new(3, 3).unwrap();
        p.insert_stage(StageLoc::End, Stage::alloc_identity(3).unwrap()).unwrap();
        assert!(p.insert_stage(StageLoc::End, Stage::alloc_identity(4).unwrap()).is_err());
        assert_eq!(p.stage_count(), 2);
        assert_eq!(p.output_channels(), 4);
    }

    #[test]
    fn empty_roundtrip_identity() {
        let p = Pipeline::new(1, 1).unwrap();
        let mut o = [0u16];
        for v in 0..=65535u16 {
            p.eval16(&[v], &mut o);
            assert_eq!(o[0], v);
        }
    }

    #[test]
    fn unlink_and_flag() {
        let mut p = Pipeline::new(3, 3).unwrap();
        assert!(p.unlink_stage(StageLoc::End).is_none());
        p.insert_stage(StageLoc::End, Stage::alloc_identity(3).unwrap()).unwrap();
        assert!(!p.set_save_as_8bits(true));
        assert!(p.set_save_as_8bits(false));
        assert!(p.unlink_stage(StageLoc::Begin).is_some());
        assert_eq!(p.stage_count(), 0);
    }

    struct Const(u16, bool);
    impl OptimizedEval16 for Const {
        fn eval16(&self, _i: &[u16], o: &mut [u16]) {
            o[0] = self.0;
        }
        fn box_clone(&self) -> Option<Box<dyn OptimizedEval16>> {
            if self.1 {
                Some(Box::new(Const(self.0, self.1)))
            } else {
                None
            }
        }
    }

    #[test]
    fn optimized_eval_and_dup() {
        let mut p = Pipeline::new(1, 1).unwrap();
        p.set_optimized(Box::new(Const(7, false)));
        let mut o = [0u16];
        p.eval16(&[100], &mut o);
        assert_eq!(o[0], 7);
        let mut f = [0f32];
        p.eval_f32(&[0.5], &mut f);
        assert_eq!(f[0], 0.5);
        p.dup().unwrap().eval16(&[100], &mut o);
        assert_eq!(o[0], 100);
        p.set_optimized(Box::new(Const(9, true)));
        p.dup().unwrap().eval16(&[100], &mut o);
        assert_eq!(o[0], 9);
    }
}
