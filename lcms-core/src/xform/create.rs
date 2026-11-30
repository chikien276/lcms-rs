//! Transform constructors. C: cmsCreateTransformTHR, cmsCreateMultiprofileTransformTHR,
//! cmsCreateExtendedTransform, cmsCreateProofingTransformTHR.
use super::Transform;
use crate::context::Context;
use crate::error::Result;
use crate::format::PixelFormat;
use crate::profile::Profile;

impl Transform {
    /// C: `cmsCreateTransformTHR`
    pub fn new(
        ctx: &Context,
        input: &Profile,
        in_fmt: PixelFormat,
        output: Option<&Profile>,
        out_fmt: PixelFormat,
        intent: u32,
        flags: u32,
    ) -> Result<Self> {
        todo!("STUB(xform-create)")
    }
    /// C: `cmsCreateMultiprofileTransformTHR`
    pub fn new_multiprofile(
        ctx: &Context,
        ps: &[&Profile],
        in_fmt: PixelFormat,
        out_fmt: PixelFormat,
        intent: u32,
        flags: u32,
    ) -> Result<Self> {
        todo!("STUB(xform-create)")
    }
    /// C: `cmsCreateExtendedTransform`
    pub fn new_extended(
        ctx: &Context,
        ps: &[&Profile],
        bpc: &[bool],
        intents: &[u32],
        adapt: &[f64],
        gamut: Option<&Profile>,
        gamut_pcs_pos: u32,
        in_fmt: PixelFormat,
        out_fmt: PixelFormat,
        flags: u32,
    ) -> Result<Self> {
        todo!("STUB(xform-create)")
    }
    /// C: `cmsCreateProofingTransformTHR` (the plan elided the argument list; derived from the C prototype).
    pub fn new_proofing(
        ctx: &Context,
        input: &Profile,
        in_fmt: PixelFormat,
        output: &Profile,
        out_fmt: PixelFormat,
        proofing: &Profile,
        intent: u32,
        proofing_intent: u32,
        flags: u32,
    ) -> Result<Self> {
        todo!("STUB(xform-create)")
    }
    /// C: `cmsChangeBuffersFormat`
    pub fn change_buffers_format(&mut self, in_fmt: PixelFormat, out_fmt: PixelFormat) -> Result<()> {
        super::create_helpers::change_buffers_format(self, in_fmt, out_fmt)
    }
}
