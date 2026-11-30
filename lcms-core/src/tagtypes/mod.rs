//! Tag types and tag registry (PLAN 3.8). C: cmstypes.c. Trait/enum shells here; handlers in submodules.
use crate::context::Context;
use crate::error::Result;
use crate::gamma::ToneCurve;
use crate::io::IoHandler;
use crate::lut::Pipeline;
use crate::named::{Dict, Mlu, NamedColorList, Seq};
use crate::sig::*;
use crate::types::*;
use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::any::Any;

pub mod common;
pub mod curves;
pub mod dict;
pub mod dict_elems;
pub mod lut16;
pub mod lut_common;
pub mod lutv4;
pub mod misc;
pub mod mluc;
pub mod mpe;
pub mod mpe_curves;
pub mod mpe_mc;
pub mod named;
pub mod pseq;
pub mod registry;
pub mod scalars;
pub mod scalars2;
pub mod tags;
pub mod text;
pub mod vcgt;
pub mod video;

pub enum TagValue {
    Xyz(CieXyz),
    Chromaticity(CieXyYTriple),
    Curve(ToneCurve),
    Vcgt([ToneCurve; 3]),
    Mlu(Mlu),
    Lut(Pipeline),
    NamedColors(NamedColorList),
    ColorantOrder(Vec<u8>),
    ProfileSeq(Seq),
    IccData(IccData),
    Measurement(MeasurementConditions),
    ViewingConditions(ViewingConditions),
    Screening(Screening),
    UcrBg(UcrBg),
    /// See cmstypes-b for the exact meaning.
    CrdInfo(Mlu),
    Dict(Dict),
    DateTime(DateTime),
    Signature(u32),
    U8Array(Vec<u8>),
    U16Array(Vec<u16>),
    U32Array(Vec<u32>),
    U64Array(Vec<u64>),
    /// s15/u16 fixed arrays, chad
    F64Array(Vec<f64>),
    VideoSignal(VideoSignalType),
    Mhc2(Mhc2),
    Custom(Box<dyn Any + Send + Sync>),
}

pub struct HandlerCx<'a> {
    pub ctx: &'a Context,
    pub icc_version: u32,
}

pub trait TagTypeHandler: Send + Sync {
    fn signature(&self) -> TagTypeSig;
    /// Returns the decoded value and the number of items.
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)>;
    fn write(&self, cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, n_items: u32) -> Result<()>;
    /// Usually a clone.
    fn dup(&self, v: &TagValue, n_items: u32) -> Result<TagValue>;
}

#[derive(Clone)]
pub struct TagDescriptor {
    pub elem_count: u32,
    /// Plugins pass a `Vec` through `Cow::Owned`.
    pub supported_types: Cow<'static, [TagTypeSig]>,
    pub decide_type: Option<fn(icc_version: f64, v: &TagValue) -> TagTypeSig>,
}
