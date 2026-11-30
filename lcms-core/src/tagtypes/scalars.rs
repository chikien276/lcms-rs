//! Scalar and array tag types: XYZ, chromaticity, colorant order, and the uInt8/uInt32/uInt64 arrays
//! (unit types-scalars-1). C: src/cmstypes.c, `Type_XYZ_*`, `DecideXYZtype`, `Type_Chromaticity_*`,
//! `SaveOneChromaticity`, `Type_ColorantOrderType_*`, `Type_UInt8_*`, `Type_UInt32_*`, `Type_UInt64_*`.
//!
//! Each C `{Read, Write, Dup, Free}` quadruple is one unit struct implementing [`TagTypeHandler`]. `Free`
//! disappears (Rust drops the value). The registry unit (types-type-registry) holds these handlers.
//!
//! Errors: a C read that returns NULL becomes `Err`. Writes return `Err` on an I/O failure, as C returns
//! FALSE. A `TagValue` of the wrong variant is `Err(Internal)`.
use super::{HandlerCx, TagTypeHandler, TagValue};
use crate::alloc_util::{check_alloc_size, try_dup};
use crate::error::{Error, ErrorCode, Result};
use crate::fixed;
use crate::io::codec::{
    read_s15f16, read_u16, read_u32, read_u64, read_u8, read_xyz, write_u16, write_u32, write_u64, write_u8,
    write_xyz,
};
use crate::io::IoHandler;
use crate::sig::TagTypeSig;
use crate::types::{CieXyYTriple, CieXyz, MAX_CHANNELS};
use alloc::vec::Vec;

/// C: the `0xFF` end marker that fills the colorant order buffer.
const COLORANT_END_MARKER: u8 = 0xFF;

fn wrong_value(what: &str) -> Error {
    cms_err!(Internal, "{} handler given a value of another type", what)
}

fn corrupt(msg: &'static str) -> Error {
    Error::new(ErrorCode::CorruptionDetected, msg)
}

/// C: `DecideXYZtype`. The XYZ type is always used.
pub fn decide_xyz(_icc_version: f64, _v: &TagValue) -> TagTypeSig {
    TagTypeSig::XYZ
}

// ---------------------------------------------------------------------------------------------------------
// XYZ
// ---------------------------------------------------------------------------------------------------------

/// C: `Type_XYZ_Read`, `Type_XYZ_Write`, `Type_XYZ_Dup`, `Type_XYZ_Free`. One `cmsCIEXYZ` as three s15Fixed16.
pub struct XyzHandler;

impl TagTypeHandler for XyzHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::XYZ
    }

    /// C: `Type_XYZ_Read`. `SizeOfTag` is ignored; exactly 12 bytes are read.
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Xyz(read_xyz(io)?), 1))
    }

    /// C: `Type_XYZ_Write`. `n_items` is ignored.
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Xyz(xyz) => write_xyz(io, xyz),
            _ => Err(wrong_value("XYZ")),
        }
    }

    /// C: `Type_XYZ_Dup`. A copy of the struct.
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Xyz(xyz) => Ok(TagValue::Xyz(*xyz)),
            _ => Err(wrong_value("XYZ")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Chromaticity
// ---------------------------------------------------------------------------------------------------------

/// C: `SaveOneChromaticity`. Writes x and y as two u32 words holding `_cmsDoubleTo15Fixed16` bits.
fn save_one_chromaticity(io: &mut dyn IoHandler, x: f64, y: f64) -> Result<()> {
    write_u32(io, fixed::double_to_s15f16(x) as u32)?;
    write_u32(io, fixed::double_to_s15f16(y) as u32)
}

/// C: `Type_Chromaticity_Read`, `Type_Chromaticity_Write`, `Type_Chromaticity_Dup`, `Type_Chromaticity_Free`.
pub struct ChromaticityHandler;

impl TagTypeHandler for ChromaticityHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::CHROMATICITY
    }

    /// C: `Type_Chromaticity_Read`.
    ///
    /// The lcms1 recovery applies when the channel count is 0 and the tag is exactly 32 bytes: one more u16
    /// is skipped, and the count is read again. Only a count of 3 is accepted. The `Table` field is read and
    /// ignored. Every `Y` is forced to 1.0.
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        let mut n_chans = read_u16(io)?;
        if n_chans == 0 && size_of_tag == 32 {
            // C: _cmsReadUInt16Number(io, NULL) discards one u16.
            read_u16(io)?;
            n_chans = read_u16(io)?;
        }
        if n_chans != 3 {
            return Err(corrupt("chromaticity tag needs 3 channels"));
        }
        let _table = read_u16(io)?;

        let mut t = CieXyYTriple::default();
        t.Red.x = read_s15f16(io)?;
        t.Red.y = read_s15f16(io)?;
        t.Red.Y = 1.0;
        t.Green.x = read_s15f16(io)?;
        t.Green.y = read_s15f16(io)?;
        t.Green.Y = 1.0;
        t.Blue.x = read_s15f16(io)?;
        t.Blue.y = read_s15f16(io)?;
        t.Blue.Y = 1.0;
        Ok((TagValue::Chromaticity(t), 1))
    }

    /// C: `Type_Chromaticity_Write`. Writes 3 channels, table 0, then the Red, Green and Blue x/y pairs.
    /// `Y` is not stored, so it is not written. 28 bytes in total.
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        let t = match v {
            TagValue::Chromaticity(t) => t,
            _ => return Err(wrong_value("chromaticity")),
        };
        write_u16(io, 3)?; // nChannels
        write_u16(io, 0)?; // Table
        save_one_chromaticity(io, t.Red.x, t.Red.y)?;
        save_one_chromaticity(io, t.Green.x, t.Green.y)?;
        save_one_chromaticity(io, t.Blue.x, t.Blue.y)
    }

    /// C: `Type_Chromaticity_Dup`. A copy of the struct.
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Chromaticity(t) => Ok(TagValue::Chromaticity(*t)),
            _ => Err(wrong_value("chromaticity")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Colorant order
// ---------------------------------------------------------------------------------------------------------

/// C: `Type_ColorantOrderType_Read`, `_Write`, `_Dup`, `_Free`. Up to `cmsMAXCHANNELS` (16) colorant indices.
///
/// The value is always 16 bytes (`MAX_CHANNELS`), filled with the `0xFF` end marker, as in C.
pub struct ColorantOrderHandler;

impl TagTypeHandler for ColorantOrderHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::COLORANT_ORDER
    }

    /// C: `Type_ColorantOrderType_Read`. A count above 16 fails. Exactly `count` bytes are read into the
    /// front of the buffer. `SizeOfTag` is ignored.
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        let count = read_u32(io)?;
        if count > MAX_CHANNELS as u32 {
            return Err(corrupt("colorant order count above 16"));
        }
        let mut order = [COLORANT_END_MARKER; MAX_CHANNELS];
        // C: io->Read(io, buf, 1, Count) must return Count. A short read fails.
        io.read_items(1, count, &mut order[..count as usize])?;
        Ok((TagValue::ColorantOrder(order.to_vec()), 1))
    }

    /// C: `Type_ColorantOrderType_Write`.
    ///
    /// Quirk kept from C: the count is the number of entries that are not `0xFF` across all 16 slots, but
    /// the bytes written are the first `count` slots, not the non-`0xFF` ones. The two differ only when a
    /// `0xFF` hole appears before a real index. `n_items` is ignored.
    ///
    /// DIVERGENCE(types-scalars-1): C always reads 16 entries. A value with fewer than 16 is rejected with
    /// `Err(Range)` instead of reading past the array. Values produced by `read` always have 16 entries.
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        let order = match v {
            TagValue::ColorantOrder(o) => o,
            _ => return Err(wrong_value("colorant order")),
        };
        if order.len() < MAX_CHANNELS {
            return Err(cms_err!(
                Range,
                "colorant order needs {} entries, got {}",
                MAX_CHANNELS,
                order.len()
            ));
        }
        let count = order[..MAX_CHANNELS].iter().filter(|&&b| b != COLORANT_END_MARKER).count() as u32;
        write_u32(io, count)?;
        io.write(&order[..count as usize])
    }

    /// C: `Type_ColorantOrderType_Dup`. Copies the 16 bytes. The item count is ignored.
    ///
    /// DIVERGENCE(types-scalars-1): same short-value rule as `write`. Returns `Err(Range)`.
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        let order = match v {
            TagValue::ColorantOrder(o) => o,
            _ => return Err(wrong_value("colorant order")),
        };
        if order.len() < MAX_CHANNELS {
            return Err(cms_err!(
                Range,
                "colorant order needs {} entries, got {}",
                MAX_CHANNELS,
                order.len()
            ));
        }
        Ok(TagValue::ColorantOrder(order[..MAX_CHANNELS].to_vec()))
    }
}

// ---------------------------------------------------------------------------------------------------------
// uInt8 / uInt32 / uInt64 arrays
// ---------------------------------------------------------------------------------------------------------

/// C: the `n = SizeOfTag / sizeof(item)` count of the array readers, followed by `_cmsCalloc(n, size)`.
///
/// `calloc` of zero bytes returns NULL in C, so a tag too short for one item fails. So does a block over
/// `MAX_MEMORY_FOR_ALLOC`. `check_alloc_size` makes both decisions, as C's `_cmsCallocDefaultFn` does.
fn array_count(size_of_tag: u32, item_size: u32) -> Result<usize> {
    let n = (size_of_tag / item_size) as usize;
    check_alloc_size(n * item_size as usize)?;
    Ok(n)
}

/// C: the item-count check of the array writers. `n_items` items are written from the array.
///
/// DIVERGENCE(types-scalars-1): C reads `Value[i]` for `i < nItems` without a bounds check. A count larger
/// than the array returns `Err(Range)` here.
fn checked_items(n_items: u32, len: usize) -> Result<usize> {
    if n_items as usize > len {
        return Err(cms_err!(Range, "{} items requested from an array of {}", n_items, len));
    }
    Ok(n_items as usize)
}

/// C: `Type_*_Dup` = `_cmsDupMem(n * sizeof(item))`. A zero count or an over-cap copy fails, as in C.
fn dup_items<T: Clone>(items: &[T], n_items: u32) -> Result<Vec<T>> {
    let n = checked_items(n_items, items.len())?;
    try_dup(&items[..n])
}

/// C: `Type_UInt8_Read`, `Type_UInt8_Write`, `Type_UInt8_Dup`, `Type_UInt8_Free`.
pub struct UInt8ArrayHandler;

impl TagTypeHandler for UInt8ArrayHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::U_INT8_ARRAY
    }

    /// C: `Type_UInt8_Read`. One byte per item. Trailing bytes of the tag are ignored.
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        let n = array_count(size_of_tag, 1)?;
        let mut v = Vec::new();
        for _ in 0..n {
            v.push(read_u8(io)?);
        }
        let len = v.len() as u32;
        Ok((TagValue::U8Array(v), len))
    }

    /// C: `Type_UInt8_Write`. Writes the first `n_items` bytes.
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, n_items: u32) -> Result<()> {
        let items = match v {
            TagValue::U8Array(a) => a,
            _ => return Err(wrong_value("uInt8 array")),
        };
        let n = checked_items(n_items, items.len())?;
        for &b in &items[..n] {
            write_u8(io, b)?;
        }
        Ok(())
    }

    /// C: `Type_UInt8_Dup`. Copies `n_items` bytes.
    fn dup(&self, v: &TagValue, n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::U8Array(a) => Ok(TagValue::U8Array(dup_items(a, n_items)?)),
            _ => Err(wrong_value("uInt8 array")),
        }
    }
}

/// C: `Type_UInt32_Read`, `Type_UInt32_Write`, `Type_UInt32_Dup`, `Type_UInt32_Free`.
pub struct UInt32ArrayHandler;

impl TagTypeHandler for UInt32ArrayHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::U_INT32_ARRAY
    }

    /// C: `Type_UInt32_Read`. `SizeOfTag / 4` big-endian words. Trailing bytes are ignored.
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        let n = array_count(size_of_tag, 4)?;
        let mut v = Vec::new();
        for _ in 0..n {
            v.push(read_u32(io)?);
        }
        let len = v.len() as u32;
        Ok((TagValue::U32Array(v), len))
    }

    /// C: `Type_UInt32_Write`.
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, n_items: u32) -> Result<()> {
        let items = match v {
            TagValue::U32Array(a) => a,
            _ => return Err(wrong_value("uInt32 array")),
        };
        let n = checked_items(n_items, items.len())?;
        for &w in &items[..n] {
            write_u32(io, w)?;
        }
        Ok(())
    }

    /// C: `Type_UInt32_Dup`.
    fn dup(&self, v: &TagValue, n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::U32Array(a) => Ok(TagValue::U32Array(dup_items(a, n_items)?)),
            _ => Err(wrong_value("uInt32 array")),
        }
    }
}

/// C: `Type_UInt64_Read`, `Type_UInt64_Write`, `Type_UInt64_Dup`, `Type_UInt64_Free`.
pub struct UInt64ArrayHandler;

impl TagTypeHandler for UInt64ArrayHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::U_INT64_ARRAY
    }

    /// C: `Type_UInt64_Read`. `SizeOfTag / 8` big-endian doublewords. Trailing bytes are ignored.
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        let n = array_count(size_of_tag, 8)?;
        let mut v = Vec::new();
        for _ in 0..n {
            v.push(read_u64(io)?);
        }
        let len = v.len() as u32;
        Ok((TagValue::U64Array(v), len))
    }

    /// C: `Type_UInt64_Write`.
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, n_items: u32) -> Result<()> {
        let items = match v {
            TagValue::U64Array(a) => a,
            _ => return Err(wrong_value("uInt64 array")),
        };
        let n = checked_items(n_items, items.len())?;
        for &q in &items[..n] {
            write_u64(io, q)?;
        }
        Ok(())
    }

    /// C: `Type_UInt64_Dup`.
    fn dup(&self, v: &TagValue, n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::U64Array(a) => Ok(TagValue::U64Array(dup_items(a, n_items)?)),
            _ => Err(wrong_value("uInt64 array")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::io::{MemIo, NullIo};
    use crate::types::CieXyY;
    use alloc::boxed::Box;
    use alloc::vec;

    /// Handler context for the tests. Leaked on purpose: these handlers never mutate it.
    fn cx() -> HandlerCx<'static> {
        let ctx: &'static Context = Box::leak(Box::new(Context::new()));
        HandlerCx { ctx, icc_version: 0x0400_0000 }
    }

    fn mem(bytes: &[u8]) -> MemIo {
        MemIo::open_read(bytes).unwrap()
    }

    #[test]
    fn xyz_read_write_round_trip() {
        let xyz = CieXyz { X: 0.9642, Y: 1.0, Z: 0.8249 };
        let mut sink = MemIo::open_write(12).unwrap();
        XyzHandler.write(&cx(), &mut sink, &TagValue::Xyz(xyz), 1).unwrap();
        let bytes = sink.into_data();
        // Y = 1.0 is 0x00010000.
        assert_eq!(&bytes[4..8], &[0x00, 0x01, 0x00, 0x00]);
        let (v, n) = XyzHandler.read(&cx(), &mut mem(&bytes), 12).unwrap();
        assert_eq!(n, 1);
        match v {
            TagValue::Xyz(got) => {
                assert_eq!(got.Y, 1.0);
                assert_eq!(got.X, fixed::s15f16_to_double(fixed::double_to_s15f16(0.9642)));
            }
            _ => panic!("wrong variant"),
        }
        // Eleven bytes are not enough for an XYZ.
        assert!(XyzHandler.read(&cx(), &mut mem(&bytes[..11]), 12).is_err());
    }

    #[test]
    fn xyz_dup_and_wrong_variant() {
        let v = TagValue::Xyz(CieXyz { X: 1.0, Y: 2.0, Z: 3.0 });
        assert!(matches!(XyzHandler.dup(&v, 1).unwrap(), TagValue::Xyz(c) if c.Z == 3.0));
        assert!(XyzHandler.dup(&TagValue::Signature(0), 1).is_err());
        assert_eq!(decide_xyz(2.1, &v), TagTypeSig::XYZ);
    }

    #[test]
    fn chromaticity_layout_and_lcms1_recovery() {
        let t = CieXyYTriple {
            Red: CieXyY { x: 0.64, y: 0.33, Y: 0.0 },
            Green: CieXyY { x: 0.30, y: 0.60, Y: 0.0 },
            Blue: CieXyY { x: 0.15, y: 0.06, Y: 0.0 },
        };
        let mut sink = MemIo::open_write(28).unwrap();
        ChromaticityHandler.write(&cx(), &mut sink, &TagValue::Chromaticity(t), 1).unwrap();
        let bytes = sink.into_data();
        assert_eq!(&bytes[..4], &[0, 3, 0, 0]);
        let (v, _) = ChromaticityHandler.read(&cx(), &mut mem(&bytes), 28).unwrap();
        let TagValue::Chromaticity(r) = v else { panic!() };
        assert_eq!(r.Red.Y, 1.0);
        assert!((r.Red.x - 0.64).abs() < 1.0 / 65536.0);
        assert!((r.Blue.y - 0.06).abs() < 1.0 / 65536.0);

        // lcms1 layout: nChans 0, a skipped u16, then nChans 3 and the table. 32 bytes in total.
        let mut lcms1 = vec![0u8, 0, 0, 0, 0, 3, 0, 0];
        lcms1.extend_from_slice(&bytes[4..]);
        assert_eq!(lcms1.len(), 32);
        assert!(ChromaticityHandler.read(&cx(), &mut mem(&lcms1), 32).is_ok());
        // Same bytes with a size other than 32: nChans stays 0 and the read fails.
        assert!(ChromaticityHandler.read(&cx(), &mut mem(&lcms1), 31).is_err());
        assert!(ChromaticityHandler.read(&cx(), &mut mem(&lcms1), 33).is_err());
    }

    #[test]
    fn colorant_order_read_and_padding() {
        let (v, n) = ColorantOrderHandler.read(&cx(), &mut mem(&[0, 0, 0, 3, 1, 2, 3, 9]), 12).unwrap();
        assert_eq!(n, 1);
        let TagValue::ColorantOrder(o) = v else { panic!() };
        assert_eq!(o.len(), 16);
        assert_eq!(&o[..4], &[1, 2, 3, 0xFF]);
        assert!(o[3..].iter().all(|&b| b == 0xFF));
        // Count above 16 fails.
        assert!(ColorantOrderHandler.read(&cx(), &mut mem(&[0, 0, 0, 17, 0, 0]), 0).is_err());
        // A short byte run fails.
        assert!(ColorantOrderHandler.read(&cx(), &mut mem(&[0, 0, 0, 3, 1, 2]), 0).is_err());
        // Count 0 is valid.
        assert!(ColorantOrderHandler.read(&cx(), &mut mem(&[0, 0, 0, 0]), 0).is_ok());
    }

    #[test]
    fn colorant_order_write_quirk_writes_first_count_bytes() {
        // Holes: non-0xFF entries are 1 and 2, so Count is 2, but the first two slots are written, 1 and 0xFF.
        let mut o = vec![0xFFu8; 16];
        o[0] = 1;
        o[2] = 2;
        let mut sink = MemIo::open_write(8).unwrap();
        ColorantOrderHandler.write(&cx(), &mut sink, &TagValue::ColorantOrder(o.clone()), 1).unwrap();
        assert_eq!(sink.tell(), 6);
        assert_eq!(&sink.into_data()[..6], &[0, 0, 0, 2, 1, 0xFF]);

        // Short values are rejected (DIVERGENCE(types-scalars-1)).
        let short = TagValue::ColorantOrder(vec![1, 2]);
        assert!(ColorantOrderHandler.write(&cx(), &mut NullIo::new(), &short, 1).is_err());
        assert!(ColorantOrderHandler.dup(&short, 1).is_err());
        let full = ColorantOrderHandler.dup(&TagValue::ColorantOrder(o), 1).unwrap();
        assert!(matches!(full, TagValue::ColorantOrder(ref x) if x.len() == 16));
    }

    #[test]
    fn array_sizes_follow_calloc_rules() {
        // A tag too short for one item fails, because calloc(0) is NULL in C.
        assert!(UInt8ArrayHandler.read(&cx(), &mut mem(&[1, 2]), 0).is_err());
        assert!(UInt32ArrayHandler.read(&cx(), &mut mem(&[1, 2, 3, 4, 5, 6, 7]), 3).is_err());
        assert!(UInt64ArrayHandler.read(&cx(), &mut mem(&[0u8; 16]), 7).is_err());
        // Over the 512 MiB cap fails without allocating.
        assert!(UInt8ArrayHandler.read(&cx(), &mut mem(&[1]), 0x2000_0000 + 1).is_err());
        // Short data fails.
        assert!(UInt8ArrayHandler.read(&cx(), &mut mem(&[1, 2, 3]), 4).is_err());
    }

    #[test]
    fn arrays_ignore_trailing_bytes_and_round_trip() {
        let data = [1u8, 2, 3, 4, 5, 6, 7];
        let (v, n) = UInt8ArrayHandler.read(&cx(), &mut mem(&data), 6).unwrap();
        assert_eq!(n, 6);
        assert!(matches!(v, TagValue::U8Array(ref a) if a == &[1, 2, 3, 4, 5, 6]));

        let (v, n) = UInt32ArrayHandler.read(&cx(), &mut mem(&[0, 0, 0, 1, 0, 0, 0, 2, 9, 9]), 10).unwrap();
        assert_eq!((n, matches!(v, TagValue::U32Array(ref a) if a == &[1, 2])), (2, true));

        let q = 0x0102_0304_0506_0708u64;
        let (v, n) = UInt64ArrayHandler.read(&cx(), &mut mem(&q.to_be_bytes()), 8).unwrap();
        assert_eq!(n, 1);
        assert!(matches!(v, TagValue::U64Array(ref a) if a == &[q]));

        let mut sink = MemIo::open_write(16).unwrap();
        UInt32ArrayHandler.write(&cx(), &mut sink, &TagValue::U32Array(vec![0xdead, 7]), 2).unwrap();
        assert_eq!(&sink.into_data()[..8], &[0, 0, 0xde, 0xad, 0, 0, 0, 7]);
    }

    #[test]
    fn array_write_and_dup_bounds() {
        // Writing fewer items than the array holds writes a prefix.
        let mut sink = MemIo::open_write(4).unwrap();
        UInt8ArrayHandler.write(&cx(), &mut sink, &TagValue::U8Array(vec![9, 8, 7]), 2).unwrap();
        assert_eq!(&sink.into_data()[..2], &[9, 8]);
        // More items than the array holds is refused.
        assert!(UInt8ArrayHandler.write(&cx(), &mut NullIo::new(), &TagValue::U8Array(vec![1]), 2).is_err());
        // Dup copies the prefix. A zero count fails, as _cmsDupMem(0) does in C.
        let a = TagValue::U8Array(vec![1, 2, 3]);
        assert!(matches!(UInt8ArrayHandler.dup(&a, 2).unwrap(), TagValue::U8Array(ref x) if x == &[1, 2]));
        assert!(UInt8ArrayHandler.dup(&a, 0).is_err());
        assert!(UInt8ArrayHandler.dup(&TagValue::Signature(1), 1).is_err());
    }

    #[test]
    fn signatures_are_the_c_type_signatures() {
        assert_eq!(XyzHandler.signature(), TagTypeSig::XYZ);
        assert_eq!(ChromaticityHandler.signature(), TagTypeSig::CHROMATICITY);
        assert_eq!(ColorantOrderHandler.signature(), TagTypeSig::COLORANT_ORDER);
        assert_eq!(UInt8ArrayHandler.signature(), TagTypeSig::U_INT8_ARRAY);
        assert_eq!(UInt32ArrayHandler.signature(), TagTypeSig::U_INT32_ARRAY);
        assert_eq!(UInt64ArrayHandler.signature(), TagTypeSig::U_INT64_ARRAY);
    }
}
