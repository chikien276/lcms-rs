//! Shared helpers of the tag-type handlers (C: the first part of src/cmstypes.c).
//!
//! The handler trait, `HandlerCx` and the `TagValue` enum live in the parent module. This file holds the
//! UTF-16 <-> `wchar_t` I/O helpers and the generic position-table reader/writer that later handlers
//! (profile sequence, MPE) build on. All of them are `static` in C; they are reachable from tests only
//! through the shim TU `lcms-diff/c/shim_cmstypes.c`.
//!
//! `wchar_t` is 4 bytes and signed in the reference build (`WChar = i32`), so only the
//! `sizeof(wchar_t) == 4` branches of the C code are ported.
use crate::alloc_util::try_calloc;
use crate::error::Result;
use crate::io::codec::{read_u16, read_u32, skip_u16_array, write_u16, write_u32};
use crate::io::IoHandler;
use crate::named::codec::WChar;

/// C: `is_surrogate`. `uc - 0xd800u < 2048u` with u32 wrapping.
#[inline]
pub fn is_surrogate(uc: u32) -> bool {
    uc.wrapping_sub(0xd800) < 2048
}

/// C: `is_high_surrogate`
#[inline]
pub fn is_high_surrogate(uc: u32) -> bool {
    (uc & 0xffff_fc00) == 0xd800
}

/// C: `is_low_surrogate`
#[inline]
pub fn is_low_surrogate(uc: u32) -> bool {
    (uc & 0xffff_fc00) == 0xdc00
}

/// C: `surrogate_to_utf32`, with u32 wrapping arithmetic.
#[inline]
pub fn surrogate_to_utf32(high: u32, low: u32) -> u32 {
    (high << 10).wrapping_add(low).wrapping_sub(0x35f_dc00)
}

/// C: `convert_utf16_to_utf32`. `n` is a C `cmsInt32Number`: a negative count reads nothing.
///
/// FIDELITY: a surrogate as the last requested unit consumes one extra `u16` from the stream; an unpaired
/// or mis-ordered surrogate fails after consuming its follower; output slots past the written ones are
/// left untouched (callers pass zeroed buffers). C writes through a raw pointer; if `output` is too short
/// for the decoded characters this returns a `Range` error instead of overflowing (the C callers always
/// size it for `n` units, which is enough because every output char uses at least one unit).
pub fn convert_utf16_to_utf32(io: &mut dyn IoHandler, mut n: i32, output: &mut [WChar]) -> Result<()> {
    let mut o = 0usize;
    while n > 0 {
        let uc = read_u16(io)? as u32;
        n -= 1;
        let ch = if !is_surrogate(uc) {
            uc
        } else {
            let low = read_u16(io)? as u32;
            n -= 1;
            if is_high_surrogate(uc) && is_low_surrogate(low) {
                surrogate_to_utf32(uc, low)
            } else {
                return Err(cms_err!(CorruptionDetected, "Corrupted UTF-16 string"));
            }
        };
        let slot = output.get_mut(o).ok_or_else(|| cms_err!(Range, "wchar output buffer too short"))?;
        *slot = ch as WChar;
        o += 1;
    }
    Ok(())
}

/// C: `_cmsReadWCharArray`. Reads `n` UTF-16 units into `array` (decoding surrogate pairs), or skips
/// `n` units when `array` is `None`.
pub fn read_wchar_array(io: &mut dyn IoHandler, n: u32, array: Option<&mut [WChar]>) -> Result<()> {
    match array {
        // `n` is converted to `cmsInt32Number` by the C call, hence the wrapping cast.
        Some(out) => convert_utf16_to_utf32(io, n as i32, out),
        None => skip_u16_array(io, n),
    }
}

/// C: `_cmsWriteWCharArray` (`sizeof(wchar_t) == 4` branch), `n == array.len()`.
///
/// FIDELITY: characters outside the BMP, surrogate code points and negative values are written as `'?'`
/// (no surrogate pairs are emitted).
pub fn write_wchar_array(io: &mut dyn IoHandler, array: &[WChar]) -> Result<()> {
    for &v in array {
        let out =
            if (v as u32 & !0xFFFF) == 0 && !(0xD800..=0xDFFF).contains(&v) { v as u16 } else { b'?' as u16 };
        write_u16(io, out)?;
    }
    Ok(())
}

/// C: `ReadPositionTable` (ICC spec 4.3). Reads `count` (offset, size) pairs, then seeks to each
/// `offset + base_offset` and calls `element_fn(io, index, size)`; the callback replaces the C
/// `PositionTableEntryFn` plus `Cargo`.
///
/// FIDELITY: `count == 0` fails, as `_cmsCalloc(.., 0, ..)` returns NULL in C. The space check
/// `(ReportedSize - Tell) / 8 < Count` uses u32 wrapping arithmetic.
pub fn read_position_table<F>(
    io: &mut dyn IoHandler,
    count: u32,
    base_offset: u32,
    mut element_fn: F,
) -> Result<()>
where
    F: FnMut(&mut dyn IoHandler, u32, u32) -> Result<()>,
{
    let current = io.tell();
    if (io.reported_size().wrapping_sub(current) / 8) < count {
        return Err(cms_err!(Read, "Position table does not fit in the tag"));
    }

    // C allocates two u32 arrays of `count` items; zero items is an allocation failure.
    let _ = try_calloc(count, 4)?;
    let mut offsets = alloc::vec![0u32; count as usize];
    let mut sizes = alloc::vec![0u32; count as usize];

    for i in 0..count as usize {
        offsets[i] = read_u32(io)?;
        sizes[i] = read_u32(io)?;
        offsets[i] = offsets[i].wrapping_add(base_offset);
    }

    for i in 0..count as usize {
        io.seek(offsets[i])?;
        element_fn(io, i as u32, sizes[i])?;
    }
    Ok(())
}

/// C: `WritePositionTable`. Writes a zeroed directory of `count` pairs, calls `element_fn(io, index,
/// size_of_tag)` for each element while recording its offset (relative to `base_offset`, u32 wrapping)
/// and size, then seeks back and patches the directory. Needs a seekable `io`.
///
/// FIDELITY: `count == 0` fails, as in C (`_cmsCalloc` of zero items returns NULL).
pub fn write_position_table<F>(
    io: &mut dyn IoHandler,
    size_of_tag: u32,
    count: u32,
    base_offset: u32,
    mut element_fn: F,
) -> Result<()>
where
    F: FnMut(&mut dyn IoHandler, u32, u32) -> Result<()>,
{
    let _ = try_calloc(count, 4)?;
    let mut offsets = alloc::vec![0u32; count as usize];
    let mut sizes = alloc::vec![0u32; count as usize];

    let directory_pos = io.tell();
    for _ in 0..count {
        write_u32(io, 0)?;
        write_u32(io, 0)?;
    }

    for i in 0..count as usize {
        let before = io.tell();
        offsets[i] = before.wrapping_sub(base_offset);
        element_fn(io, i as u32, size_of_tag)?;
        sizes[i] = io.tell().wrapping_sub(before);
    }

    let current = io.tell();
    io.seek(directory_pos)?;
    for i in 0..count as usize {
        write_u32(io, offsets[i])?;
        write_u32(io, sizes[i])?;
    }
    io.seek(current)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    fn be16(v: &[u16]) -> alloc::vec::Vec<u8> {
        v.iter().flat_map(|x| x.to_be_bytes()).collect()
    }

    #[test]
    fn surrogates() {
        assert!(is_surrogate(0xd800) && is_surrogate(0xdfff));
        assert!(!is_surrogate(0xd7ff) && !is_surrogate(0xe000));
        assert!(is_high_surrogate(0xd83d) && is_low_surrogate(0xde00));
        assert_eq!(surrogate_to_utf32(0xd83d, 0xde00), 0x1f600);
    }

    #[test]
    fn read_pairs_and_extra_unit() {
        let mut io = MemIo::open_read(&be16(&[0x41, 0xd83d, 0xde00, 0x42])).unwrap();
        let mut out = [0 as WChar; 4];
        read_wchar_array(&mut io, 4, Some(&mut out)).unwrap();
        assert_eq!(out, [0x41, 0x1f600, 0x42, 0]);
        // last unit a high surrogate: reads one more
        let mut io = MemIo::open_read(&be16(&[0x41, 0xd83d, 0xde00, 0x42])).unwrap();
        let mut out = [0 as WChar; 2];
        read_wchar_array(&mut io, 2, Some(&mut out)).unwrap();
        assert_eq!(out, [0x41, 0x1f600]);
        assert_eq!(io.tell(), 6);
        // lone low surrogate fails
        let mut io = MemIo::open_read(&be16(&[0xdc00, 0x41])).unwrap();
        assert!(read_wchar_array(&mut io, 2, Some(&mut out)).is_err());
        // skip
        let mut io = MemIo::open_read(&be16(&[1, 2, 3])).unwrap();
        read_wchar_array(&mut io, 2, None).unwrap();
        assert_eq!(io.tell(), 4);
    }

    #[test]
    fn write_lossy() {
        let mut io = MemIo::open_write(16).unwrap();
        write_wchar_array(&mut io, &[0x41, 0x1f600, 0xd800, -1, 0xffff]).unwrap();
        assert_eq!(&io.data()[..10], &be16(&[0x41, 0x3f, 0x3f, 0x3f, 0xffff])[..]);
    }

    #[test]
    fn position_table_round_trip() {
        let mut io = MemIo::open_write(256).unwrap();
        write_u32(&mut io, 0xdead).unwrap();
        write_position_table(&mut io, 7, 3, 4, |io, i, sz| {
            assert_eq!(sz, 7);
            for _ in 0..=i {
                write_u32(io, i + 1)?;
            }
            Ok(())
        })
        .unwrap();
        let data = io.into_data();
        let mut rd = MemIo::open_read(&data).unwrap();
        rd.seek(4).unwrap();
        let mut seen = alloc::vec::Vec::new();
        read_position_table(&mut rd, 3, 4, |io, i, sz| {
            seen.push((i, sz, read_u32(io)?));
            Ok(())
        })
        .unwrap();
        assert_eq!(seen, [(0, 4, 1), (1, 8, 2), (2, 12, 3)]);
        assert!(read_position_table(&mut rd, 0, 0, |_, _, _| Ok(())).is_err());
    }
}
