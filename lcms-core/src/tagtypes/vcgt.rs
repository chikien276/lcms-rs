//! Tag type `vcgt` (video card gamma table). C: `Type_vcgt_Read/Write/Dup/Free` of src/cmstypes.c.
//!
//! Unit: types-vcgt. The payload is three tone curves (`TagValue::Vcgt`). `Free` is `Drop`.
use super::{HandlerCx, TagTypeHandler, TagValue};
use crate::context::Context;
use crate::error::Result;
use crate::fixed::{from_8_to_16, quick_saturate_word};
use crate::gamma::ToneCurve;
use crate::io::codec::{
    read_s15f16, read_u16, read_u16_array, read_u32, read_u8, write_s15f16, write_u16, write_u32,
};
use crate::io::IoHandler;
use crate::math::pow;
use crate::sig::TagTypeSig;
use alloc::vec;
use alloc::vec::Vec;

/// C: `cmsVideoCardGammaTableType`
const VIDEO_CARD_GAMMA_TABLE_TYPE: u32 = 0;
/// C: `cmsVideoCardGammaFormulaType`
const VIDEO_CARD_GAMMA_FORMULA_TYPE: u32 = 1;

/// C: `_cmsVCGTGAMMA`
struct VcgtGamma {
    gamma: f64,
    min: f64,
    max: f64,
}

/// C: `Type_vcgt_Read` (src/cmstypes.c). On error everything built so far is dropped (C: `Error:` label).
pub fn type_vcgt_read(ctx: &Context, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<[ToneCurve; 3]> {
    let tag_type = read_u32(io)?;
    match tag_type {
        // Gamma is stored as a table
        VIDEO_CARD_GAMMA_TABLE_TYPE => {
            let n_channels = read_u16(io)?;
            if n_channels != 3 {
                return Err(cms_err!(
                    UnknownExtension,
                    "Unsupported number of channels for VCGT '{}'",
                    n_channels
                ));
            }
            let n_elems = read_u16(io)?;
            let mut n_bytes = read_u16(io)?;

            // Adobe's quirk fixup. Fixing broken profiles...
            if n_elems == 256 && n_bytes == 1 && size_of_tag == 1576 {
                n_bytes = 2;
            }

            let mut curves: Vec<ToneCurve> = Vec::with_capacity(3);
            for _ in 0..3 {
                // C: cmsBuildTabulatedToneCurve16(nElems, NULL), a zero-filled table, then filled in place.
                let mut c = ToneCurve::build_tabulated16(ctx, &vec![0u16; n_elems as usize])?;
                match n_bytes {
                    1 => {
                        for slot in c.table16_mut().iter_mut() {
                            *slot = from_8_to_16(read_u8(io)?);
                        }
                    }
                    2 => read_u16_array(io, c.table16_mut())?,
                    _ => {
                        return Err(cms_err!(
                            UnknownExtension,
                            "Unsupported bit depth for VCGT '{}'",
                            n_bytes as u32 * 8
                        ));
                    }
                }
                curves.push(c);
            }
            let c2 = curves.pop().unwrap();
            let c1 = curves.pop().unwrap();
            let c0 = curves.pop().unwrap();
            Ok([c0, c1, c2])
        }
        // In this case, gamma is stored as a formula
        VIDEO_CARD_GAMMA_FORMULA_TYPE => {
            let mut curves: Vec<ToneCurve> = Vec::with_capacity(3);
            for _ in 0..3 {
                let gamma = read_s15f16(io)?;
                let min = read_s15f16(io)?;
                let max = read_s15f16(io)?;
                let col = VcgtGamma { gamma: gamma, min: min, max: max };

                // Parametric type 5: Y = (aX + b)^Gamma + e | X >= d ; Y = cX + f | X < d
                // vcgt formula: Y = (Max - Min) * (X ^ Gamma) + Min, so a = (Max - Min)^(1/Gamma), e = Min.
                let mut params = [0.0f64; 10];
                params[0] = col.gamma;
                params[1] = pow(col.max - col.min, 1.0 / col.gamma);
                params[2] = 0.0;
                params[3] = 0.0;
                params[4] = 0.0;
                params[5] = col.min;
                params[6] = 0.0;
                curves.push(ToneCurve::build_parametric(ctx, 5, &params)?);
            }
            let c2 = curves.pop().unwrap();
            let c1 = curves.pop().unwrap();
            let c0 = curves.pop().unwrap();
            Ok([c0, c1, c2])
        }
        // Unsupported
        _ => Err(cms_err!(UnknownExtension, "Unsupported tag type for VCGT '{}'", tag_type)),
    }
}

/// C: `Type_vcgt_Write`. Only 16-bit tables and the formula flavor are written: three type-5 parametric
/// curves go out as a formula, anything else as a table of 256 words per channel.
pub fn type_vcgt_write(io: &mut dyn IoHandler, curves: &[ToneCurve; 3]) -> Result<()> {
    if curves[0].parametric_type() == 5
        && curves[1].parametric_type() == 5
        && curves[2].parametric_type() == 5
    {
        write_u32(io, VIDEO_CARD_GAMMA_FORMULA_TYPE)?;
        for c in curves.iter() {
            let params = match c.segment(0) {
                Some(crate::gamma::CurveSegment::Parametric { params, .. }) => params,
                // parametric_type() == 5 guarantees a single parametric segment.
                _ => return Err(cms_err!(Internal, "vcgt curve lost its parametric segment")),
            };
            let gamma = params[0];
            let min = params[5];
            let max = pow(params[1], gamma) + min;
            write_s15f16(io, gamma)?;
            write_s15f16(io, min)?;
            write_s15f16(io, max)?;
        }
    } else {
        // Always store as a table of 256 words
        write_u32(io, VIDEO_CARD_GAMMA_TABLE_TYPE)?;
        write_u16(io, 3)?;
        write_u16(io, 256)?;
        write_u16(io, 2)?;
        for c in curves.iter() {
            for j in 0..256u32 {
                let v: f32 = c.eval_f32((j as f64 / 255.0) as f32);
                let n = quick_saturate_word((v as f64) * 65535.0);
                write_u16(io, n)?;
            }
        }
    }
    Ok(())
}

/// C: `Type_vcgt_Dup`. Deep copy of the three curves. `Type_vcgt_Free` is `Drop`.
pub fn type_vcgt_dup(curves: &[ToneCurve; 3]) -> [ToneCurve; 3] {
    [curves[0].dup(), curves[1].dup(), curves[2].dup()]
}

fn bad_payload() -> crate::error::Error {
    cms_err!(Internal, "vcgt handler given a value that is not a curve triple")
}

/// C: `vcgt` handler (`cmsSigVcgtType`).
pub struct VcgtHandler;

impl TagTypeHandler for VcgtHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::VCGT
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Vcgt(type_vcgt_read(cx.ctx, io, size_of_tag)?), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Vcgt(c) => type_vcgt_write(io, c),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Vcgt(c) => Ok(TagValue::Vcgt(type_vcgt_dup(c))),
            _ => Err(bad_payload()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    fn read(bytes: &[u8]) -> Result<[ToneCurve; 3]> {
        let ctx = Context::new();
        let mut io = MemIo::open_read(bytes).unwrap();
        type_vcgt_read(&ctx, &mut io, bytes.len() as u32)
    }

    #[test]
    fn table_8bit_and_roundtrip() {
        let mut b = vec![0, 0, 0, 0, 0, 3, 0, 4, 0, 1];
        for ch in 0..3u8 {
            b.extend_from_slice(&[0, 0x40 + ch, 0x80, 0xff]);
        }
        let c = read(&b).unwrap();
        assert_eq!(c[1].table16(), &[0, 0x4141, 0x8080, 0xffff]);
        let mut io = MemIo::open_write(4096).unwrap();
        type_vcgt_write(&mut io, &c).unwrap();
        assert_eq!(io.tell(), 4 + 6 + 3 * 256 * 2);
    }

    #[test]
    fn formula_roundtrip() {
        let mut b = vec![0, 0, 0, 1];
        for _ in 0..3 {
            for v in [0x0002_0000u32, 0, 0x0001_0000] {
                b.extend_from_slice(&v.to_be_bytes());
            }
        }
        let c = read(&b).unwrap();
        assert_eq!(c[0].parametric_type(), 5);
        let mut io = MemIo::open_write(64).unwrap();
        type_vcgt_write(&mut io, &c).unwrap();
        assert_eq!(&io.data()[..io.tell() as usize], &b[..]);
    }

    #[test]
    fn rejects() {
        assert!(read(&[0, 0, 0, 0, 0, 1]).is_err());
        assert!(read(&[0, 0, 0, 2]).is_err());
        assert!(read(&[0, 0, 0, 0, 0, 3, 0, 2, 0, 4, 0, 0]).is_err());
    }
}
