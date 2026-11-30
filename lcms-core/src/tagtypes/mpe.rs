//! MultiProcessElement (`mpet`) tag type: the dispatcher over the MPE element handlers.
//! C: `SupportedMPEtypes`, `ReadMPEElem`, `Type_MPE_Read`, `Type_MPE_Write`, `Type_MPE_Dup`, `Type_MPE_Free`,
//! `_cmsAllocMPETypePluginChunk` and `_cmsRegisterMultiProcessElementPlugin` (src/cmstypes.c, cmsplugin.c).
//! Unit: types-mpe-dispatch.
//!
//! The value of the `mpet` type is `TagValue::Lut(Pipeline)`. An element handler is a [`TagTypeHandler`] whose
//! value is `TagValue::Custom(Box<Stage>)` (the convention of `MpeCurveHandler`). A handler whose `read` returns
//! `TagValue::Custom(Box<MpeSkip>)` means "recognised, ignore the element" (C: `ReadPtr == NULL`, used by the
//! `BAcs` and `EAcs` rows).
//!
//! `Type_MPE_Free` is `Drop`; the plug-in chunk is folded into `Context` (see `Context::register`).
use crate::cms_err;
use crate::context::{Context, Plugin};
use crate::error::{signal_error, ErrorCode, Result};
use crate::io::codec::{read_u16, read_u32, write_alignment, write_u16, write_u32, TAG_BASE_SIZE};
use crate::io::IoHandler;
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::sig::{StageSig, TagTypeSig};
use crate::tagtypes::common::read_position_table;
use crate::tagtypes::mpe_curves::{generic_mpe_dup, MpeCurveHandler};
use crate::tagtypes::mpe_mc::{read_clut, read_matrix, write_clut, write_matrix};
use crate::tagtypes::registry::find_handler;
use crate::tagtypes::{HandlerCx, TagTypeHandler, TagValue};
use crate::types::MAX_CHANNELS;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;

/// Marker payload: the element is recognised but ignored (C: a handler row with `ReadPtr == NULL`).
pub struct MpeSkip;

fn stage_of(v: &TagValue) -> Result<&Stage> {
    match v {
        TagValue::Custom(b) => b.downcast_ref::<Stage>().ok_or_else(|| cms_err!(Range, "value is not a stage")),
        _ => Err(cms_err!(Range, "value is not a stage")),
    }
}

/// C: the `BAcs` and `EAcs` rows of `SupportedMPEtypes`: no callbacks, the element is skipped on read.
pub struct MpeIgnoredHandler(pub StageSig);

impl TagTypeHandler for MpeIgnoredHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig(self.0 .0)
    }
    fn read(&self, _cx: &HandlerCx, _io: &mut dyn IoHandler, _size: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Custom(Box::new(MpeSkip)), 0))
    }
    /// DIVERGENCE(types-mpe-dispatch): C calls a NULL `WritePtr` (crash); Rust returns `Err`.
    fn write(&self, _cx: &HandlerCx, _io: &mut dyn IoHandler, _v: &TagValue, _n: u32) -> Result<()> {
        Err(cms_err!(Internal, "MPE element type has no writer"))
    }
    fn dup(&self, v: &TagValue, _n: u32) -> Result<TagValue> {
        let _ = v;
        Err(cms_err!(Internal, "MPE element type has no dup"))
    }
}

/// C: the `matf` row (`MPEmatrix`).
pub struct MpeMatrixHandler;

impl TagTypeHandler for MpeMatrixHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig(StageSig::MATRIX.0)
    }
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Custom(Box::new(read_matrix(io, size_of_tag)?)), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n: u32) -> Result<()> {
        write_matrix(io, stage_of(v)?)
    }
    fn dup(&self, v: &TagValue, _n: u32) -> Result<TagValue> {
        Ok(TagValue::Custom(Box::new(generic_mpe_dup(stage_of(v)?))))
    }
}

/// C: the `clut` row (`MPEclut`).
pub struct MpeClutHandler;

impl TagTypeHandler for MpeClutHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig(StageSig::C_LUT.0)
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Custom(Box::new(read_clut(cx.ctx, io, size_of_tag)?)), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n: u32) -> Result<()> {
        write_clut(io, stage_of(v)?)
    }
    fn dup(&self, v: &TagValue, _n: u32) -> Result<TagValue> {
        Ok(TagValue::Custom(Box::new(generic_mpe_dup(stage_of(v)?))))
    }
}

/// C: `SupportedMPEtypes`, in C order.
pub static SUPPORTED_MPE_TYPES: &[&dyn TagTypeHandler] = &[
    &MpeIgnoredHandler(StageSig::B_ACS),
    &MpeIgnoredHandler(StageSig::E_ACS),
    &MpeCurveHandler,
    &MpeMatrixHandler,
    &MpeClutHandler,
];

/// C: `GetHandler(sig, MPETypePluginChunk->TagTypes, SupportedMPEtypes)`: plug-ins first, newest first.
pub fn get_mpe_handler(ctx: &Context, sig: StageSig) -> Option<&dyn TagTypeHandler> {
    find_handler(ctx.mpe_type_plugins(), SUPPORTED_MPE_TYPES, TagTypeSig(sig.0))
}

/// C: `_cmsRegisterMultiProcessElementPlugin` with a non-NULL plug-in (and `_cmsAllocMPETypePluginChunk`, folded
/// into `Context`). The handler is prepended. The NULL form is `Context::unregister_plugins`.
pub fn register_mpe_type(ctx: &mut Context, h: Arc<dyn TagTypeHandler>) -> Result<()> {
    ctx.register(Plugin::MultiProcessElement(h))
}

fn sig_to_string(v: u32) -> String {
    v.to_be_bytes().iter().map(|&b| b as char).collect()
}

/// C: `ReadMPEElem`. Reads the element signature and the reserved word, dispatches and appends the stage.
fn read_mpe_elem(
    cx: &HandlerCx,
    io: &mut dyn IoHandler,
    lut: &mut Pipeline,
    size_of_tag: u32,
) -> Result<()> {
    let sig = StageSig(read_u32(io)?);
    let _reserved = read_u32(io)?;
    let h = match get_mpe_handler(cx.ctx, sig) {
        Some(h) => h,
        None => {
            return Err(signal_error(
                cx.ctx,
                ErrorCode::UnknownExtension,
                &alloc::format!("Unknown MPE type '{}' found.", sig_to_string(sig.0)),
            ))
        }
    };
    let (v, _n_items) = h.read(cx, io, size_of_tag)?;
    if let TagValue::Custom(b) = &v {
        if b.is::<MpeSkip>() {
            return Ok(());
        }
    }
    let stage = match v {
        TagValue::Custom(b) => *b.downcast::<Stage>().map_err(|_| cms_err!(Range, "MPE handler did not return a stage"))?,
        _ => return Err(cms_err!(Range, "MPE handler did not return a stage")),
    };
    lut.insert_stage(StageLoc::End, stage)
}

/// C: `Type_MPE_Read`. `io` is just after the 8-byte tag base.
pub fn read_mpe(cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
    let base_offset = io.tell().wrapping_sub(TAG_BASE_SIZE as u32);
    let in_ch = read_u16(io)? as u32;
    let out_ch = read_u16(io)? as u32;
    if in_ch == 0 || in_ch >= MAX_CHANNELS as u32 || out_ch == 0 || out_ch >= MAX_CHANNELS as u32 {
        return Err(cms_err!(Range, "MPE with {} input and {} output channels", in_ch, out_ch));
    }
    let mut lut = Pipeline::new(in_ch, out_ch)?;
    let count = read_u32(io)?;
    if count > 50 {
        return Err(cms_err!(Range, "MPE with {} elements", count));
    }
    read_position_table(io, count, base_offset, |io, _n, _size| read_mpe_elem(cx, io, &mut lut, size_of_tag))?;
    if lut.input_channels() != in_ch || lut.output_channels() != out_ch {
        return Err(cms_err!(Range, "MPE channel count does not match its elements"));
    }
    Ok((TagValue::Lut(lut), 1))
}

/// C: `Type_MPE_Write`. Writes a zero directory, each element (aligned to 4 bytes), then patches the directory
/// and restores the position.
pub fn write_mpe(cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
    let lut = match v {
        TagValue::Lut(l) => l,
        _ => return Err(cms_err!(Range, "value is not a pipeline")),
    };
    let base_offset = io.tell().wrapping_sub(TAG_BASE_SIZE as u32);
    let elem_count = lut.stage_count();
    let mut offsets = vec![0u32; elem_count as usize];
    let mut sizes = vec![0u32; elem_count as usize];

    write_u16(io, lut.input_channels() as u16)?;
    write_u16(io, lut.output_channels() as u16)?;
    // C: `(cmsUInt16Number) ElemCount` widened to u32.
    write_u32(io, elem_count as u16 as u32)?;

    let directory_pos = io.tell();
    for _ in 0..elem_count {
        write_u32(io, 0)?;
        write_u32(io, 0)?;
    }

    for (i, elem) in lut.stages().iter().enumerate() {
        offsets[i] = io.tell().wrapping_sub(base_offset);
        let sig = elem.ty;
        let h = match get_mpe_handler(cx.ctx, sig) {
            Some(h) => h,
            None => {
                return Err(signal_error(
                    cx.ctx,
                    ErrorCode::UnknownExtension,
                    &alloc::format!("Found unknown MPE type '{}'", sig_to_string(sig.0)),
                ))
            }
        };
        let before = io.tell();
        write_u32(io, sig.0)?;
        write_u32(io, 0)?;
        let val = TagValue::Custom(Box::new(elem.clone()));
        h.write(cx, io, &val, 1)?;
        write_alignment(io)?;
        sizes[i] = io.tell().wrapping_sub(before);
    }

    let current = io.tell();
    io.seek(directory_pos)?;
    for i in 0..elem_count as usize {
        write_u32(io, offsets[i])?;
        write_u32(io, sizes[i])?;
    }
    io.seek(current)
}

/// C: `Type_MPE_Dup` (`cmsPipelineDup`).
pub fn dup_mpe(v: &TagValue) -> Result<TagValue> {
    match v {
        TagValue::Lut(l) => Ok(TagValue::Lut(l.dup()?)),
        _ => Err(cms_err!(Range, "value is not a pipeline")),
    }
}

/// C: the `MPE` row of `SupportedTagTypes` (`cmsSigMultiProcessElementType`).
pub struct MpeHandler;

impl TagTypeHandler for MpeHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::MULTI_PROCESS_ELEMENT
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        read_mpe(cx, io, size_of_tag)
    }
    fn write(&self, cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, n_items: u32) -> Result<()> {
        write_mpe(cx, io, v, n_items)
    }
    fn dup(&self, v: &TagValue, _n: u32) -> Result<TagValue> {
        dup_mpe(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    #[test]
    fn table_order() {
        let sigs: Vec<u32> = SUPPORTED_MPE_TYPES.iter().map(|h| h.signature().0).collect();
        assert_eq!(sigs, [0x62414353, 0x65414353, 0x63767374, 0x6D617466, 0x636C7574]);
    }

    fn rt(ctx: &Context, lut: Pipeline) -> Vec<u8> {
        let cx = HandlerCx { ctx, icc_version: 0x04200000 };
        let mut io = MemIo::open_write(1 << 16).unwrap();
        io.seek(8).unwrap();
        write_mpe(&cx, &mut io, &TagValue::Lut(lut), 1).unwrap();
        let n = io.tell() as usize;
        io.data()[..n].to_vec()
    }

    #[test]
    fn matrix_round_trip() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: 0x04200000 };
        let mut lut = Pipeline::new(2, 3).unwrap();
        let m = Stage::alloc_matrix(3, 2, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0], None).unwrap();
        lut.insert_stage(StageLoc::End, m).unwrap();
        let bytes = rt(&ctx, lut);
        let mut rd = MemIo::open_read(&bytes).unwrap();
        rd.seek(8).unwrap();
        let (v, n) = read_mpe(&cx, &mut rd, bytes.len() as u32).unwrap();
        assert_eq!(n, 1);
        let TagValue::Lut(l) = v else { panic!() };
        assert_eq!((l.input_channels(), l.output_channels(), l.stage_count()), (2, 3, 1));
        assert_eq!(rt(&ctx, l), bytes);
    }

    #[test]
    fn rejects_bad_headers() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: 0 };
        for hdr in [[0u8, 0, 0, 1], [0, 1, 0, 16]] {
            let mut b = vec![0u8; 8];
            b.extend_from_slice(&hdr);
            b.extend_from_slice(&[0, 0, 0, 1]);
            let mut rd = MemIo::open_read(&b).unwrap();
            rd.seek(8).unwrap();
            assert!(read_mpe(&cx, &mut rd, b.len() as u32).is_err());
        }
        // 51 elements
        let b = [0u8; 8].iter().copied().chain([0, 1, 0, 1, 0, 0, 0, 51]).collect::<Vec<_>>();
        let mut rd = MemIo::open_read(&b).unwrap();
        rd.seek(8).unwrap();
        assert!(read_mpe(&cx, &mut rd, b.len() as u32).is_err());
    }

    #[test]
    fn unknown_element_fails_and_ignored_skipped() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: 0 };
        for (sig, ok) in [(*b"zzzz", false), (*b"bACS", true)] {
            let mut b = vec![0u8; 8];
            b.extend_from_slice(&[0, 1, 0, 1, 0, 0, 0, 1]); // 1->1, one element
            b.extend_from_slice(&[0, 0, 0, 24, 0, 0, 0, 8]); // offset 24 (rel. to base 0), size 8
            b.extend_from_slice(&sig);
            b.extend_from_slice(&[0, 0, 0, 0]);
            let mut rd = MemIo::open_read(&b).unwrap();
            rd.seek(8).unwrap();
            let r = read_mpe(&cx, &mut rd, b.len() as u32);
            // a skipped element leaves the pipeline empty: channel counts still match the header
            assert_eq!(r.is_ok(), ok);
        }
    }

    #[test]
    fn dup_is_independent() {
        let mut lut = Pipeline::new(1, 1).unwrap();
        lut.insert_stage(StageLoc::End, Stage::alloc_matrix(1, 1, &[2.0], None).unwrap()).unwrap();
        let v = TagValue::Lut(lut);
        let d = dup_mpe(&v).unwrap();
        let TagValue::Lut(l) = d else { panic!() };
        assert_eq!(l.stage_count(), 1);
    }
}
