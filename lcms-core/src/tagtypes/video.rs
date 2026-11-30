//! Tag types `cicp` (`VideoSignalType`) and `MHC2` (Microsoft's HDR matrix and tone curves). C: the
//! `Type_VideoSignal_*`, `SetIdentity`, `CloseEnough`, `IsIdentity`, `Type_MHC2_*`, `WriteDoubles` and
//! `ReadDoublesAt` functions of src/cmstypes.c.
//!
//! Unit: types-cicp-mhc2. `Free` is `Drop`. `Dup` is a copy for `cicp` and an element-wise copy for `MHC2`.
use super::{HandlerCx, TagTypeHandler, TagValue};
use crate::alloc_util::{try_vec, MAX_MEMORY_FOR_ALLOC};
use crate::error::Result;
use crate::io::codec::{read_s15f16, read_u32, read_u8, write_s15f16, write_u32, write_u8};
use crate::io::IoHandler;
use crate::math::fabs;
use crate::sig::TagTypeSig;
use crate::types::{Mhc2, VideoSignalType};
use alloc::vec::Vec;

/// C: `_cmsTagBase` is 8 bytes (signature plus 4 reserved bytes). The MHC2 offsets are relative to the start
/// of this base, and the handler is entered after the base has been read or written.
const TAG_BASE_SIZE: u32 = 8;

/// C: the `CurveEntries > 4096` check in `Type_MHC2_Read`.
pub const MHC2_MAX_CURVE_ENTRIES: u32 = 4096;

/// C: `sizeof(cmsVideoSignalType)` as read from disk (four u8 fields).
const VIDEO_SIGNAL_SIZE: u32 = 4;

/// C: `cmsSigS15Fixed16ArrayType` (`sf32`), the element signature written before each MHC2 curve.
const SF32_SIG: TagTypeSig = TagTypeSig::S15_FIXED16_ARRAY;

/// C: `CloseEnough`'s `1.0 / 65535.0` tolerance.
const CLOSE_ENOUGH: f64 = 1.0 / 65535.0;

/// Wrong payload kind passed to a writer or `dup`. C has no equivalent (the `void*` is trusted).
fn bad_payload() -> crate::error::Error {
    cms_err!(Internal, "tag value has the wrong payload for this tag type")
}

/// C: `Type_VideoSignal_Read`. The payload is exactly four bytes; any other `SizeOfTag` fails without
/// reading.
pub fn type_video_signal_read(io: &mut dyn IoHandler, size_of_tag: u32) -> Result<VideoSignalType> {
    if size_of_tag != VIDEO_SIGNAL_SIZE {
        return Err(cms_err!(Range, "cicp tag must be 4 bytes, found {}", size_of_tag));
    }
    let colour_primaries = read_u8(io)?;
    let transfer_characteristics = read_u8(io)?;
    let matrix_coefficients = read_u8(io)?;
    let video_full_range_flag = read_u8(io)?;
    Ok(VideoSignalType {
        colour_primaries,
        transfer_characteristics,
        matrix_coefficients,
        video_full_range_flag,
    })
}

/// C: `Type_VideoSignal_Write`. Writes the four fields in order.
pub fn type_video_signal_write(io: &mut dyn IoHandler, v: &VideoSignalType) -> Result<()> {
    write_u8(io, v.colour_primaries)?;
    write_u8(io, v.transfer_characteristics)?;
    write_u8(io, v.matrix_coefficients)?;
    write_u8(io, v.video_full_range_flag)
}

/// C: `Type_VideoSignal_Dup` (a `memcpy` of the struct). `Clone` covers it, and `Free` is `Drop`.
pub fn type_video_signal_dup(v: &VideoSignalType) -> VideoSignalType {
    *v
}

/// C: `cicp` handler (`cmsSigVideoSignalType`).
pub struct VideoSignalHandler;

impl TagTypeHandler for VideoSignalHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::CICP
    }
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        type_video_signal_read(io, size_of_tag).map(|v| (TagValue::VideoSignal(v), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::VideoSignal(s) => type_video_signal_write(io, s),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::VideoSignal(s) => Ok(TagValue::VideoSignal(type_video_signal_dup(s))),
            _ => Err(bad_payload()),
        }
    }
}

/// C: `SetIdentity`. Fills the 3x4 matrix with the identity (the fourth column is zero).
pub fn set_identity(m: &mut [[f64; 4]; 3]) {
    *m = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];
}

/// C: `CloseEnough`. `fabs(b - a) < 1.0 / 65535.0`. NaN is never close.
pub fn close_enough(a: f64, b: f64) -> bool {
    fabs(b - a) < CLOSE_ENOUGH
}

/// C: `IsIdentity`. True when every element of the 3x4 matrix is within `CLOSE_ENOUGH` of the identity.
/// Used by the writer to decide whether the matrix is stored at all.
pub fn is_identity(m: &[[f64; 4]; 3]) -> bool {
    let mut identity = [[0.0f64; 4]; 3];
    set_identity(&mut identity);
    for i in 0..3 {
        for j in 0..4 {
            if !close_enough(m[i][j], identity[i][j]) {
                return false;
            }
        }
    }
    true
}

/// C: `Type_MHC2_Dup`. A deep copy of the three curves and the matrix.
///
/// FIDELITY: C duplicates each curve with `_cmsDupMem(size = 0)`, which returns NULL, so a value with zero
/// curve entries fails to duplicate. This port keeps that failure.
pub fn type_mhc2_dup(m: &Mhc2) -> Result<Mhc2> {
    if m.curve_entries == 0 {
        return Err(cms_err!(Range, "cannot duplicate an MHC2 tag with zero curve entries"));
    }
    Ok(m.clone())
}

/// C: `WriteDoubles`. Writes the first `values.len()` values as s15Fixed16 numbers.
fn write_doubles(io: &mut dyn IoHandler, values: &[f64]) -> Result<()> {
    for &v in values {
        write_s15f16(io, v)?;
    }
    Ok(())
}

/// C: `ReadDoublesAt`. Seeks to `at`, reads `out.len()` s15Fixed16 numbers, then seeks back to the position
/// it started from. The restore happens only on success; a failure leaves the handle wherever it stopped.
fn read_doubles_at(io: &mut dyn IoHandler, at: u32, out: &mut [f64]) -> Result<()> {
    let current = io.tell();
    io.seek(at)?;
    for v in out.iter_mut() {
        *v = read_s15f16(io)?;
    }
    io.seek(current)
}

/// C: `Type_MHC2_Read`. The handler is entered with the reader just after the 8-byte tag base, so the base
/// is `tell() - 8` with u32 wrapping. `SizeOfTag` is not checked, as in C.
///
/// Fails for `CurveEntries` above 4096, and also for zero entries: C allocates the curves with
/// `_cmsCalloc(0, 8)`, which returns NULL.
pub fn type_mhc2_read(io: &mut dyn IoHandler) -> Result<Mhc2> {
    let base = io.tell().wrapping_sub(TAG_BASE_SIZE);
    let curve_entries = read_u32(io)?;
    if curve_entries > MHC2_MAX_CURVE_ENTRIES {
        return Err(cms_err!(Range, "MHC2 curve entries {} exceed 4096", curve_entries));
    }
    if curve_entries == 0 {
        return Err(cms_err!(Range, "MHC2 tag has no curve entries"));
    }
    let n = curve_entries as usize;
    let mut red_curve = try_vec::<f64>(n, MAX_MEMORY_FOR_ALLOC)?;
    let mut green_curve = try_vec::<f64>(n, MAX_MEMORY_FOR_ALLOC)?;
    let mut blue_curve = try_vec::<f64>(n, MAX_MEMORY_FOR_ALLOC)?;

    let min_luminance = read_s15f16(io)?;
    let peak_luminance = read_s15f16(io)?;

    let matrix_offset = read_u32(io)?;
    let offset_red = read_u32(io)?;
    let offset_green = read_u32(io)?;
    let offset_blue = read_u32(io)?;

    let mut xyz2xyz_matrix = [[0.0f64; 4]; 3];
    if matrix_offset == 0 {
        set_identity(&mut xyz2xyz_matrix);
    } else {
        let mut flat = [0.0f64; 12];
        read_doubles_at(io, base.wrapping_add(matrix_offset), &mut flat)?;
        for (k, v) in flat.iter().enumerate() {
            xyz2xyz_matrix[k / 4][k % 4] = *v;
        }
    }

    // The offset points at the `sf32` signature and the reserved word, which are skipped (8 bytes).
    read_doubles_at(io, base.wrapping_add(offset_red).wrapping_add(8), &mut red_curve)?;
    read_doubles_at(io, base.wrapping_add(offset_green).wrapping_add(8), &mut green_curve)?;
    read_doubles_at(io, base.wrapping_add(offset_blue).wrapping_add(8), &mut blue_curve)?;

    Ok(Mhc2 {
        curve_entries,
        red_curve,
        green_curve,
        blue_curve,
        min_luminance,
        peak_luminance,
        xyz2xyz_matrix,
    })
}

/// C: `Type_MHC2_Write`.
///
/// The layout is: entries, min and peak luminance, four placeholder offsets, then the matrix (only when it is
/// not identical to the identity within `CLOSE_ENOUGH`), then the three curves, each preceded by an `sf32`
/// signature and a reserved word. The offsets are back-patched at the end.
///
/// The final stream position is the end of the placeholder block (`tables_pos + 16`), not the end of the data.
/// C does not seek back after patching the offsets, so this port leaves the position the same way.
pub fn type_mhc2_write(io: &mut dyn IoHandler, m: &Mhc2) -> Result<()> {
    let n = m.curve_entries as usize;
    // DIVERGENCE(types-cicp-mhc2): C writes `CurveEntries` values from each curve array without checking
    // the array length (out-of-bounds read when a curve is shorter). This port returns Err instead.
    if m.red_curve.len() < n || m.green_curve.len() < n || m.blue_curve.len() < n {
        return Err(cms_err!(Range, "MHC2 curve is shorter than curve_entries {}", m.curve_entries));
    }
    let base = io.tell().wrapping_sub(TAG_BASE_SIZE);

    write_u32(io, m.curve_entries)?;
    write_s15f16(io, m.min_luminance)?;
    write_s15f16(io, m.peak_luminance)?;

    let tables_pos = io.tell();
    for _ in 0..4 {
        write_u32(io, 0)?;
    }

    let matrix_offset = if is_identity(&m.xyz2xyz_matrix) {
        0
    } else {
        let off = io.tell().wrapping_sub(base);
        for row in m.xyz2xyz_matrix.iter() {
            write_doubles(io, row)?;
        }
        off
    };

    let offset_red = io.tell().wrapping_sub(base);
    write_u32(io, SF32_SIG.0)?;
    write_u32(io, 0)?;
    write_doubles(io, &m.red_curve[..n])?;

    let offset_green = io.tell().wrapping_sub(base);
    write_u32(io, SF32_SIG.0)?;
    write_u32(io, 0)?;
    write_doubles(io, &m.green_curve[..n])?;

    let offset_blue = io.tell().wrapping_sub(base);
    write_u32(io, SF32_SIG.0)?;
    write_u32(io, 0)?;
    write_doubles(io, &m.blue_curve[..n])?;

    io.seek(tables_pos)?;
    write_u32(io, matrix_offset)?;
    write_u32(io, offset_red)?;
    write_u32(io, offset_green)?;
    write_u32(io, offset_blue)
}

/// C: `MHC2` handler (`cmsSigMHC2Type`).
pub struct Mhc2Handler;

impl TagTypeHandler for Mhc2Handler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::MHC2
    }
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        type_mhc2_read(io).map(|m| (TagValue::Mhc2(m), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Mhc2(m) => type_mhc2_write(io, m),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Mhc2(m) => type_mhc2_dup(m).map(TagValue::Mhc2),
            _ => Err(bad_payload()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    fn raw_mhc2(n: u32, min: i32, peak: i32, offs: [u32; 4], body: &[u8]) -> Vec<u8> {
        let mut b = alloc::vec![0u8; 8];
        b[0..4].copy_from_slice(b"MHC2");
        b.extend_from_slice(&n.to_be_bytes());
        b.extend_from_slice(&(min as u32).to_be_bytes());
        b.extend_from_slice(&(peak as u32).to_be_bytes());
        for o in offs {
            b.extend_from_slice(&o.to_be_bytes());
        }
        b.extend_from_slice(body);
        b
    }

    #[test]
    fn identity_test_tolerance() {
        let mut m = [[0.0f64; 4]; 3];
        set_identity(&mut m);
        assert!(is_identity(&m));
        m[2][3] = 1.0 / 65535.0;
        assert!(!is_identity(&m), "exactly 1/65535 is not closer than the tolerance");
        m[2][3] = 0.9 / 65535.0;
        assert!(is_identity(&m));
        m[0][0] = f64::NAN;
        assert!(!is_identity(&m));
    }

    #[test]
    fn video_signal_round_trip_bytes() {
        let v = VideoSignalType {
            colour_primaries: 9,
            transfer_characteristics: 16,
            matrix_coefficients: 9,
            video_full_range_flag: 1,
        };
        let mut w = MemIo::open_write(4).unwrap();
        type_video_signal_write(&mut w, &v).unwrap();
        assert_eq!(w.data(), &[9, 16, 9, 1]);
        let mut r = MemIo::open_read(w.data()).unwrap();
        assert_eq!(type_video_signal_read(&mut r, 4).unwrap(), v);
        let mut r2 = MemIo::open_read(&[1, 2, 3, 4]).unwrap();
        assert!(type_video_signal_read(&mut r2, 5).is_err());
        assert_eq!(r2.tell(), 0, "a wrong size fails without reading");
    }

    #[test]
    fn mhc2_read_rejects_zero_and_oversized_entries() {
        let mut io = MemIo::open_read(&raw_mhc2(0, 0, 0, [0; 4], &[0; 16])).unwrap();
        io.seek(8).unwrap();
        assert!(type_mhc2_read(&mut io).is_err());
        let mut io = MemIo::open_read(&raw_mhc2(4097, 0, 0, [0; 4], &[0; 16])).unwrap();
        io.seek(8).unwrap();
        assert!(type_mhc2_read(&mut io).is_err());
    }

    #[test]
    fn mhc2_write_identity_has_zero_matrix_offset_and_read_back() {
        let m = Mhc2 {
            curve_entries: 2,
            red_curve: alloc::vec![0.0, 1.0],
            green_curve: alloc::vec![0.5, 0.25],
            blue_curve: alloc::vec![2.0, -1.0],
            min_luminance: 0.5,
            peak_luminance: 1000.0,
            xyz2xyz_matrix: {
                let mut x = [[0.0; 4]; 3];
                set_identity(&mut x);
                x
            },
        };
        let mut w = MemIo::open_write(512).unwrap();
        w.write(&[0u8; 8]).unwrap();
        // tag base is at position 0, so the handler starts at 8
        type_mhc2_write(&mut w, &m).unwrap();
        let data = w.data();
        // Matrix offset is zero because the matrix is identity.
        assert_eq!(&data[8 + 4 + 8..8 + 4 + 8 + 4], &[0, 0, 0, 0]);
        // Final position is tables_pos + 16 = 8 + 12 + 16.
        assert_eq!(w.tell(), 8 + 12 + 16);
        let mut r = MemIo::open_read(data).unwrap();
        r.seek(8).unwrap();
        let back = type_mhc2_read(&mut r).unwrap();
        assert_eq!(back, m);
    }

    #[test]
    fn mhc2_write_rejects_short_curve() {
        let m = Mhc2 { curve_entries: 3, red_curve: alloc::vec![0.0, 1.0], ..Default::default() };
        let mut w = MemIo::open_write(512).unwrap();
        assert!(type_mhc2_write(&mut w, &m).is_err());
    }

    #[test]
    fn mhc2_dup_rejects_zero_entries() {
        assert!(type_mhc2_dup(&Mhc2::default()).is_err());
        let m = Mhc2 {
            curve_entries: 1,
            red_curve: alloc::vec![0.5],
            green_curve: alloc::vec![0.5],
            blue_curve: alloc::vec![0.5],
            ..Default::default()
        };
        assert_eq!(type_mhc2_dup(&m).unwrap(), m);
    }

    #[test]
    fn read_doubles_at_restores_position() {
        // 0x00010000 as s15Fixed16 is 1.0 and sits at offset 0.
        let body = [0u8, 1, 0, 0, 0, 0, 0, 0];
        let mut io = MemIo::open_read(&body).unwrap();
        io.seek(2).unwrap();
        let mut out = [0.0f64; 1];
        read_doubles_at(&mut io, 0, &mut out).unwrap();
        assert_eq!(out[0], 1.0);
        assert_eq!(io.tell(), 2, "the reader returns to where it was");
    }
}
