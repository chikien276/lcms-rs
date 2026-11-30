//! Tag types `lut8` and `lut16`. C: `Type_LUT8_Read/Write/Dup/Free` and `Type_LUT16_Read/Write/Dup/Free` of
//! src/cmstypes.c. Unit: types-lut8-lut16.
//!
//! The payload is a `Pipeline` (`TagValue::Lut`). `Free` is `Drop`. The readers build Matrix (only when the input
//! has 3 channels and the matrix is not an identity), input tables, CLUT and output tables. The writers accept
//! only that same stage layout.
use super::lut_common::{
    read_16bit_tables, read_8bit_tables, uipow, write_16bit_tables, write_8bit_tables,
};
use super::{HandlerCx, TagTypeHandler, TagValue};
use crate::alloc_util::{try_vec, MAX_MEMORY_FOR_ALLOC};
use crate::cms_err;
use crate::context::Context;
use crate::error::Result;
use crate::fixed::{from_16_to_8, from_8_to_16};
use crate::gamma::ToneCurve;
use crate::io::codec::{
    read_s15f16, read_u16, read_u16_array, read_u8, write_s15f16, write_u16, write_u16_array, write_u8,
};
use crate::io::IoHandler;
use crate::lut::{ClutData, ClutTable, Pipeline, Stage, StageData, StageLoc};
use crate::sig::{StageSig, TagTypeSig};
use crate::types::{Mat3, Vec3, MAX_CHANNELS};

/// The stage layout both writers accept: Matrix, pre curves, CLUT, post curves (each optional).
struct Parts<'a> {
    mat: Option<&'a [f64]>,
    pre: Option<&'a [ToneCurve]>,
    clut: Option<&'a ClutData>,
    post: Option<&'a [ToneCurve]>,
}

/// Disassembles the pipeline as C does, walking `Elements`. `what` names the type in the error message.
fn disassemble<'a>(lut: &'a Pipeline, what: &'static str) -> Result<Parts<'a>> {
    let mut parts = Parts { mat: None, pre: None, clut: None, post: None };
    let mut it = lut.stages().iter().peekable();
    if let Some(s) = it.peek() {
        if s.ty == StageSig::MATRIX {
            if s.n_in != 3 || s.n_out != 3 {
                return Err(cms_err!(NotSuitable, "{} matrix stage is not 3x3", what));
            }
            if let StageData::Matrix { coeffs, .. } = &s.data {
                if coeffs.len() < 9 {
                    return Err(cms_err!(NotSuitable, "{} matrix stage has fewer than 9 coefficients", what));
                }
                parts.mat = Some(&coeffs[..9]);
            }
            it.next();
        }
    }
    if let Some(s) = it.peek() {
        if s.ty == StageSig::CURVE_SET {
            if let StageData::Curves(c) = &s.data {
                parts.pre = Some(c);
            }
            it.next();
        }
    }
    if let Some(s) = it.peek() {
        if s.ty == StageSig::C_LUT {
            if let StageData::Clut(c) = &s.data {
                parts.clut = Some(c);
            }
            it.next();
        }
    }
    if let Some(s) = it.peek() {
        if s.ty == StageSig::CURVE_SET {
            if let StageData::Curves(c) = &s.data {
                parts.post = Some(c);
            }
            it.next();
        }
    }
    // That should be all
    if it.next().is_some() {
        return Err(cms_err!(UnknownExtension, "LUT is not suitable to be saved as {}", what));
    }
    Ok(parts)
}

/// Common CLUT checks of both writers: a float CLUT cannot be stored, and the grid must have the same number of
/// points in every dimension. Returns the point count (0 without a CLUT).
// DIVERGENCE(types-lut8-lut16): C reads `Tab.T` (the 16-bit union member) of a float CLUT, which is garbage. Writing a float CLUT
// returns `NotSuitable` here (see port/units.json notes).
fn clut_points(clut: Option<&ClutData>, n_in: u32, what: &'static str) -> Result<u32> {
    let Some(c) = clut else { return Ok(0) };
    if !matches!(c.table, ClutTable::U16(_)) {
        return Err(cms_err!(NotSuitable, "float CLUT is not suitable to be saved as {}", what));
    }
    let pts = c.params.n_samples[0];
    for i in 1..n_in as usize {
        if c.params.n_samples.get(i).copied() != Some(pts) {
            return Err(cms_err!(
                UnknownExtension,
                "LUT with different samples per dimension not suitable to be saved as {}",
                what
            ));
        }
    }
    Ok(pts)
}

fn clut_u16(c: &ClutData) -> &[u16] {
    match &c.table {
        ClutTable::U16(t) => t,
        ClutTable::F32(_) => &[],
    }
}

/// Reads the nine matrix coefficients and inserts a 3x3 stage when `n_in == 3` and it is not an identity.
fn read_matrix_stage(io: &mut dyn IoHandler, lut: &mut Pipeline, n_in: u8) -> Result<()> {
    let mut m = [0f64; 9];
    for v in m.iter_mut() {
        *v = read_s15f16(io)?;
    }
    // Only operates if not identity...
    if n_in == 3 {
        let mat = Mat3([Vec3([m[0], m[1], m[2]]), Vec3([m[3], m[4], m[5]]), Vec3([m[6], m[7], m[8]])]);
        if !mat.is_identity() {
            lut.insert_stage(StageLoc::Begin, Stage::alloc_matrix(3, 3, &m, None)?)?;
        }
    }
    Ok(())
}

fn write_identity_matrix(io: &mut dyn IoHandler, mat: Option<&[f64]>) -> Result<()> {
    match mat {
        Some(m) => {
            for &v in m {
                write_s15f16(io, v)?;
            }
        }
        None => {
            for v in [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] {
                write_s15f16(io, v)?;
            }
        }
    }
    Ok(())
}

/// C: `Type_LUT8_Read` (src/cmstypes.c). Returns the pipeline (item count is 1).
pub fn type_lut8_read(ctx: &Context, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<Pipeline> {
    let input_channels = read_u8(io)?;
    let output_channels = read_u8(io)?;
    let clut_points = read_u8(io)?;
    if clut_points == 1 {
        // Impossible value, 0 for no CLUT and then 2 at least
        return Err(cms_err!(Range, "LUT8 with 1 CLUT point"));
    }
    // Padding
    read_u8(io)?;
    // Do some checking
    if input_channels == 0 || input_channels as usize > MAX_CHANNELS {
        return Err(cms_err!(Range, "LUT8 bad input channels {}", input_channels));
    }
    if output_channels == 0 || output_channels as usize > MAX_CHANNELS {
        return Err(cms_err!(Range, "LUT8 bad output channels {}", output_channels));
    }
    // Allocates an empty Pipeline
    let mut lut = Pipeline::new(input_channels as u32, output_channels as u32)?;
    read_matrix_stage(io, &mut lut, input_channels)?;
    // Get input tables
    read_8bit_tables(ctx, io, &mut lut, input_channels as u32)?;
    // Get 3D CLUT. Check the overflow....
    let n_tab_size = uipow(output_channels as u32, clut_points as u32, input_channels as u32);
    if n_tab_size == u32::MAX {
        return Err(cms_err!(Range, "LUT8 CLUT size overflow"));
    }
    if n_tab_size > 0 {
        let mut temp: alloc::vec::Vec<u8> = try_vec(n_tab_size as usize, MAX_MEMORY_FOR_ALLOC)?;
        io.read(&mut temp)?;
        let mut t: alloc::vec::Vec<u16> = try_vec(n_tab_size as usize, MAX_MEMORY_FOR_ALLOC)?;
        for (d, s) in t.iter_mut().zip(temp.iter()) {
            *d = from_8_to_16(*s);
        }
        let stage = Stage::alloc_clut_16bit(
            ctx,
            clut_points as u32,
            input_channels as u32,
            output_channels as u32,
            Some(&t),
        )?;
        lut.insert_stage(StageLoc::End, stage)?;
    }
    // Get output tables
    read_8bit_tables(ctx, io, &mut lut, output_channels as u32)?;
    Ok(lut)
}

/// C: `Type_LUT8_Write` (src/cmstypes.c). Only Matrix, pre curves, CLUT and post curves are accepted.
pub fn type_lut8_write(io: &mut dyn IoHandler, lut: &Pipeline) -> Result<()> {
    // Disassemble the LUT into components.
    if lut.stages().is_empty() {
        // Should never be empty. Corrupted?
        return Err(cms_err!(UnknownExtension, "empty LUT8 is not supported"));
    }
    let parts = disassemble(lut, "LUT8")?;
    let n_in = lut.input_channels();
    let n_out = lut.output_channels();
    // Lut8 only allows same CLUT points in all dimensions
    let pts = clut_points(parts.clut, n_in, "LUT8")?;

    write_u8(io, n_in as u8)?;
    write_u8(io, n_out as u8)?;
    write_u8(io, pts as u8)?;
    write_u8(io, 0)?; // Padding
    write_identity_matrix(io, parts.mat)?;

    // The prelinearization table
    write_8bit_tables(io, n_in, parts.pre)?;

    let n_tab_size = uipow(n_out, pts, n_in);
    if n_tab_size == u32::MAX {
        return Err(cms_err!(Range, "LUT8 CLUT size overflow"));
    }
    if n_tab_size > 0 {
        // The 3D CLUT.
        if let Some(c) = parts.clut {
            let t = clut_u16(c);
            for j in 0..n_tab_size as usize {
                let Some(&v) = t.get(j) else {
                    return Err(cms_err!(Range, "LUT8 CLUT table shorter than {} entries", n_tab_size));
                };
                write_u8(io, from_16_to_8(v))?;
            }
        }
    }
    // The postlinearization table
    write_8bit_tables(io, n_out, parts.post)
}

/// C: `Type_LUT8_Dup` (`cmsPipelineDup`).
pub fn type_lut8_dup(lut: &Pipeline) -> Result<Pipeline> {
    lut.dup()
}

/// C: `Type_LUT16_Read` (src/cmstypes.c). Returns the pipeline (item count is 1).
pub fn type_lut16_read(ctx: &Context, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<Pipeline> {
    let input_channels = read_u8(io)?;
    let output_channels = read_u8(io)?;
    let clut_points = read_u8(io)?; // 255 maximum
    // Padding
    read_u8(io)?;
    // Do some checking
    if input_channels == 0 || input_channels as usize > MAX_CHANNELS {
        return Err(cms_err!(Range, "LUT16 bad input channels {}", input_channels));
    }
    if output_channels == 0 || output_channels as usize > MAX_CHANNELS {
        return Err(cms_err!(Range, "LUT16 bad output channels {}", output_channels));
    }
    // Allocates an empty LUT
    let mut lut = Pipeline::new(input_channels as u32, output_channels as u32)?;
    // Read the Matrix. Only operates on 3 channels. (C inserts at END here, which is the same on an empty LUT.)
    read_matrix_stage(io, &mut lut, input_channels)?;

    let input_entries = read_u16(io)?;
    let output_entries = read_u16(io)?;
    if input_entries > 0x7FFF || output_entries > 0x7FFF {
        return Err(cms_err!(Range, "LUT16 table too large"));
    }
    if clut_points == 1 {
        // Impossible value, 0 for no CLUT and then 2 at least
        return Err(cms_err!(Range, "LUT16 with 1 CLUT point"));
    }
    // Get input tables
    read_16bit_tables(ctx, io, &mut lut, input_channels as u32, input_entries as u32)?;
    // Get 3D CLUT
    let n_tab_size = uipow(output_channels as u32, clut_points as u32, input_channels as u32);
    if n_tab_size == u32::MAX {
        return Err(cms_err!(Range, "LUT16 CLUT size overflow"));
    }
    if n_tab_size > 0 {
        let mut t: alloc::vec::Vec<u16> = try_vec(n_tab_size as usize, MAX_MEMORY_FOR_ALLOC)?;
        read_u16_array(io, &mut t)?;
        let stage = Stage::alloc_clut_16bit(
            ctx,
            clut_points as u32,
            input_channels as u32,
            output_channels as u32,
            Some(&t),
        )?;
        lut.insert_stage(StageLoc::End, stage)?;
    }
    // Get output tables
    read_16bit_tables(ctx, io, &mut lut, output_channels as u32, output_entries as u32)?;
    Ok(lut)
}

/// C: `Type_LUT16_Write` (src/cmstypes.c). Missing parts are written as 2-entry identity tables.
pub fn type_lut16_write(io: &mut dyn IoHandler, lut: &Pipeline) -> Result<()> {
    let parts = disassemble(lut, "LUT16")?;
    let n_in = lut.input_channels();
    let n_out = lut.output_channels();
    // Lut16 only allows same CLUT points in all dimensions
    let pts = clut_points(parts.clut, n_in, "LUT16")?;

    write_u8(io, n_in as u8)?;
    write_u8(io, n_out as u8)?;
    write_u8(io, pts as u8)?;
    write_u8(io, 0)?; // Padding
    write_identity_matrix(io, parts.mat)?;

    let entries = |c: Option<&[ToneCurve]>| -> Result<u16> {
        match c {
            Some(c) => match c.first() {
                Some(c0) => Ok(c0.table16().len() as u16),
                None => Err(cms_err!(Internal, "LUT16 curve set stage without curves")),
            },
            None => Ok(2),
        }
    };
    write_u16(io, entries(parts.pre)?)?;
    write_u16(io, entries(parts.post)?)?;

    // The prelinearization table
    match parts.pre {
        Some(c) => write_16bit_tables(io, c)?,
        None => {
            for _ in 0..n_in {
                write_u16(io, 0)?;
                write_u16(io, 0xffff)?;
            }
        }
    }

    let n_tab_size = uipow(n_out, pts, n_in);
    if n_tab_size == u32::MAX {
        return Err(cms_err!(Range, "LUT16 CLUT size overflow"));
    }
    if n_tab_size > 0 {
        // The 3D CLUT.
        if let Some(c) = parts.clut {
            let t = clut_u16(c);
            let Some(t) = t.get(..n_tab_size as usize) else {
                return Err(cms_err!(Range, "LUT16 CLUT table shorter than {} entries", n_tab_size));
            };
            write_u16_array(io, t)?;
        }
    }

    // The postlinearization table
    match parts.post {
        Some(c) => write_16bit_tables(io, c)?,
        None => {
            for _ in 0..n_out {
                write_u16(io, 0)?;
                write_u16(io, 0xffff)?;
            }
        }
    }
    Ok(())
}

/// C: `Type_LUT16_Dup` (`cmsPipelineDup`).
pub fn type_lut16_dup(lut: &Pipeline) -> Result<Pipeline> {
    lut.dup()
}

fn bad_payload() -> crate::error::Error {
    cms_err!(Internal, "LUT handler given a value that is not a pipeline")
}

/// C: `LUT8` handler (`cmsSigLut8Type`).
pub struct Lut8Handler;

impl TagTypeHandler for Lut8Handler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::LUT8
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Lut(type_lut8_read(cx.ctx, io, size_of_tag)?), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Lut(l) => type_lut8_write(io, l),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Lut(l) => Ok(TagValue::Lut(type_lut8_dup(l)?)),
            _ => Err(bad_payload()),
        }
    }
}

/// C: `LUT16` handler (`cmsSigLut16Type`).
pub struct Lut16Handler;

impl TagTypeHandler for Lut16Handler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::LUT16
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Lut(type_lut16_read(cx.ctx, io, size_of_tag)?), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Lut(l) => type_lut16_write(io, l),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Lut(l) => Ok(TagValue::Lut(type_lut16_dup(l)?)),
            _ => Err(bad_payload()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    #[test]
    fn lut16_roundtrip_identity_clut() {
        let ctx = Context::new();
        let mut lut = Pipeline::new(3, 3).unwrap();
        let t: alloc::vec::Vec<u16> = (0..27u32 * 3).map(|i| (i * 700) as u16).collect();
        lut.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(&ctx, 3, 3, 3, Some(&t)).unwrap()).unwrap();
        let mut io = MemIo::open_write(8192).unwrap();
        type_lut16_write(&mut io, &lut).unwrap();
        let bytes = io.data().to_vec();
        let n = bytes.len();
        let mut r = MemIo::open_read(&bytes).unwrap();
        let back = type_lut16_read(&ctx, &mut r, n as u32).unwrap();
        assert_eq!(back.stage_count(), 3);
        let mut a = [0u16; 3];
        let mut b = [0u16; 3];
        lut.eval16(&[1000, 30000, 65535], &mut a);
        back.eval16(&[1000, 30000, 65535], &mut b);
        assert_eq!(a, b);
    }
}
