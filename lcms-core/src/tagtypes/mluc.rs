//! `multiLocalizedUnicodeType` ('mluc') handler. C: `Type_MLU_Read/Write/Dup/Free` (src/cmstypes.c).
//!
//! The C code never calls `Tell`: every offset in the record is relative to the start of the type base
//! (8 bytes before the `count` field), and the string pool is read sequentially right after the directory.
//! So the same functions serve both the tag handler and the dictionary's embedded MLU (the "phantom
//! 8-byte base" convention): the caller only has to position `io` at the `count` field and pass the
//! `size_of_tag` it would give the C reader.
use crate::alloc_util::{check_alloc_size, try_vec};
use crate::context::Context;
use crate::error::{signal_error, ErrorCode, Result};
use crate::io::codec::{read_u16, read_u32, write_u16, write_u32};
use crate::io::IoHandler;
use crate::named::{Mlu, MluEntry};
use crate::sig::TagTypeSig;
use crate::tagtypes::common::{read_wchar_array, write_wchar_array};
use crate::tagtypes::{HandlerCx, TagTypeHandler, TagValue};

/// Size of the `_cmsTagBase` type header (C: `sizeof(_cmsTagBase)`).
const TAG_BASE_SIZE: u32 = 8;

/// C: `Type_MLU_Read` (src/cmstypes.c). `size_of_tag` is the tag size as passed by the tag reader
/// (it is only used as an upper bound for the string offsets, as in C).
///
/// FIDELITY: all u32 arithmetic of the C code (header size, offset/length overflow checks, the
/// `size_t` -> `cmsUInt32Number` truncations of the wchar conversions) is reproduced with wrapping ops.
/// A pool whose byte size is not a multiple of 4 keeps `floor(size / 4)` wide chars (C zero-fills the
/// last partial wchar, which no Rust accessor can observe).
pub fn read_mlu(ctx: &Context, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<Mlu> {
    let count = read_u32(io)?;
    let rec_len = read_u32(io)?;
    if rec_len != 12 {
        return Err(signal_error(
            ctx,
            ErrorCode::UnknownExtension,
            "multiLocalizedUnicodeType of len != 12 is not supported.",
        ));
    }

    let mut mlu = Mlu::alloc(count);
    let size_of_header = count.wrapping_mul(12).wrapping_add(TAG_BASE_SIZE);
    let mut largest_position = 0u32;

    for _ in 0..count {
        let language = read_u16(io)?;
        let country = read_u16(io)?;
        let len = read_u32(io)?;
        let offset = read_u32(io)?;

        // Offset must be even because it indexes a block of UTF-16 chars.
        if offset & 1 != 0 {
            return Err(cms_err!(CorruptionDetected, "MLU: odd string offset"));
        }
        if offset < size_of_header.wrapping_add(8) {
            return Err(cms_err!(CorruptionDetected, "MLU: string offset inside the directory"));
        }
        if offset.wrapping_add(len) < len || offset.wrapping_add(len) > size_of_tag.wrapping_add(8) {
            return Err(cms_err!(CorruptionDetected, "MLU: string exceeds the tag"));
        }

        let begin = offset.wrapping_sub(size_of_header).wrapping_sub(8);
        // Adjust to wchar_t elements (size_t arithmetic truncated to u32 on assignment).
        mlu.entries.push(MluEntry {
            language,
            country,
            off: ((begin as u64 * 4) / 2) as u32,
            len: ((len as u64 * 4) / 2) as u32,
        });

        let end = begin.wrapping_add(len);
        if end > largest_position {
            largest_position = end;
        }
    }

    let pool_bytes = ((largest_position as u64 * 4) / 2) as u32;
    if pool_bytes != 0 {
        if pool_bytes & 1 != 0 {
            return Err(cms_err!(CorruptionDetected, "MLU: odd UTF-16 pool size"));
        }
        check_alloc_size(pool_bytes as usize)?;
        let n_wchar = pool_bytes / 4;
        // C fails inside the read; checking first avoids allocating for a pool the stream cannot hold.
        let remaining = io.reported_size().wrapping_sub(io.tell());
        if (n_wchar as u64) * 2 > remaining as u64 {
            return Err(cms_err!(Read, "MLU: string pool does not fit in the tag"));
        }
        let mut block = try_vec::<i32>(n_wchar as usize, crate::alloc_util::MAX_MEMORY_FOR_ALLOC)?;
        read_wchar_array(io, n_wchar, Some(&mut block))?;
        mlu.pool = block;
    }
    Ok(mlu)
}

/// C: `Type_MLU_Write` (src/cmstypes.c). `None` writes the empty placeholder (C: `Ptr == NULL`).
pub fn write_mlu(io: &mut dyn IoHandler, mlu: Option<&Mlu>) -> Result<()> {
    let Some(mlu) = mlu else {
        write_u32(io, 0)?;
        write_u32(io, 12)?;
        return Ok(());
    };

    let used = mlu.entries.len() as u32;
    write_u32(io, used)?;
    write_u32(io, 12)?;

    let header_size = used.wrapping_mul(12).wrapping_add(TAG_BASE_SIZE);
    for e in &mlu.entries {
        let len = ((e.len as u64 * 2) / 4) as u32;
        let offset = (((e.off as u64 * 2) / 4) as u32).wrapping_add(header_size).wrapping_add(8);
        write_u16(io, e.language)?;
        write_u16(io, e.country)?;
        write_u32(io, len)?;
        write_u32(io, offset)?;
    }
    write_wchar_array(io, &mlu.pool)
}

/// C: `Type_MLU_Dup` (src/cmstypes.c). `cmsMLUdup` yields NULL for an MLU with an empty pool, which the
/// type layer reports as failure.
pub fn dup_mlu(mlu: &Mlu) -> Result<Mlu> {
    mlu.dup().ok_or_else(|| cms_err!(Range, "MLU duplicate failed (empty pool)"))
}

/// Handler for `cmsSigMultiLocalizedUnicodeType`. `Type_MLU_Free` is `Drop`.
pub struct MluHandler;

impl TagTypeHandler for MluHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::MULTI_LOCALIZED_UNICODE
    }

    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Mlu(read_mlu(cx.ctx, io, size_of_tag)?), 1))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Mlu(m) => write_mlu(io, Some(m)),
            _ => Err(cms_err!(Range, "MLU handler given a non-MLU value")),
        }
    }

    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Mlu(m) => Ok(TagValue::Mlu(dup_mlu(m)?)),
            _ => Err(cms_err!(Range, "MLU handler given a non-MLU value")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    fn ctx() -> Context {
        Context::default()
    }

    fn sample() -> Mlu {
        let mut m = Mlu::alloc(2);
        assert!(m.set_ascii(b"en", b"US", b"Hello"));
        assert!(m.set_wide(b"fr", b"FR", &[0x48, 0x1f600, 0xe9]));
        m
    }

    #[test]
    fn round_trip() {
        let m = sample();
        let mut io = MemIo::open_write(512).unwrap();
        write_mlu(&mut io, Some(&m)).unwrap();
        let data = io.into_data();
        let mut rd = MemIo::open_read(&data).unwrap();
        // data includes the zero padding of the write buffer; use the used size as tag size.
        let back = read_mlu(&ctx(), &mut rd, data.len() as u32).unwrap();
        assert_eq!(back.entries.len(), 2);
        let mut buf = [0u8; 16];
        assert_eq!(back.get_ascii(b"en", b"US", Some(&mut buf)), 6);
        assert_eq!(&buf[..6], b"Hello\0");
    }

    #[test]
    fn placeholder_and_bad_reclen() {
        let mut io = MemIo::open_write(16).unwrap();
        write_mlu(&mut io, None).unwrap();
        assert_eq!(&io.data()[..8], &[0, 0, 0, 0, 0, 0, 0, 12]);
        let mut rd = MemIo::open_read(&[0, 0, 0, 1, 0, 0, 0, 8]).unwrap();
        assert!(read_mlu(&ctx(), &mut rd, 8).is_err());
        // empty MLU: count 0 reads fine
        let mut rd = MemIo::open_read(&[0, 0, 0, 0, 0, 0, 0, 12]).unwrap();
        let m = read_mlu(&ctx(), &mut rd, 8).unwrap();
        assert!(m.entries.is_empty() && m.pool.is_empty());
        assert!(dup_mlu(&m).is_err());
    }
}
