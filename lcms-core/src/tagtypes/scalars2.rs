//! Scalar and array tag types, second half (unit types-scalars-2). C: src/cmstypes.c, `Type_S15Fixed16_*`,
//! `Type_U16Fixed16_*`, `Type_Signature_*`, `Type_Data_*`, `Type_DateTime_*`, `Type_Measurement_*`.
//!
//! Placed in its own file because `scalars.rs` belongs to types-scalars-1, which is written concurrently in the
//! same module. Re-export from `scalars` if the orchestrator prefers a single module.
//!
//! Each C `{Read, Write, Dup, Free}` quadruple is one unit struct implementing [`TagTypeHandler`]. `Free`
//! disappears (Rust drops the value).
//!
//! Errors: a C read that returns NULL becomes `Err`. Writes return `Err` on an I/O failure, as C returns FALSE.
//! A `TagValue` of the wrong variant is `Err(Internal)`.
use super::{HandlerCx, TagTypeHandler, TagValue};
use crate::alloc_util::{check_alloc_size, try_dup, try_vec, MAX_MEMORY_FOR_ALLOC};
use crate::error::{Error, ErrorCode, Result};
use crate::io::codec::{
    read_date_time_number, read_s15f16, read_u32, read_xyz, write_date_time_number, write_s15f16, write_u32,
    write_xyz,
};
use crate::io::IoHandler;
use crate::math;
use crate::sig::TagTypeSig;
use crate::types::{DateTime, IccData, MeasurementConditions};
use alloc::vec::Vec;

fn wrong_value(what: &str) -> Error {
    cms_err!(Internal, "{} handler given a value of another type", what)
}

fn corrupt(msg: &'static str) -> Error {
    Error::new(ErrorCode::CorruptionDetected, msg)
}

/// C: `_cmsCalloc(n, size)` / `_cmsDupMem` rules for a count of items: zero items is NULL in C, so the read or
/// dup fails. Over-cap sizes fail too.
fn check_count(n: usize, item_size: usize, what: &str) -> Result<()> {
    if n == 0 {
        return Err(cms_err!(Read, "{} tag with zero items", what));
    }
    check_alloc_size(n.saturating_mul(item_size))?;
    Ok(())
}

/// C: the `Read` loop of the `Type_*Fixed16_Read` functions. The count is `SizeOfTag / 4`, the element reader
/// is passed in, and a failed read aborts the whole value.
fn read_f64_array(
    io: &mut dyn IoHandler,
    size_of_tag: u32,
    mut read_elem: impl FnMut(&mut dyn IoHandler) -> Result<f64>,
) -> Result<Vec<f64>> {
    let n = (size_of_tag / 4) as usize;
    check_count(n, 8, "fixed-point array")?;
    let mut out = try_vec::<f64>(n, MAX_MEMORY_FOR_ALLOC)?;
    for slot in out.iter_mut() {
        *slot = read_elem(&mut *io)?;
    }
    Ok(out)
}

/// C: `Type_S15Fixed16_Read` element reader: `_cmsRead15Fixed16Number`.
fn read_s15f16_elem(io: &mut dyn IoHandler) -> Result<f64> {
    read_s15f16(io)
}

/// C: `Type_U16Fixed16_Read` element reader: `(cmsFloat64Number)(v / 65536.0)` with `v` a u32.
fn read_u16f16_elem(io: &mut dyn IoHandler) -> Result<f64> {
    Ok(read_u32(io)? as f64 / 65536.0)
}

/// C: the item-count check of the array writers. `n_items` items are written from the array.
///
/// DIVERGENCE(types-scalars-2): C reads `Value[i]` for `i < nItems` without a bounds check. A count larger
/// than the array returns `Err(Range)` here.
fn checked_items(n_items: u32, len: usize) -> Result<usize> {
    if n_items as usize > len {
        return Err(cms_err!(Range, "{} items requested from an array of {}", n_items, len));
    }
    Ok(n_items as usize)
}

/// C: `Type_*_Dup` = `_cmsDupMem(n * sizeof(item))`. A zero count or an over-cap copy fails, as in C.
fn dup_items<T: Clone>(items: &[T], n_items: u32, what: &str) -> Result<Vec<T>> {
    let n = checked_items(n_items, items.len())?;
    check_count(n, core::mem::size_of::<T>(), what)?;
    try_dup(&items[..n])
}

fn f64_items<'a>(v: &'a TagValue, what: &str) -> Result<&'a [f64]> {
    match v {
        TagValue::F64Array(a) => Ok(a.as_slice()),
        _ => Err(wrong_value(what)),
    }
}

// ---------------------------------------------------------------------------------------------------------
// s15Fixed16 array
// ---------------------------------------------------------------------------------------------------------

/// C: `Type_S15Fixed16_Read`. `SizeOfTag / 4` values, each `_cmsRead15Fixed16Number`. Trailing bytes are ignored.
pub fn read_s15f16_array(io: &mut dyn IoHandler, size_of_tag: u32) -> Result<Vec<f64>> {
    read_f64_array(io, size_of_tag, read_s15f16_elem)
}

/// C: `Type_S15Fixed16_Write`. Each value goes through `_cmsWrite15Fixed16Number`.
///
/// DIVERGENCE(types-scalars-2): values outside `[-32768, 32768)` are UB in C (`_cmsDoubleTo15Fixed16`).
/// `double_to_s15f16` saturates instead (PLAN D9). The differential tests only use in-range values.
pub fn write_s15f16_array(io: &mut dyn IoHandler, values: &[f64]) -> Result<()> {
    for &v in values {
        write_s15f16(io, v)?;
    }
    Ok(())
}

/// C: `Type_S15Fixed16_Read`, `_Write`, `_Dup`, `_Free`. An array of f64 read from s15Fixed16 values.
pub struct S15Fixed16Type;

impl TagTypeHandler for S15Fixed16Type {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::S15_FIXED16_ARRAY
    }

    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        let v = read_s15f16_array(io, size_of_tag)?;
        let n = v.len() as u32;
        Ok((TagValue::F64Array(v), n))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, n_items: u32) -> Result<()> {
        let items = f64_items(v, "s15Fixed16 array")?;
        let n = checked_items(n_items, items.len())?;
        write_s15f16_array(io, &items[..n])
    }

    fn dup(&self, v: &TagValue, n_items: u32) -> Result<TagValue> {
        let items = f64_items(v, "s15Fixed16 array")?;
        Ok(TagValue::F64Array(dup_items(items, n_items, "s15Fixed16 array")?))
    }
}

// ---------------------------------------------------------------------------------------------------------
// u16Fixed16 array
// ---------------------------------------------------------------------------------------------------------

/// C: `Type_U16Fixed16_Read`. `SizeOfTag / 4` unsigned 16.16 values, each divided by 65536 exactly.
pub fn read_u16f16_array(io: &mut dyn IoHandler, size_of_tag: u32) -> Result<Vec<f64>> {
    read_f64_array(io, size_of_tag, read_u16f16_elem)
}

/// C: `(cmsUInt32Number) floor(Value[i]*65536.0 + 0.5)`.
///
/// DIVERGENCE(types-scalars-2): the C double-to-u32 cast is UB for negative values and for values at or above
/// 65536.0. On x86-64 it wraps through a 64-bit conversion, and on arm64 it saturates. Rust `as` saturates
/// (PLAN D9). The differential tests only use in-range values.
pub fn u16f16_encode(v: f64) -> u32 {
    math::floor(v * 65536.0 + 0.5) as u32
}

/// C: `Type_U16Fixed16_Write`.
pub fn write_u16f16_array(io: &mut dyn IoHandler, values: &[f64]) -> Result<()> {
    for &v in values {
        write_u32(io, u16f16_encode(v))?;
    }
    Ok(())
}

/// C: `Type_U16Fixed16_Read`, `_Write`, `_Dup`, `_Free`.
pub struct U16Fixed16Type;

impl TagTypeHandler for U16Fixed16Type {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::U16_FIXED16_ARRAY
    }

    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        let v = read_u16f16_array(io, size_of_tag)?;
        let n = v.len() as u32;
        Ok((TagValue::F64Array(v), n))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, n_items: u32) -> Result<()> {
        let items = f64_items(v, "u16Fixed16 array")?;
        let n = checked_items(n_items, items.len())?;
        write_u16f16_array(io, &items[..n])
    }

    fn dup(&self, v: &TagValue, n_items: u32) -> Result<TagValue> {
        let items = f64_items(v, "u16Fixed16 array")?;
        Ok(TagValue::F64Array(dup_items(items, n_items, "u16Fixed16 array")?))
    }
}

// ---------------------------------------------------------------------------------------------------------
// signature
// ---------------------------------------------------------------------------------------------------------

/// C: `Type_Signature_Read`, `_Write`, `_Dup`, `_Free`. A single 4-byte signature. `SizeOfTag` is ignored.
pub struct SignatureType;

impl TagTypeHandler for SignatureType {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::SIGNATURE
    }

    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Signature(read_u32(io)?), 1))
    }

    /// C: `Type_Signature_Write`. `n_items` is ignored.
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Signature(s) => write_u32(io, *s),
            _ => Err(wrong_value("signature")),
        }
    }

    /// C: `Type_Signature_Dup` copies `n * sizeof(cmsSignature)` bytes from the single signature. A zero
    /// count fails.
    ///
    /// DIVERGENCE(types-scalars-2): counts above one are refused with `Err(Range)`, because C copies past the
    /// one-item allocation (UB). Callers only ever dup one signature.
    fn dup(&self, v: &TagValue, n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Signature(s) => {
                if n_items != 1 {
                    return Err(cms_err!(Range, "signature dup of {} items", n_items));
                }
                Ok(TagValue::Signature(*s))
            }
            _ => Err(wrong_value("signature")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// data
// ---------------------------------------------------------------------------------------------------------

/// C: `Type_Data_Read`. A 4-byte flag followed by `SizeOfTag - 4` bytes of data.
///
/// `SizeOfTag < 4` fails, as does a data length above `INT_MAX`. Zero data bytes is valid.
pub fn read_data(io: &mut dyn IoHandler, size_of_tag: u32) -> Result<IccData> {
    if size_of_tag < 4 {
        return Err(cms_err!(Read, "data tag of {} bytes is too short", size_of_tag));
    }
    let len = size_of_tag - 4;
    if len > i32::MAX as u32 {
        return Err(corrupt("data tag length exceeds INT_MAX"));
    }
    let mut data = try_vec::<u8>(len as usize, MAX_MEMORY_FOR_ALLOC)?;
    let flag = read_u32(io)?;
    // C: io->Read(io, data, 1, len) must return len. Zero bytes always succeed.
    let got = io.read_items(1, len, data.as_mut_slice())?;
    if got != len {
        return Err(cms_err!(Read, "data tag: read {} of {} bytes", got, len));
    }
    Ok(IccData { flag, data })
}

/// C: `Type_Data_Write`. Writes the flag, then all `len` bytes. `n_items` is ignored.
pub fn write_data(io: &mut dyn IoHandler, d: &IccData) -> Result<()> {
    write_u32(io, d.flag)?;
    io.write(&d.data)
}

/// C: `Type_Data_Read`, `_Write`, `_Dup`, `_Free`. The ICC `data` type: a flag and raw bytes.
pub struct DataType;

impl TagTypeHandler for DataType {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::DATA
    }

    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::IccData(read_data(io, size_of_tag)?), 1))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::IccData(d) => write_data(io, d),
            _ => Err(wrong_value("data")),
        }
    }

    /// C: `Type_Data_Dup` copies the flag and the `len` bytes. `n_items` is ignored.
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::IccData(d) => Ok(TagValue::IccData(d.clone())),
            _ => Err(wrong_value("data")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// dateTime
// ---------------------------------------------------------------------------------------------------------

/// C: `Type_DateTime_Read`. One 12-byte `dateTimeNumber`. `SizeOfTag` is ignored.
pub fn read_date_time(io: &mut dyn IoHandler) -> Result<DateTime> {
    read_date_time_number(io)
}

/// C: `Type_DateTime_Read`, `_Write`, `_Dup`, `_Free`. `struct tm` in C; calendar fields in Rust.
pub struct DateTimeType;

impl TagTypeHandler for DateTimeType {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::DATE_TIME
    }

    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::DateTime(read_date_time(io)?), 1))
    }

    /// C: `Type_DateTime_Write`. The six fields are written as u16 values.
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::DateTime(d) => write_date_time_number(io, d),
            _ => Err(wrong_value("dateTime")),
        }
    }

    /// C: `Type_DateTime_Dup` copies the `struct tm`. `n_items` is ignored.
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::DateTime(d) => Ok(TagValue::DateTime(*d)),
            _ => Err(wrong_value("dateTime")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// measurement
// ---------------------------------------------------------------------------------------------------------

/// C: `Type_Measurement_Read`. Observer u32, backing XYZ, geometry u32, flare s15Fixed16, illuminant u32.
/// `SizeOfTag` is ignored. The C memset to zero is covered by reading every field.
pub fn read_measurement(io: &mut dyn IoHandler) -> Result<MeasurementConditions> {
    let observer = read_u32(io)?;
    let backing = read_xyz(io)?;
    let geometry = read_u32(io)?;
    let flare = read_s15f16(io)?;
    let illuminant_type = read_u32(io)?;
    Ok(MeasurementConditions { observer, backing, geometry, flare, illuminant_type })
}

/// C: `Type_Measurement_Write`. Same field order as the reader.
pub fn write_measurement(io: &mut dyn IoHandler, m: &MeasurementConditions) -> Result<()> {
    write_u32(io, m.observer)?;
    write_xyz(io, &m.backing)?;
    write_u32(io, m.geometry)?;
    write_s15f16(io, m.flare)?;
    write_u32(io, m.illuminant_type)
}

/// C: `Type_Measurement_Read`, `_Write`, `_Dup`, `_Free`. The `measurementType` (ICC 6.4.25).
pub struct MeasurementType;

impl TagTypeHandler for MeasurementType {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::MEASUREMENT
    }

    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Measurement(read_measurement(io)?), 1))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Measurement(m) => write_measurement(io, m),
            _ => Err(wrong_value("measurement")),
        }
    }

    /// C: `Type_Measurement_Dup` copies the struct. `n_items` is ignored.
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Measurement(m) => Ok(TagValue::Measurement(*m)),
            _ => Err(wrong_value("measurement")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::io::{MemIo, NullIo};
    use crate::types::CieXyz;

    fn mem(bytes: &[u8]) -> MemIo {
        MemIo::open_read(bytes).unwrap()
    }

    #[test]
    fn s15_read_hand_values() {
        // 1.0 and -0.5 (0xFFFF8000)
        let mut io = mem(&[0, 1, 0, 0, 0xff, 0xff, 0x80, 0x00]);
        assert_eq!(read_s15f16_array(&mut io, 8).unwrap(), alloc::vec![1.0, -0.5]);
        // Trailing bytes are ignored: 7 bytes give one value.
        let mut io = mem(&[0, 1, 0, 0, 9, 9, 9]);
        assert_eq!(read_s15f16_array(&mut io, 7).unwrap(), alloc::vec![1.0]);
        // Fewer than four bytes is zero items, which fails.
        assert!(read_s15f16_array(&mut mem(&[0, 1, 0, 0]), 3).is_err());
        // A short data run fails.
        assert!(read_s15f16_array(&mut mem(&[0, 1, 0, 0]), 8).is_err());
    }

    #[test]
    fn u16f16_read_and_write_hand_values() {
        // 0x00000001 is 1/65536, 0x00018000 is 1.5.
        let mut io = mem(&[0, 0, 0, 1, 0, 0x01, 0x80, 0x00]);
        assert_eq!(read_u16f16_array(&mut io, 8).unwrap(), alloc::vec![1.0 / 65536.0, 1.5]);

        let mut sink = MemIo::open_write(4).unwrap();
        write_u16f16_array(&mut sink, &[1.5]).unwrap();
        assert_eq!(sink.into_data(), alloc::vec![0x00, 0x01, 0x80, 0x00]);

        // Rounding is floor(v * 65536 + 0.5): 0.5 / 65536 rounds up to one unit.
        assert_eq!(u16f16_encode(0.5 / 65536.0), 1);
        assert_eq!(u16f16_encode(0.49 / 65536.0), 0);
        // Out-of-range inputs saturate (DIVERGENCE(types-scalars-2)).
        assert_eq!(u16f16_encode(-1.0), 0);
        assert_eq!(u16f16_encode(70000.0), u32::MAX);
    }

    #[test]
    fn s15_write_hand_values() {
        let mut sink = MemIo::open_write(8).unwrap();
        write_s15f16_array(&mut sink, &[-0.5, 2.0]).unwrap();
        assert_eq!(sink.into_data(), alloc::vec![0xff, 0xff, 0x80, 0x00, 0x00, 0x02, 0x00, 0x00]);
    }

    #[test]
    fn signature_round_trip() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: 0x0400_0000 };
        let mut sink = MemIo::open_write(4).unwrap();
        SignatureType.write(&cx, &mut sink, &TagValue::Signature(0x5859_5A20), 1).unwrap();
        let bytes = sink.into_data();
        assert_eq!(bytes, alloc::vec![b'X', b'Y', b'Z', b' ']);
        let (v, n) = SignatureType.read(&cx, &mut mem(&bytes), 0).unwrap();
        assert_eq!(n, 1);
        assert!(matches!(v, TagValue::Signature(0x5859_5A20)));
        assert!(SignatureType.read(&cx, &mut mem(&bytes[..3]), 0).is_err());
        assert!(SignatureType.dup(&TagValue::Signature(1), 0).is_err());
        assert!(SignatureType.dup(&TagValue::Signature(1), 2).is_err());
        assert!(matches!(SignatureType.dup(&TagValue::Signature(7), 1), Ok(TagValue::Signature(7))));
    }

    #[test]
    fn data_size_rules() {
        // SizeOfTag < 4 fails.
        assert!(read_data(&mut mem(&[0, 0, 0]), 3).is_err());
        // SizeOfTag == 4 is a flag and no data.
        let d = read_data(&mut mem(&[0, 0, 0, 7]), 4).unwrap();
        assert_eq!((d.flag, d.data.len()), (7, 0));
        // Data longer than INT_MAX fails before allocating.
        assert!(read_data(&mut mem(&[0, 0, 0, 0, 0]), 0x8000_0004).is_err());
        // Short data fails.
        assert!(read_data(&mut mem(&[0, 0, 0, 1, 2]), 8).is_err());
        // Write: flag, then all bytes.
        let mut sink = MemIo::open_write(6).unwrap();
        write_data(&mut sink, &IccData { flag: 1, data: alloc::vec![9, 8] }).unwrap();
        assert_eq!(sink.into_data(), alloc::vec![0, 0, 0, 1, 9, 8]);
    }

    #[test]
    fn date_time_and_measurement_round_trip() {
        let d = DateTime { year: 2026, month: 11, day: 30, hours: 9, minutes: 46, seconds: 5 };
        let mut sink = MemIo::open_write(12).unwrap();
        write_date_time_number(&mut sink, &d).unwrap();
        let bytes = sink.into_data();
        assert_eq!(bytes, alloc::vec![0x07, 0xea, 0, 11, 0, 30, 0, 9, 0, 46, 0, 5]);
        assert_eq!(read_date_time(&mut mem(&bytes)).unwrap(), d);

        let m = MeasurementConditions {
            observer: 1,
            backing: CieXyz { X: 0.0, Y: 0.5, Z: 0.0 },
            geometry: 2,
            flare: 0.25,
            illuminant_type: 3,
        };
        let mut sink = MemIo::open_write(36).unwrap();
        write_measurement(&mut sink, &m).unwrap();
        assert_eq!(sink.tell(), 28);
        let bytes = sink.into_data()[..28].to_vec();
        let back = read_measurement(&mut mem(&bytes)).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn handler_signatures_and_wrong_variants() {
        assert_eq!(S15Fixed16Type.signature(), TagTypeSig::S15_FIXED16_ARRAY);
        assert_eq!(U16Fixed16Type.signature(), TagTypeSig::U16_FIXED16_ARRAY);
        assert_eq!(SignatureType.signature(), TagTypeSig::SIGNATURE);
        assert_eq!(DataType.signature(), TagTypeSig::DATA);
        assert_eq!(DateTimeType.signature(), TagTypeSig::DATE_TIME);
        assert_eq!(MeasurementType.signature(), TagTypeSig::MEASUREMENT);

        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: 0x0400_0000 };
        let wrong = TagValue::Signature(0);
        assert!(S15Fixed16Type.write(&cx, &mut NullIo::new(), &wrong, 0).is_err());
        assert!(U16Fixed16Type.dup(&wrong, 0).is_err());
        assert!(DataType.write(&cx, &mut NullIo::new(), &wrong, 0).is_err());
        assert!(DateTimeType.dup(&wrong, 0).is_err());
        assert!(MeasurementType.write(&cx, &mut NullIo::new(), &wrong, 0).is_err());
    }

    #[test]
    fn f64_array_count_rules() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: 0x0400_0000 };
        let v = TagValue::F64Array(alloc::vec![1.0, 2.0, 3.0]);
        // Dup of a prefix. Zero items fails.
        assert!(matches!(S15Fixed16Type.dup(&v, 2), Ok(TagValue::F64Array(ref a)) if a == &[1.0, 2.0]));
        assert!(S15Fixed16Type.dup(&v, 0).is_err());
        // Writing more items than the array holds is refused.
        assert!(U16Fixed16Type.write(&cx, &mut NullIo::new(), &v, 4).is_err());
        // Read count is SizeOfTag / 4 with the array returned as is.
        let (val, n) = S15Fixed16Type.read(&cx, &mut mem(&[0, 0, 0, 2, 0, 0, 0, 3]), 8).unwrap();
        assert_eq!(n, 2);
        assert!(matches!(val, TagValue::F64Array(ref a) if a == &[2.0 / 65536.0, 3.0 / 65536.0]));
    }
}
