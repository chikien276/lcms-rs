//! Helpers shared by the LUT8, LUT16 and LutAtoB/LutBtoA tag types. C: `uipow`, `Read8bitTables`,
//! `Write8bitTables`, `Read16bitTables`, `Write16bitTables`, `ReadMatrix`, `WriteMatrix`, `DecideLUTtypeA2B` and
//! `DecideLUTtypeB2A` (src/cmstypes.c). Unit: types-lut-common.
//!
//! The C helpers insert the stage they build into a `cmsPipeline`. The Rust readers do the same, with
//! `Pipeline::insert_stage(StageLoc::End, ..)`. `ReadMatrix` returns the stage, as C does.
use super::TagValue;
use crate::cms_err;
use crate::context::Context;
use crate::error::Result;
use crate::fixed::{from_16_to_8, from_8_to_16};
use crate::gamma::ToneCurve;
use crate::io::codec::{read_s15f16, read_u16_array, read_u8, write_s15f16, write_u16, write_u8};
use crate::io::IoHandler;
use crate::lut::{Pipeline, Stage, StageData, StageLoc};
use crate::sig::TagTypeSig;
use crate::types::MAX_CHANNELS;
use alloc::vec;
use alloc::vec::Vec;

/// C: `uipow` (src/cmstypes.c). `n * a^b` with overflow detection. Returns `u32::MAX` (C: `(cmsUInt32Number) -1`)
/// on overflow and 0 when `a` or `n` is 0.
///
/// FIDELITY: the C loop multiplies in `u32` with wrapping and checks `rv > UINT_MAX / a` afterwards. The same
/// wrapping arithmetic is kept.
pub fn uipow(n: u32, a: u32, b: u32) -> u32 {
    if a == 0 || n == 0 {
        return 0;
    }
    let mut rv: u32 = 1;
    let mut b = b;
    while b > 0 {
        rv = rv.wrapping_mul(a);
        // Check for overflow
        if rv > u32::MAX / a {
            return u32::MAX;
        }
        b -= 1;
    }
    let rc = rv.wrapping_mul(n);
    if rv != rc / n {
        return u32::MAX;
    }
    rc
}

/// C: `Read8bitTables`. Reads `n_channels` tables of 256 bytes, expands each value with `FROM_8_TO_16` and
/// appends a tone-curve stage to `lut`. Fails when `n_channels` is 0 or above `MAX_CHANNELS`.
pub fn read_8bit_tables(ctx: &Context, io: &mut dyn IoHandler, lut: &mut Pipeline, n_channels: u32) -> Result<()> {
    if n_channels > MAX_CHANNELS as u32 || n_channels == 0 {
        return Err(cms_err!(Range, "bad number of 8-bit table channels {}", n_channels));
    }
    let mut curves = Vec::with_capacity(n_channels as usize);
    let mut temp = [0u8; 256];
    for _ in 0..n_channels {
        io.read(&mut temp)?;
        let mut t = [0u16; 256];
        for (d, s) in t.iter_mut().zip(temp.iter()) {
            *d = from_8_to_16(*s);
        }
        curves.push(ToneCurve::build_tabulated16(ctx, &t)?);
    }
    let stage = Stage::alloc_tone_curves(ctx, n_channels, Some(&curves))?;
    lut.insert_stage(StageLoc::End, stage)
}

/// C: `Write8bitTables`. Writes `n` 256-byte tables. `tables == None` writes nothing (C: `Tables == NULL`).
/// A two-entry `0, 65535` curve is written as the identity ramp, any other curve needs exactly 256 entries.
pub fn write_8bit_tables(io: &mut dyn IoHandler, n: u32, tables: Option<&[ToneCurve]>) -> Result<()> {
    let Some(curves) = tables else { return Ok(()) };
    for i in 0..n as usize {
        let Some(c) = curves.get(i) else {
            return Err(cms_err!(Range, "LUT8 needs {} curves, got {}", n, curves.len()));
        };
        let t = c.table16();
        if t.len() == 2 && t[0] == 0 && t[1] == 65535 {
            // Usual case of identity curves
            for j in 0..256u32 {
                write_u8(io, j as u8)?;
            }
        } else if t.len() != 256 {
            return Err(cms_err!(Range, "LUT8 needs 256 entries on prelinearization"));
        } else {
            for &v in t {
                write_u8(io, from_16_to_8(v))?;
            }
        }
    }
    Ok(())
}

/// C: `Read16bitTables`. `n_entries == 0` is accepted and adds no stage (an lcms extension). One entry is
/// rejected, as is `n_channels > MAX_CHANNELS`. A zero channel count fails when the stage is built.
pub fn read_16bit_tables(
    ctx: &Context,
    io: &mut dyn IoHandler,
    lut: &mut Pipeline,
    n_channels: u32,
    n_entries: u32,
) -> Result<()> {
    // Maybe an empty table? (this is a lcms extension)
    if n_entries == 0 {
        return Ok(());
    }
    // Check for malicious profiles
    if n_entries < 2 {
        return Err(cms_err!(Range, "16-bit table with {} entries", n_entries));
    }
    if n_channels > MAX_CHANNELS as u32 {
        return Err(cms_err!(Range, "too many 16-bit table channels {}", n_channels));
    }
    let mut curves = Vec::with_capacity(n_channels as usize);
    for _ in 0..n_channels {
        let mut t = vec![0u16; n_entries as usize];
        read_u16_array(io, &mut t)?;
        curves.push(ToneCurve::build_tabulated16(ctx, &t)?);
    }
    let stage = Stage::alloc_tone_curves(ctx, n_channels, Some(&curves))?;
    lut.insert_stage(StageLoc::End, stage)
}

/// C: `Write16bitTables`. Writes every entry of every curve as a big-endian u16.
pub fn write_16bit_tables(io: &mut dyn IoHandler, tables: &[ToneCurve]) -> Result<()> {
    for c in tables {
        for &v in c.table16() {
            write_u16(io, v)?;
        }
    }
    Ok(())
}

/// C: `ReadMatrix`. Seeks to `offset`, reads nine s15Fixed16 coefficients then three offsets and builds a 3x3
/// matrix stage.
pub fn read_matrix(io: &mut dyn IoHandler, offset: u32) -> Result<Stage> {
    io.seek(offset)?;
    let mut d_mat = [0f64; 9];
    for v in d_mat.iter_mut() {
        *v = read_s15f16(io)?;
    }
    let mut d_off = [0f64; 3];
    for v in d_off.iter_mut() {
        *v = read_s15f16(io)?;
    }
    Stage::alloc_matrix(3, 3, &d_mat, Some(&d_off))
}

/// C: `WriteMatrix`. Writes `In * Out` coefficients then `Out` offsets (zeros when the stage has none), all as
/// s15Fixed16. C reads the stage payload unchecked, so a non-matrix stage is an error here.
pub fn write_matrix(io: &mut dyn IoHandler, mpe: &Stage) -> Result<()> {
    let StageData::Matrix { coeffs, offset } = &mpe.data else {
        return Err(cms_err!(Internal, "WriteMatrix needs a matrix stage"));
    };
    let n = (mpe.n_in * mpe.n_out) as usize;
    for i in 0..n {
        write_s15f16(io, coeffs[i])?;
    }
    for i in 0..mpe.n_out as usize {
        match offset {
            Some(o) => write_s15f16(io, o[i])?,
            None => write_s15f16(io, 0.0)?,
        }
    }
    Ok(())
}

fn decide(icc_version: f64, v: &TagValue, v4: TagTypeSig) -> TagTypeSig {
    // C dereferences `Data` as a pipeline. Any other payload is a caller bug; it is treated as a 16-bit LUT.
    let as8 = matches!(v, TagValue::Lut(l) if l.save_as_8bits());
    if icc_version < 4.0 {
        if as8 {
            TagTypeSig::LUT8
        } else {
            TagTypeSig::LUT16
        }
    } else {
        v4
    }
}

/// C: `DecideLUTtypeA2B`. Below ICC 4.0: LUT8 when the pipeline asks for 8 bits, else LUT16. Otherwise LutAtoB.
pub fn decide_lut_type_a2b(icc_version: f64, v: &TagValue) -> TagTypeSig {
    decide(icc_version, v, TagTypeSig::LUT_A_TO_B)
}

/// C: `DecideLUTtypeB2A`. As `decide_lut_type_a2b`, with LutBtoA for ICC 4.0 and later.
pub fn decide_lut_type_b2a(icc_version: f64, v: &TagValue) -> TagTypeSig {
    decide(icc_version, v, TagTypeSig::LUT_B_TO_A)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uipow_basic() {
        assert_eq!(uipow(3, 17, 3), 3 * 17 * 17 * 17);
        assert_eq!(uipow(3, 0, 3), 0);
        assert_eq!(uipow(0, 5, 3), 0);
        assert_eq!(uipow(3, 255, 8), u32::MAX);
        assert_eq!(uipow(7, 2, 0), 7);
    }
}
