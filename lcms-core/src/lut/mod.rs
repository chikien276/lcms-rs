//! Stages and pipelines (PLAN 3.7). C: cmslut.c. Units: lut-core-stages (stage), lut-stage-clut (clut),
//! lut-stage-eval-pcs (eval), lut-pipeline (pipeline), lut-reverse-eval (reverse).
use crate::gamma::ToneCurve;
use crate::intrp::InterpParams;
use crate::named::NamedColorList;
use crate::sig::StageSig;
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::any::Any;

pub mod clut;
pub mod eval;
pub mod pipeline;
pub mod reverse;
pub mod stage;

#[derive(Clone)]
pub enum ClutTable {
    U16(Arc<[u16]>),
    F32(Arc<[f32]>),
}

#[derive(Clone)]
pub struct ClutData {
    pub table: ClutTable,
    pub params: InterpParams,
    pub n_entries: u32,
}

pub enum StageData {
    Identity,
    Curves(Vec<ToneCurve>),
    /// rows*cols row-major
    Matrix {
        coeffs: Vec<f64>,
        offset: Option<Vec<f64>>,
    },
    Clut(ClutData),
    Lab2Xyz,
    Xyz2Lab,
    ClipNegatives,
    NamedColor {
        list: Arc<NamedColorList>,
        use_pcs: bool,
    },
    Custom(Box<dyn StageImpl>),
}

pub struct Stage {
    pub ty: StageSig,
    pub implements: StageSig,
    pub n_in: u32,
    pub n_out: u32,
    pub data: StageData,
}

pub trait StageImpl: Send + Sync {
    fn eval(&self, input: &[f32], out: &mut [f32]);
    fn box_clone(&self) -> Box<dyn StageImpl>;
    fn as_any(&self) -> &dyn Any;
}

pub trait OptimizedEval16: Send + Sync {
    fn eval16(&self, input: &[u16], out: &mut [u16]);
    /// `None` == C `DupDataFn` NULL: the evaluator is dropped when the pipeline is duplicated.
    fn box_clone(&self) -> Option<Box<dyn OptimizedEval16>>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageLoc {
    Begin,
    End,
}

/// `cmsSAMPLER16`: return false to abort (C returned 0).
pub type Sampler16<'a> = dyn FnMut(&[u16], &mut [u16]) -> bool + 'a;
/// `cmsSAMPLERFLOAT`
pub type SamplerF32<'a> = dyn FnMut(&[f32], &mut [f32]) -> bool + 'a;

pub struct Pipeline {
    pub(crate) stages: Vec<Stage>,
    pub(crate) n_in: u32,
    pub(crate) n_out: u32,
    /// `None` => evaluate stages (`_LUTeval16`)
    pub(crate) eval16: Option<Box<dyn OptimizedEval16>>,
    pub(crate) save_as_8bits: bool,
}
