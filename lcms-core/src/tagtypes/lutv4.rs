//! Building blocks shared by the `mAB ` (LutAtoB) and `mBA ` (LutBtoA) tag types. C: `ReadCLUT`,
//! `ReadEmbeddedCurve`, `ReadSetOfCurves`, `WriteSetOfCurves` and `WriteCLUT` (src/cmstypes.c).
//! Unit: types-lut-v4-parts.
//!
//! C passes the type handler `self` only for its `ContextID`; here the [`Context`] is passed directly.
use super::lut_common::{read_matrix, write_matrix};
use super::{HandlerCx, TagTypeHandler, TagValue};
use crate::lut::{Pipeline, StageLoc};
use crate::sig::StageSig;
use super::curves::{read_curve, read_parametric_curve, write_curve, write_parametric_curve};
use crate::cms_err;
use crate::context::Context;
use crate::error::{signal_error, ErrorCode, Result};
use crate::fixed::{from_16_to_8, from_8_to_16};
use crate::gamma::{CurveSegment, ToneCurve};
use crate::io::codec::{
    read_alignment, read_type_base, read_u16_array, read_u8, write_alignment, write_type_base, write_u16_array,
    write_u8,
};
use crate::io::IoHandler;
use crate::lut::{ClutTable, Stage, StageData};
use crate::sig::TagTypeSig;
use crate::types::MAX_CHANNELS;
use alloc::string::String;
use alloc::vec::Vec;

/// C: `_cmsTagSignature2String`
fn sig_to_string(v: u32) -> String {
    v.to_be_bytes().iter().map(|&b| b as char).collect()
}

/// C: `ReadCLUT` (src/cmstypes.c). Seeks to `offset`, reads the 16 grid-point bytes (any `1` is rejected, `0` is
/// allowed for dimensions beyond `input_chan`), the precision byte and three padding bytes, then the table at
/// 8 or 16 bits. 8-bit values are expanded with `FROM_8_TO_16`.
pub fn read_clut(
    ctx: &Context,
    io: &mut dyn IoHandler,
    offset: u32,
    input_chan: u32,
    output_chan: u32,
) -> Result<Stage> {
    io.seek(offset)?;
    let mut grid8 = [0u8; MAX_CHANNELS];
    io.read(&mut grid8)?;
    let mut grid = [0u32; MAX_CHANNELS];
    for i in 0..MAX_CHANNELS {
        if grid8[i] == 1 {
            // Impossible value, 0 for no CLUT and then 2 at least
            return Err(cms_err!(Range, "CLUT grid point count of 1"));
        }
        grid[i] = grid8[i] as u32;
    }
    let precision = read_u8(io)?;
    read_u8(io)?;
    read_u8(io)?;
    read_u8(io)?;

    let mut clut = Stage::alloc_clut_16bit_granular(ctx, &grid, input_chan, output_chan, None)?;
    let StageData::Clut(data) = &mut clut.data else {
        return Err(cms_err!(Internal, "CLUT stage expected"));
    };
    let n = data.n_entries as usize;
    let mut tab: Vec<u16> = alloc::vec![0u16; n];
    match precision {
        1 => {
            for v in tab.iter_mut() {
                *v = from_8_to_16(read_u8(io)?);
            }
        }
        2 => read_u16_array(io, &mut tab)?,
        p => {
            return Err(signal_error(
                ctx,
                ErrorCode::UnknownExtension,
                &alloc::format!("Unknown precision of '{}'", p),
            ));
        }
    }
    data.table = ClutTable::U16(tab.into());
    Ok(clut)
}

/// C: `ReadEmbeddedCurve`. Reads the type base and dispatches to the `curv` or `para` reader (`SizeOfTag` is 0
/// in C, which neither reader uses).
pub fn read_embedded_curve(ctx: &Context, io: &mut dyn IoHandler) -> Result<ToneCurve> {
    let base = read_type_base(io)?;
    match base {
        TagTypeSig::CURVE => read_curve(ctx, io),
        TagTypeSig::PARAMETRIC_CURVE => read_parametric_curve(ctx, io),
        _ => Err(signal_error(
            ctx,
            ErrorCode::UnknownExtension,
            &alloc::format!("Unknown curve type '{}'", sig_to_string(base.0)),
        )),
    }
}

/// C: `ReadSetOfCurves`. Seeks to `offset` and reads `n_curves` embedded curves, each followed by 4-byte
/// alignment, into a tone-curve stage. More than `MAX_CHANNELS` curves is an error.
pub fn read_set_of_curves(ctx: &Context, io: &mut dyn IoHandler, offset: u32, n_curves: u32) -> Result<Stage> {
    if n_curves > MAX_CHANNELS as u32 {
        return Err(cms_err!(Range, "too many curves {}", n_curves));
    }
    io.seek(offset)?;
    let mut curves = Vec::with_capacity(n_curves as usize);
    for _ in 0..n_curves {
        curves.push(read_embedded_curve(ctx, io)?);
        read_alignment(io)?;
    }
    Stage::alloc_tone_curves(ctx, n_curves, Some(&curves))
}

/// C: `WriteSetOfCurves`. Writes the stage's output-channel curves. The requested type `ty` is used for
/// parametric-capable curves; a 16-bit table, a float table (three segments with a sampled middle one) or an
/// inverted parametric curve is always written as `curv`. C dereferences the stage payload unchecked, so a
/// stage that is not a curve set is an error here.
pub fn write_set_of_curves(ctx: &Context, io: &mut dyn IoHandler, ty: TagTypeSig, mpe: &Stage) -> Result<()> {
    // DIVERGENCE(types-lut-v4-parts): C dereferences the payload unchecked; Err here.
    let Some(curves) = mpe.curve_set() else {
        return Err(cms_err!(Internal, "WriteSetOfCurves needs a curve-set stage"));
    };
    let n = mpe.n_out as usize;
    for i in 0..n {
        let Some(c) = curves.get(i) else {
            return Err(cms_err!(Range, "stage has {} curves, {} expected", curves.len(), n));
        };
        // If this is a table-based curve, use curve type even on V4
        let mut current = ty;
        let segs = &c.segments;
        if segs.is_empty()
            || (segs.len() == 3 && matches!(segs[1], CurveSegment::Sampled { .. }))
        {
            current = TagTypeSig::CURVE;
        } else if matches!(segs[0], CurveSegment::Parametric { ty, .. } if ty < 0) {
            current = TagTypeSig::CURVE;
        }
        write_type_base(io, current)?;
        match current {
            TagTypeSig::CURVE => write_curve(io, c)?,
            TagTypeSig::PARAMETRIC_CURVE => write_parametric_curve(ctx, io, c)?,
            _ => {
                return Err(signal_error(
                    ctx,
                    ErrorCode::UnknownExtension,
                    &alloc::format!("Unknown curve type '{}'", sig_to_string(ty.0)),
                ));
            }
        }
        write_alignment(io)?;
    }
    Ok(())
}

/// C: `WriteCLUT`. Writes the 16 grid-point bytes (`nSamples` truncated to `u8`), the precision byte, three
/// zero bytes, the table at 8 (`FROM_16_TO_8`) or 16 bits and the alignment. Float CLUTs are rejected, as is
/// any precision other than 1 or 2.
pub fn write_clut(ctx: &Context, io: &mut dyn IoHandler, precision: u8, mpe: &Stage) -> Result<()> {
    // DIVERGENCE(types-lut-v4-parts): C dereferences the payload unchecked; Err here.
    let StageData::Clut(clut) = &mpe.data else {
        return Err(cms_err!(Internal, "WriteCLUT needs a CLUT stage"));
    };
    let ClutTable::U16(tab) = &clut.table else {
        return Err(signal_error(
            ctx,
            ErrorCode::NotSuitable,
            "Cannot save floating point data, CLUT are 8 or 16 bit only",
        ));
    };
    let mut grid = [0u8; MAX_CHANNELS];
    for (i, g) in grid.iter_mut().enumerate().take((clut.params.n_inputs as usize).min(MAX_CHANNELS)) {
        *g = clut.params.n_samples[i] as u8;
    }
    io.write(&grid)?;
    write_u8(io, precision)?;
    write_u8(io, 0)?;
    write_u8(io, 0)?;
    write_u8(io, 0)?;
    let entries = &tab[..(clut.n_entries as usize).min(tab.len())];
    match precision {
        1 => {
            for &v in entries {
                write_u8(io, from_16_to_8(v))?;
            }
        }
        2 => write_u16_array(io, entries)?,
        p => {
            return Err(signal_error(
                ctx,
                ErrorCode::UnknownExtension,
                &alloc::format!("Unknown precision of '{}'", p),
            ));
        }
    }
    write_alignment(io)
}

/// Size of the `_cmsTagBase` header (type signature plus 4 reserved bytes) that precedes the payload.
const TAG_BASE_SIZE: u32 = 8;

/// The five directory offsets of an `mAB ` / `mBA ` tag, in file order.
struct Directory {
    offset_b: u32,
    offset_mat: u32,
    offset_m: u32,
    offset_c: u32,
    offset_a: u32,
}

/// Reads the channel counts (checked against `1..MAX_CHANNELS`) and the directory. `check_first` selects the C
/// order of operations: A2B validates the counts after reading the directory, B2A before the padding; the
/// observable difference is only the stream position after a failed read.
fn read_header(io: &mut dyn IoHandler, b2a: bool) -> Result<(u8, u8, Directory)> {
    let input_chan = read_u8(io)?;
    let output_chan = read_u8(io)?;
    let check = || -> Result<()> {
        if input_chan == 0 || input_chan as usize >= MAX_CHANNELS {
            return Err(cms_err!(Range, "bad input channel count {}", input_chan));
        }
        if output_chan == 0 || output_chan as usize >= MAX_CHANNELS {
            return Err(cms_err!(Range, "bad output channel count {}", output_chan));
        }
        Ok(())
    };
    if b2a {
        check()?;
    }
    crate::io::codec::read_u16(io)?;
    let dir = Directory {
        offset_b: crate::io::codec::read_u32(io)?,
        offset_mat: crate::io::codec::read_u32(io)?,
        offset_m: crate::io::codec::read_u32(io)?,
        offset_c: crate::io::codec::read_u32(io)?,
        offset_a: crate::io::codec::read_u32(io)?,
    };
    if !b2a {
        check()?;
    }
    Ok((input_chan, output_chan, dir))
}

/// C: `Type_LUTA2B_Read` (src/cmstypes.c). Stages are inserted A, CLUT, M, Matrix, B. Offsets are relative to the
/// start of the tag (type base).
pub fn type_lut_a2b_read(ctx: &Context, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<Pipeline> {
    let base = io.tell().wrapping_sub(TAG_BASE_SIZE);
    let (nin, nout, d) = read_header(io, false)?;
    let (nin, nout) = (nin as u32, nout as u32);
    let mut lut = Pipeline::new(nin, nout)?;
    if d.offset_a != 0 {
        let s = read_set_of_curves(ctx, io, base.wrapping_add(d.offset_a), nin)?;
        lut.insert_stage(StageLoc::End, s)?;
    }
    if d.offset_c != 0 {
        let s = read_clut(ctx, io, base.wrapping_add(d.offset_c), nin, nout)?;
        lut.insert_stage(StageLoc::End, s)?;
    }
    if d.offset_m != 0 {
        let s = read_set_of_curves(ctx, io, base.wrapping_add(d.offset_m), nout)?;
        lut.insert_stage(StageLoc::End, s)?;
    }
    if d.offset_mat != 0 {
        let s = read_matrix(io, base.wrapping_add(d.offset_mat))?;
        lut.insert_stage(StageLoc::End, s)?;
    }
    if d.offset_b != 0 {
        let s = read_set_of_curves(ctx, io, base.wrapping_add(d.offset_b), nout)?;
        lut.insert_stage(StageLoc::End, s)?;
    }
    Ok(lut)
}

/// C: `Type_LUTB2A_Read` (src/cmstypes.c). Stages are inserted B, Matrix, M, CLUT, A. Note the curve counts differ
/// from A2B: B and M have `inputChan` curves, A has `outputChan`.
pub fn type_lut_b2a_read(ctx: &Context, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<Pipeline> {
    let base = io.tell().wrapping_sub(TAG_BASE_SIZE);
    let (nin, nout, d) = read_header(io, true)?;
    let (nin, nout) = (nin as u32, nout as u32);
    let mut lut = Pipeline::new(nin, nout)?;
    if d.offset_b != 0 {
        let s = read_set_of_curves(ctx, io, base.wrapping_add(d.offset_b), nin)?;
        lut.insert_stage(StageLoc::End, s)?;
    }
    if d.offset_mat != 0 {
        let s = read_matrix(io, base.wrapping_add(d.offset_mat))?;
        lut.insert_stage(StageLoc::End, s)?;
    }
    if d.offset_m != 0 {
        let s = read_set_of_curves(ctx, io, base.wrapping_add(d.offset_m), nin)?;
        lut.insert_stage(StageLoc::End, s)?;
    }
    if d.offset_c != 0 {
        let s = read_clut(ctx, io, base.wrapping_add(d.offset_c), nin, nout)?;
        lut.insert_stage(StageLoc::End, s)?;
    }
    if d.offset_a != 0 {
        let s = read_set_of_curves(ctx, io, base.wrapping_add(d.offset_a), nout)?;
        lut.insert_stage(StageLoc::End, s)?;
    }
    Ok(lut)
}

/// The stages found by the pattern match, as indices into the pipeline.
#[derive(Default)]
struct Parts {
    a: Option<usize>,
    clut: Option<usize>,
    m: Option<usize>,
    matrix: Option<usize>,
    b: Option<usize>,
}

/// Shared body of `Type_LUTA2B_Write` and `Type_LUTB2A_Write`, after the pattern match. Writes the channel
/// counts, a zeroed directory, the parts in the order A, CLUT, M, Matrix, B, then back-patches the directory.
fn write_parts(ctx: &Context, io: &mut dyn IoHandler, lut: &Pipeline, p: &Parts) -> Result<()> {
    let base = io.tell().wrapping_sub(TAG_BASE_SIZE);
    let st = lut.stages();
    write_u8(io, lut.input_channels() as u8)?;
    write_u8(io, lut.output_channels() as u8)?;
    crate::io::codec::write_u16(io, 0)?;
    let dir_pos = io.tell();
    for _ in 0..5 {
        crate::io::codec::write_u32(io, 0)?;
    }
    let (mut off_b, mut off_mat, mut off_m, mut off_c, mut off_a) = (0u32, 0u32, 0u32, 0u32, 0u32);
    if let Some(i) = p.a {
        off_a = io.tell().wrapping_sub(base);
        write_set_of_curves(ctx, io, TagTypeSig::PARAMETRIC_CURVE, &st[i])?;
    }
    if let Some(i) = p.clut {
        off_c = io.tell().wrapping_sub(base);
        write_clut(ctx, io, if lut.save_as_8bits() { 1 } else { 2 }, &st[i])?;
    }
    if let Some(i) = p.m {
        off_m = io.tell().wrapping_sub(base);
        write_set_of_curves(ctx, io, TagTypeSig::PARAMETRIC_CURVE, &st[i])?;
    }
    if let Some(i) = p.matrix {
        off_mat = io.tell().wrapping_sub(base);
        write_matrix(io, &st[i])?;
    }
    if let Some(i) = p.b {
        off_b = io.tell().wrapping_sub(base);
        write_set_of_curves(ctx, io, TagTypeSig::PARAMETRIC_CURVE, &st[i])?;
    }
    let current = io.tell();
    io.seek(dir_pos)?;
    for v in [off_b, off_mat, off_m, off_c, off_a] {
        crate::io::codec::write_u32(io, v)?;
    }
    io.seek(current)
}

/// C: `Type_LUTA2B_Write` (src/cmstypes.c). Accepts B, M-Matrix-B, A-CLUT-B and A-CLUT-M-Matrix-B (an empty
/// pipeline is also accepted and written with an all-zero directory, as in C).
pub fn type_lut_a2b_write(ctx: &Context, io: &mut dyn IoHandler, lut: &Pipeline) -> Result<()> {
    const CS: StageSig = StageSig::CURVE_SET;
    const MX: StageSig = StageSig::MATRIX;
    const CL: StageSig = StageSig::C_LUT;
    let mut p = Parts::default();
    if !lut.stages().is_empty() {
        if let Some(v) = lut.check_and_retrieve(&[CS]) {
            p.b = Some(v[0]);
        } else if let Some(v) = lut.check_and_retrieve(&[CS, MX, CS]) {
            (p.m, p.matrix, p.b) = (Some(v[0]), Some(v[1]), Some(v[2]));
        } else if let Some(v) = lut.check_and_retrieve(&[CS, CL, CS]) {
            (p.a, p.clut, p.b) = (Some(v[0]), Some(v[1]), Some(v[2]));
        } else if let Some(v) = lut.check_and_retrieve(&[CS, CL, CS, MX, CS]) {
            (p.a, p.clut, p.m, p.matrix, p.b) = (Some(v[0]), Some(v[1]), Some(v[2]), Some(v[3]), Some(v[4]));
        } else {
            return Err(signal_error(ctx, ErrorCode::NotSuitable, "LUT is not suitable to be saved as LutAToB"));
        }
    }
    write_parts(ctx, io, lut, &p)
}

/// C: `Type_LUTB2A_Write` (src/cmstypes.c). Accepts B, B-Matrix-M, B-CLUT-A and B-Matrix-M-CLUT-A. Unlike A2B,
/// an empty pipeline is not suitable.
pub fn type_lut_b2a_write(ctx: &Context, io: &mut dyn IoHandler, lut: &Pipeline) -> Result<()> {
    const CS: StageSig = StageSig::CURVE_SET;
    const MX: StageSig = StageSig::MATRIX;
    const CL: StageSig = StageSig::C_LUT;
    let mut p = Parts::default();
    if let Some(v) = lut.check_and_retrieve(&[CS]) {
        p.b = Some(v[0]);
    } else if let Some(v) = lut.check_and_retrieve(&[CS, MX, CS]) {
        (p.b, p.matrix, p.m) = (Some(v[0]), Some(v[1]), Some(v[2]));
    } else if let Some(v) = lut.check_and_retrieve(&[CS, CL, CS]) {
        (p.b, p.clut, p.a) = (Some(v[0]), Some(v[1]), Some(v[2]));
    } else if let Some(v) = lut.check_and_retrieve(&[CS, MX, CS, CL, CS]) {
        (p.b, p.matrix, p.m, p.clut, p.a) = (Some(v[0]), Some(v[1]), Some(v[2]), Some(v[3]), Some(v[4]));
    } else {
        return Err(signal_error(ctx, ErrorCode::NotSuitable, "LUT is not suitable to be saved as LutBToA"));
    }
    write_parts(ctx, io, lut, &p)
}

/// C: `Type_LUTA2B_Dup` / `Type_LUTB2A_Dup` (`cmsPipelineDup`).
pub fn type_lut_ab_dup(lut: &Pipeline) -> Result<Pipeline> {
    lut.dup()
}

fn bad_payload() -> crate::error::Error {
    cms_err!(Internal, "LUT handler given a value that is not a pipeline")
}

/// C: `LUTA2B` handler (`cmsSigLutAtoBType`). `Free` is `Drop`.
pub struct LutA2BHandler;

impl TagTypeHandler for LutA2BHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::LUT_A_TO_B
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Lut(type_lut_a2b_read(cx.ctx, io, size_of_tag)?), 1))
    }
    fn write(&self, cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Lut(l) => type_lut_a2b_write(cx.ctx, io, l),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Lut(l) => Ok(TagValue::Lut(type_lut_ab_dup(l)?)),
            _ => Err(bad_payload()),
        }
    }
}

/// C: `LUTB2A` handler (`cmsSigLutBtoAType`). `Free` is `Drop`.
pub struct LutB2AHandler;

impl TagTypeHandler for LutB2AHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::LUT_B_TO_A
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Lut(type_lut_b2a_read(cx.ctx, io, size_of_tag)?), 1))
    }
    fn write(&self, cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Lut(l) => type_lut_b2a_write(cx.ctx, io, l),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Lut(l) => Ok(TagValue::Lut(type_lut_ab_dup(l)?)),
            _ => Err(bad_payload()),
        }
    }
}
