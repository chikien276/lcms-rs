//! Transforms (PLAN 3.9). C: cmsxform.c. Units: xform-ctx-state (state), xform-runners (run),
//! xform-create-helpers / xform-create (create).
use crate::context::{Context, SchedulerEntry};
use crate::format::{Formatter, PixelFormat, Stride};
use crate::lut::Pipeline;
use crate::named::{NamedColorList, Seq};
use crate::sig::ColorSpaceSig;
use crate::types::{CieXyz, MAX_CHANNELS};
use alloc::boxed::Box;

pub mod create;
pub mod create_helpers;
pub mod run;
pub mod sched;
pub mod state;

/// Work slice handed by a [`Scheduler`] to its kernel closure (byte offsets into the buffers).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorkSlice {
    pub in_offset: usize,
    pub out_offset: usize,
    pub pixels_per_line: u32,
    pub lines: u32,
    pub stride: Stride,
}

pub enum Kernel {
    Builtin(fn(&Transform, &[u8], &mut [u8], u32, u32, &Stride)),
    Plugin(Box<dyn TransformKernel>),
}

pub trait TransformKernel: Send + Sync {
    fn run(&self, x: &Transform, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride);
    fn run_in_place(&self, x: &Transform, buf: &mut [u8], ppl: u32, lines: u32, stride: &Stride) {
        let tmp = buf.to_vec();
        self.run(x, &tmp, buf, ppl, lines, stride)
    }
}

pub struct Transform {
    pub(crate) ctx: Context,
    pub(crate) in_fmt: PixelFormat,
    pub(crate) out_fmt: PixelFormat,
    pub(crate) flags: u32,
    pub(crate) lut: Option<Pipeline>,
    pub(crate) gamut_check: Option<Pipeline>,
    pub(crate) from_input: Option<Formatter>,
    pub(crate) to_output: Option<Formatter>,
    pub(crate) kernel: Kernel,
    /// Seed only; per-call copy.
    pub(crate) cache_in: [u16; MAX_CHANNELS],
    pub(crate) cache_out: [u16; MAX_CHANNELS],
    pub(crate) entry_cs: ColorSpaceSig,
    pub(crate) exit_cs: ColorSpaceSig,
    pub(crate) entry_wp: CieXyz,
    pub(crate) exit_wp: CieXyz,
    pub(crate) sequence: Option<Seq>,
    pub(crate) input_colorants: Option<NamedColorList>,
    pub(crate) output_colorants: Option<NamedColorList>,
    pub(crate) rendering_intent: u32,
    pub(crate) adaptation_state: f64,
    pub(crate) worker: Option<SchedulerEntry>,
    /// C: `UserData` / `FreeUserData` (`_cmsSetTransformUserData`). `Drop` replaces the free callback.
    pub(crate) user_data: Option<Box<dyn core::any::Any + Send + Sync>>,
}

pub trait TransformFactory: Send + Sync {
    fn make(
        &self,
        ctx: &Context,
        lut: &mut Option<Pipeline>,
        in_fmt: &mut PixelFormat,
        out_fmt: &mut PixelFormat,
        flags: &mut u32,
    ) -> Option<Box<dyn TransformKernel>>;
}

pub trait Scheduler: Send + Sync {
    fn run(
        &self,
        x: &Transform,
        input: &[u8],
        out: &mut [u8],
        ppl: u32,
        lines: u32,
        stride: &Stride,
        kernel: &(dyn Fn(&WorkSlice, &[u8], &mut [u8]) + Sync),
    );
}
