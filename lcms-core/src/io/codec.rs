//! ICC wire-format codec (PLAN 3.3): big-endian primitives, the tag type base, 4-byte alignment, date/time
//! numbers, the pure part of `_cmsGetTime` and `_cmsIOPrintf`. Unit: io-codec.
//!
//! C: src/cmsplugin.c. The reference build is little-endian with `CMS_USE_BIG_ENDIAN` undefined, so each C byte
//! swap turns big-endian ICC data into host values. Rust always uses `from_be_bytes`/`to_be_bytes`, which give
//! the same values on any host.
//!
//! Errors: the C primitives return `cmsBool` and log nothing. Rust returns `Err` with the handler's error for a
//! short read or write, and `ErrorCode::CorruptionDetected` for a value C rejects. Reads are exact and advance
//! the position the same way C does: a failed read leaves the position where the handler leaves it.

use super::IoHandler;
use crate::error::{Error, ErrorCode, Result};
use crate::fixed;
use crate::sig::TagTypeSig;
use crate::types::{CieXyz, DateTime};
use alloc::vec::Vec;
use core::num::FpCategory;

/// On-disk size of `cmsDateTimeNumber`: six big-endian u16 fields (year, month, day, hours, minutes, seconds).
pub const DATE_TIME_NUMBER_SIZE: usize = 12;
/// On-disk size of `_cmsTagBase`: the type signature followed by four reserved bytes.
pub const TAG_BASE_SIZE: usize = 8;
/// On-disk size of `cmsEncodedXYZNumber`: three big-endian s15Fixed16 values.
pub const ENCODED_XYZ_SIZE: usize = 12;
/// C: `_cmsIOPrintf` formats into `Buffer[2048]` with `vsnprintf(Buffer, 2047, ...)`. A result of 2047 bytes or
/// more is a failure.
pub const IO_PRINTF_LIMIT: usize = 2047;

/// C: the `Value` of `_cmsReadFloat32Number`'s range filter: `*n > 1E+20 || *n < -1E+20`.
const FLOAT32_LIMIT: f64 = 1e20;

fn corrupt(msg: &'static str) -> Error {
    Error::new(ErrorCode::CorruptionDetected, msg)
}

fn be_u16(b: &[u8], off: usize) -> u16 {
    u16::from_be_bytes([b[off], b[off + 1]])
}

fn be_u32(b: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

/// C: `_cmsReadUInt8Number`
pub fn read_u8(io: &mut dyn IoHandler) -> Result<u8> {
    let mut b = [0u8; 1];
    io.read(&mut b)?;
    Ok(b[0])
}

/// C: `_cmsReadUInt16Number`
pub fn read_u16(io: &mut dyn IoHandler) -> Result<u16> {
    let mut b = [0u8; 2];
    io.read(&mut b)?;
    Ok(be_u16(&b, 0))
}

/// C: `_cmsReadUInt16Array` with a non-NULL `Array`. Reads `out.len()` values one at a time, as C does, so a
/// short read leaves the same partial output and the same position.
pub fn read_u16_array(io: &mut dyn IoHandler, out: &mut [u16]) -> Result<()> {
    for v in out.iter_mut() {
        *v = read_u16(io)?;
    }
    Ok(())
}

/// C: `_cmsReadUInt16Array` with a NULL `Array`. Reads and discards `n` values, one at a time.
pub fn skip_u16_array(io: &mut dyn IoHandler, n: u32) -> Result<()> {
    for _ in 0..n {
        read_u16(io)?;
    }
    Ok(())
}

/// C: `_cmsReadUInt32Number`
pub fn read_u32(io: &mut dyn IoHandler) -> Result<u32> {
    let mut b = [0u8; 4];
    io.read(&mut b)?;
    Ok(be_u32(&b, 0))
}

/// C: `_cmsReadUInt64Number`
pub fn read_u64(io: &mut dyn IoHandler) -> Result<u64> {
    let mut b = [0u8; 8];
    io.read(&mut b)?;
    Ok(u64::from_be_bytes(b))
}

/// C: `_cmsReadFloat32Number`. The value is accepted only when it is zero or normal and within `+-1e20`.
///
/// The bound is compared as a double, as in C (`*n > 1E+20` promotes `*n` to double). `1e20f32` is
/// `100000002004087734272`, which is above the bound, so it is rejected. NaN, infinities and subnormals are
/// rejected. C stores the value before it validates, but every C caller checks the result and stops on failure,
/// so this returns only the accepted value.
pub fn read_f32(io: &mut dyn IoHandler) -> Result<f32> {
    let v = f32::from_bits(read_u32(io)?);
    let d = v as f64;
    if d > FLOAT32_LIMIT || d < -FLOAT32_LIMIT {
        return Err(corrupt("float32 value out of range"));
    }
    match v.classify() {
        FpCategory::Zero | FpCategory::Normal => Ok(v),
        _ => Err(corrupt("float32 value is not zero or normal")),
    }
}

/// C: `_cmsRead15Fixed16Number`. Returns the s15Fixed16 value as a double.
pub fn read_s15f16(io: &mut dyn IoHandler) -> Result<f64> {
    Ok(fixed::s15f16_to_double(read_u32(io)? as i32))
}

/// C: `_cmsReadXYZNumber`. One 12-byte read, then three s15Fixed16 values.
pub fn read_xyz(io: &mut dyn IoHandler) -> Result<CieXyz> {
    let mut b = [0u8; ENCODED_XYZ_SIZE];
    io.read(&mut b)?;
    Ok(CieXyz {
        X: fixed::s15f16_to_double(be_u32(&b, 0) as i32),
        Y: fixed::s15f16_to_double(be_u32(&b, 4) as i32),
        Z: fixed::s15f16_to_double(be_u32(&b, 8) as i32),
    })
}

/// C: `_cmsWriteUInt8Number`
pub fn write_u8(io: &mut dyn IoHandler, n: u8) -> Result<()> {
    io.write(&[n])
}

/// C: `_cmsWriteUInt16Number`
pub fn write_u16(io: &mut dyn IoHandler, n: u16) -> Result<()> {
    io.write(&n.to_be_bytes())
}

/// C: `_cmsWriteUInt16Array`. Writes one value at a time, as C does.
pub fn write_u16_array(io: &mut dyn IoHandler, data: &[u16]) -> Result<()> {
    for &v in data {
        write_u16(io, v)?;
    }
    Ok(())
}

/// C: `_cmsWriteUInt32Number`
pub fn write_u32(io: &mut dyn IoHandler, n: u32) -> Result<()> {
    io.write(&n.to_be_bytes())
}

/// C: `_cmsWriteUInt64Number` (C takes a pointer; Rust takes the value).
pub fn write_u64(io: &mut dyn IoHandler, n: u64) -> Result<()> {
    io.write(&n.to_be_bytes())
}

/// C: `_cmsWriteFloat32Number`. Writes the raw bits, with no validation and no NaN canonicalisation.
pub fn write_f32(io: &mut dyn IoHandler, n: f32) -> Result<()> {
    io.write(&n.to_bits().to_be_bytes())
}

/// C: `_cmsWrite15Fixed16Number`. The value goes through `double_to_s15f16` (C `_cmsDoubleTo15Fixed16`).
pub fn write_s15f16(io: &mut dyn IoHandler, n: f64) -> Result<()> {
    io.write(&(fixed::double_to_s15f16(n) as u32).to_be_bytes())
}

/// C: `_cmsWriteXYZNumber`. One 12-byte write. Returns the write's result, as C does.
pub fn write_xyz(io: &mut dyn IoHandler, xyz: &CieXyz) -> Result<()> {
    let mut b = [0u8; ENCODED_XYZ_SIZE];
    b[0..4].copy_from_slice(&(fixed::double_to_s15f16(xyz.X) as u32).to_be_bytes());
    b[4..8].copy_from_slice(&(fixed::double_to_s15f16(xyz.Y) as u32).to_be_bytes());
    b[8..12].copy_from_slice(&(fixed::double_to_s15f16(xyz.Z) as u32).to_be_bytes());
    io.write(&b)
}

/// C: `_cmsReadTypeBase`. Reads the 8-byte tag base and returns its signature. C returns 0 on a short read,
/// which is indistinguishable from a real zero signature there. Rust reports the short read as `Err`.
pub fn read_type_base(io: &mut dyn IoHandler) -> Result<TagTypeSig> {
    let mut b = [0u8; TAG_BASE_SIZE];
    io.read(&mut b)?;
    Ok(TagTypeSig(be_u32(&b, 0)))
}

/// C: `_cmsWriteTypeBase`. Writes the signature and four zero reserved bytes.
pub fn write_type_base(io: &mut dyn IoHandler, sig: TagTypeSig) -> Result<()> {
    let mut b = [0u8; TAG_BASE_SIZE];
    b[0..4].copy_from_slice(&sig.0.to_be_bytes());
    io.write(&b)
}

/// C: `At`, `NextAligned` and `BytesToNextAlignedPos` in `_cmsReadAlignment` and `_cmsWriteAlignment`. Uses
/// the C `_cmsALIGNLONG` truncated to 32 bits. The result is always 0 to 3.
fn bytes_to_aligned(at: u32) -> u32 {
    (fixed::align_long(at as usize) as u32).wrapping_sub(at)
}

/// C: `_cmsReadAlignment`. Reads and discards the padding that brings the position to a 4-byte boundary.
pub fn read_alignment(io: &mut dyn IoHandler) -> Result<()> {
    let pad = bytes_to_aligned(io.tell());
    if pad == 0 {
        return Ok(());
    }
    if pad > 4 {
        return Err(Error::new(ErrorCode::Range, "alignment padding out of range"));
    }
    let mut b = [0u8; 4];
    io.read(&mut b[..pad as usize])
}

/// C: `_cmsWriteAlignment`. Writes zero padding up to the next 4-byte boundary.
pub fn write_alignment(io: &mut dyn IoHandler) -> Result<()> {
    let pad = bytes_to_aligned(io.tell());
    if pad == 0 {
        return Ok(());
    }
    if pad > 4 {
        return Err(Error::new(ErrorCode::Range, "alignment padding out of range"));
    }
    io.write(&[0u8; 4][..pad as usize])
}

/// C: `_cmsDecodeDateTimeNumber`. `src` is the on-disk `cmsDateTimeNumber`, six big-endian u16 fields.
///
/// The C result is a `struct tm` (year minus 1900, month minus one). `DateTime` keeps calendar values, so the
/// fields map one to one. No validation, as in C: a month of 0 stays 0.
pub fn decode_date_time_number(src: &[u8; DATE_TIME_NUMBER_SIZE]) -> DateTime {
    DateTime {
        year: be_u16(src, 0),
        month: be_u16(src, 2),
        day: be_u16(src, 4),
        hours: be_u16(src, 6),
        minutes: be_u16(src, 8),
        seconds: be_u16(src, 10),
    }
}

/// C: `_cmsEncodeDateTimeNumber`. The fields are already u16 in `DateTime`, so the C truncating casts are
/// no-ops here.
pub fn encode_date_time_number(src: &DateTime) -> [u8; DATE_TIME_NUMBER_SIZE] {
    let mut b = [0u8; DATE_TIME_NUMBER_SIZE];
    let fields = [src.year, src.month, src.day, src.hours, src.minutes, src.seconds];
    for (i, f) in fields.iter().enumerate() {
        b[2 * i..2 * i + 2].copy_from_slice(&f.to_be_bytes());
    }
    b
}

/// Reads one `cmsDateTimeNumber` (C: a 12-byte `Read` followed by `_cmsDecodeDateTimeNumber`).
pub fn read_date_time_number(io: &mut dyn IoHandler) -> Result<DateTime> {
    let mut b = [0u8; DATE_TIME_NUMBER_SIZE];
    io.read(&mut b)?;
    Ok(decode_date_time_number(&b))
}

/// Writes one `cmsDateTimeNumber` (C: `_cmsEncodeDateTimeNumber` followed by a 12-byte `Write`).
pub fn write_date_time_number(io: &mut dyn IoHandler, d: &DateTime) -> Result<()> {
    io.write(&encode_date_time_number(d))
}

/// Days since 1970-01-01 to (year, month, day) in the proleptic Gregorian calendar (Howard Hinnant's
/// `civil_from_days`). Exact for all `i64` day counts within the calendar range used here.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// The pure part of C `_cmsGetTime`: UTC calendar fields of a Unix time, as `gmtime` computes them.
///
/// Returns `None` when the year does not fit `DateTime` (0 to 65535). C's `gmtime` succeeds for negative years,
/// which `DateTime` cannot hold. Time values from `time(NULL)` are always in range.
pub fn unix_to_datetime(secs: i64) -> Option<DateTime> {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    if !(0..=65_535).contains(&y) {
        return None;
    }
    Some(DateTime {
        year: y as u16,
        month: m as u16,
        day: d as u16,
        hours: (rem / 3600) as u16,
        minutes: ((rem % 3600) / 60) as u16,
        seconds: (rem % 60) as u16,
    })
}

/// C: `_cmsIOPrintf`. `text` is the output that C's `vsnprintf` would produce. Format it with `cfmt` for C
/// number formats. C rejects output of 2047 bytes or more (nothing is written), then replaces every `,` before
/// the first NUL with `.` (the C comma scan stops at a NUL), then writes the whole text.
pub fn io_printf(io: &mut dyn IoHandler, text: &[u8]) -> Result<()> {
    if text.len() >= IO_PRINTF_LIMIT {
        return Err(Error::new(ErrorCode::Range, "formatted text of 2047 bytes or more"));
    }
    let scan_end = text.iter().position(|&b| b == 0).unwrap_or(text.len());
    let mut buf: Vec<u8> = text.to_vec();
    for b in &mut buf[..scan_end] {
        if *b == b',' {
            *b = b'.';
        }
    }
    io.write(&buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::{MemIo, NullIo};

    fn mem(bytes: &[u8]) -> MemIo {
        MemIo::open_read(bytes).unwrap()
    }

    #[test]
    fn big_endian_reads() {
        let mut io = mem(&[0x12, 0x34, 0x56, 0x78, 0x9A, 0xBC, 0xDE, 0xF0]);
        assert_eq!(read_u8(&mut io).unwrap(), 0x12);
        assert_eq!(read_u16(&mut io).unwrap(), 0x3456);
        assert_eq!(read_u32(&mut io).unwrap(), 0x789A_BCDE);
        assert_eq!(io.tell(), 7);
        // One byte is left, so a 2-byte read fails and does not advance.
        assert!(read_u16(&mut io).is_err());
        assert_eq!(io.tell(), 7);
        assert_eq!(read_u8(&mut io).unwrap(), 0xF0);
        assert_eq!(io.tell(), 8);
    }

    #[test]
    fn u64_and_array_reads() {
        let mut io = mem(&[0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0, 1, 0, 2, 0xFF, 0xFF]);
        assert_eq!(read_u64(&mut io).unwrap(), 0x0102_0304_0506_0708);
        let mut out = [0u16; 2];
        read_u16_array(&mut io, &mut out).unwrap();
        assert_eq!(out, [1, 2]);
        skip_u16_array(&mut io, 1).unwrap();
        assert_eq!(io.tell(), 14);
        // Partial array read: the first element is stored, the second fails.
        let mut io = mem(&[0, 7, 0]);
        let mut out = [0u16; 2];
        assert!(read_u16_array(&mut io, &mut out).is_err());
        assert_eq!(out, [7, 0]);
        assert_eq!(io.tell(), 2);
    }

    #[test]
    fn float32_acceptance_rules() {
        let ok = |bits: u32| read_f32(&mut mem(&bits.to_be_bytes()));
        assert_eq!(ok(1.0f32.to_bits()).unwrap(), 1.0);
        assert_eq!(ok(0).unwrap().to_bits(), 0);
        assert_eq!(ok(0x8000_0000).unwrap().to_bits(), 0x8000_0000);
        assert!(ok(0x7F80_0000).is_err(), "+inf");
        assert!(ok(0xFF80_0000).is_err(), "-inf");
        assert!(ok(0x7FC0_0000).is_err(), "NaN");
        assert!(ok(0x0000_0001).is_err(), "smallest subnormal");
        assert!(ok(0x007F_FFFF).is_err(), "largest subnormal");
        assert!(ok(0x0080_0000).is_ok(), "smallest normal");
        // 1e20f32 is 100000002004087734272, above the double bound 1e20, so it is rejected.
        let b = 1e20f32.to_bits();
        assert!(ok(b).is_err());
        assert!(ok(b - 1).is_ok(), "the float just below 1e20 is accepted");
        assert!(ok((-1e20f32).to_bits()).is_err());
        assert!(ok((-1e20f32).to_bits() - 1).is_ok());
    }

    #[test]
    fn fixed_point_reads_and_writes() {
        let mut io = mem(&[0x00, 0x01, 0x80, 0x00, 0xFF, 0xFF, 0x80, 0x00]);
        assert_eq!(read_s15f16(&mut io).unwrap(), 1.5);
        assert_eq!(read_s15f16(&mut io).unwrap(), -0.5);

        let mut sink = MemIo::open_write(4).unwrap();
        write_s15f16(&mut sink, 1.0).unwrap();
        assert_eq!(sink.into_data(), [0x00, 0x01, 0x00, 0x00]);

        // floor(v * 65536 + 0.5): half a unit rounds up, minus half a unit rounds to 0.
        let mut sink = MemIo::open_write(8).unwrap();
        write_s15f16(&mut sink, 0.5 / 65536.0).unwrap();
        write_s15f16(&mut sink, -0.5 / 65536.0).unwrap();
        assert_eq!(sink.into_data(), [0, 0, 0, 1, 0, 0, 0, 0]);
    }

    #[test]
    fn xyz_round_trip() {
        let xyz = CieXyz { X: 0.9642, Y: 1.0, Z: 0.8249 };
        let mut sink = MemIo::open_write(12).unwrap();
        write_xyz(&mut sink, &xyz).unwrap();
        let bytes = sink.into_data();
        assert_eq!(&bytes[4..8], &[0x00, 0x01, 0x00, 0x00]);
        let got = read_xyz(&mut mem(&bytes)).unwrap();
        assert_eq!(got.Y, 1.0);
        assert!((got.X - 0.9642).abs() < 1.0 / 65536.0);
        assert!((got.Z - 0.8249).abs() < 1.0 / 65536.0);
        // A 12-byte write into a 4-byte block truncates and still succeeds.
        let mut short = MemIo::open_write(4).unwrap();
        assert!(write_xyz(&mut short, &xyz).is_ok());
        assert_eq!(short.tell(), 4);
    }

    #[test]
    fn type_base_read_write() {
        let mut sink = MemIo::open_write(8).unwrap();
        write_type_base(&mut sink, TagTypeSig::from_bytes(*b"XYZ ")).unwrap();
        assert_eq!(sink.into_data(), [b'X', b'Y', b'Z', b' ', 0, 0, 0, 0]);
        // Reserved bytes are ignored on read.
        let sig = read_type_base(&mut mem(&[b'c', b'u', b'r', b'v', 9, 9, 9, 9])).unwrap();
        assert_eq!(sig, TagTypeSig::from_bytes(*b"curv"));
        assert!(read_type_base(&mut mem(&[0u8; 7])).is_err());
    }

    #[test]
    fn alignment_pads_to_four() {
        // Position 1 needs three bytes of padding, and a read consumes them.
        let mut io = mem(&[0u8; 8]);
        io.seek(1).unwrap();
        read_alignment(&mut io).unwrap();
        assert_eq!(io.tell(), 4);
        // Already aligned: nothing happens.
        read_alignment(&mut io).unwrap();
        assert_eq!(io.tell(), 4);
        // Not enough bytes left: the read fails and the position stays.
        let mut io = mem(&[0u8; 3]);
        io.seek(2).unwrap();
        assert!(read_alignment(&mut io).is_err());
        assert_eq!(io.tell(), 2);

        let mut sink = NullIo::new();
        sink.seek(5).unwrap();
        write_alignment(&mut sink).unwrap();
        assert_eq!(sink.tell(), 8);
        assert_eq!(sink.used_space(), 8);
    }

    #[test]
    fn alignment_wraps_like_c_at_the_top_of_the_range() {
        // C computes _cmsALIGNLONG in 32-bit arithmetic: 0xFFFFFFFD pads by 3 and 0xFFFFFFFF pads by 1.
        assert_eq!(bytes_to_aligned(0xFFFF_FFFD), 3);
        assert_eq!(bytes_to_aligned(0xFFFF_FFFF), 1);
        assert_eq!(bytes_to_aligned(0xFFFF_FFFC), 0);
        // The NULL handler refuses a padding write that would pass 0xFFFFFFFF, as C does.
        let mut sink = NullIo::new();
        sink.seek(0xFFFF_FFFD).unwrap();
        assert!(write_alignment(&mut sink).is_err());
        assert_eq!(sink.tell(), 0xFFFF_FFFD);
    }

    #[test]
    fn date_time_decode_and_encode() {
        // 2022-11-30 13:05:09 as six big-endian u16 fields.
        let raw = [0x07, 0xE6, 0x00, 0x0B, 0x00, 0x1E, 0x00, 0x0D, 0x00, 0x05, 0x00, 0x09];
        let d = decode_date_time_number(&raw);
        assert_eq!(d, DateTime { year: 2022, month: 11, day: 30, hours: 13, minutes: 5, seconds: 9 });
        assert_eq!(encode_date_time_number(&d), raw);
        // A zero month is kept as is (C gives tm_mon = -1).
        let zero = decode_date_time_number(&[0u8; 12]);
        assert_eq!(zero.month, 0);
        assert_eq!(encode_date_time_number(&zero), [0u8; 12]);
    }

    #[test]
    fn date_time_io_round_trip() {
        let d = DateTime { year: 1999, month: 12, day: 31, hours: 23, minutes: 59, seconds: 58 };
        let mut sink = MemIo::open_write(12).unwrap();
        write_date_time_number(&mut sink, &d).unwrap();
        assert_eq!(read_date_time_number(&mut mem(&sink.into_data())).unwrap(), d);
    }

    #[test]
    fn unix_time_known_values() {
        let d =
            |y, m, dd, h, mi, s| DateTime { year: y, month: m, day: dd, hours: h, minutes: mi, seconds: s };
        assert_eq!(unix_to_datetime(0), Some(d(1970, 1, 1, 0, 0, 0)));
        assert_eq!(unix_to_datetime(-1), Some(d(1969, 12, 31, 23, 59, 59)));
        assert_eq!(unix_to_datetime(951_782_400), Some(d(2000, 2, 29, 0, 0, 0)));
        assert_eq!(unix_to_datetime(951_827_696), Some(d(2000, 2, 29, 12, 34, 56)));
        assert_eq!(unix_to_datetime(4_107_542_400), Some(d(2100, 3, 1, 0, 0, 0)));
        // Year 0 is valid, year -1 is not representable.
        assert_eq!(unix_to_datetime(-62_167_219_200), Some(d(0, 1, 1, 0, 0, 0)));
        assert_eq!(unix_to_datetime(-62_167_219_201), None);
    }

    #[test]
    fn printf_comma_and_limit() {
        let mut sink = MemIo::open_write(16).unwrap();
        io_printf(&mut sink, b"1,5 a,b\x00,x").unwrap();
        // The comma scan stops at the NUL, so the comma after it is kept, but the write covers the whole text.
        assert_eq!(sink.tell(), 10);
        assert_eq!(&sink.into_data()[..10], b"1.5 a.b\x00,x");

        let mut sink = MemIo::open_write(4096).unwrap();
        let ok = [b'a'; 2046];
        io_printf(&mut sink, &ok).unwrap();
        assert_eq!(sink.tell(), 2046);
        let too_long = [b'a'; 2047];
        assert!(io_printf(&mut sink, &too_long).is_err());
        assert_eq!(sink.tell(), 2046, "a rejected printf writes nothing");
    }
}
