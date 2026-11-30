//! Helpers of the dictionary tag type (`cmsSigDictType`): the offset/size directory columns and the
//! wide string / MLU element readers and writers. C: the `_cmsDICelem` / `_cmsDICarray` section of
//! src/cmstypes.c (all `static`). Unit: types-dict-elems. Consumed by `tagtypes::dict`.
//!
//! Mapping: a column is `Option<DicElem>` (C: `Offsets != NULL`); `FreeElem` / `FreeArray` are `Drop`.
//! `wchar_t*` strings are `Option<Vec<WChar>>` (`None` = NULL), without terminator and cut at the
//! first NUL, which is what the later `DupWcs` of the C reader observes. `self` (the type handler,
//! used only for its context) becomes the `&Context`.
use alloc::vec::Vec;

use crate::alloc_util::{try_vec, MAX_MEMORY_FOR_ALLOC};
use crate::context::Context;
use crate::error::Result;
use crate::io::codec::{read_u32, write_u32};
use crate::io::IoHandler;
use crate::named::codec::WChar;
use crate::named::Mlu;
use crate::tagtypes::common::{read_wchar_array, write_wchar_array};
use crate::tagtypes::mluc::{read_mlu, write_mlu};

/// Size of the `_cmsTagBase` header, `sizeof(_cmsTagBase)`.
pub const TAG_BASE_SIZE: u32 = 8;

/// C: `_cmsDICelem`. One column of the directory: `count` offsets and `count` sizes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DicElem {
    pub offsets: Vec<u32>,
    pub sizes: Vec<u32>,
}

/// C: `_cmsDICarray`. `None` columns are the ones `AllocArray` did not allocate.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DicArray {
    pub name: Option<DicElem>,
    pub value: Option<DicElem>,
    pub display_name: Option<DicElem>,
    pub display_value: Option<DicElem>,
}

/// C: `AllocElem`. Zero-filled column. `count == 0` fails, as `_cmsCalloc(.., 0, ..)` returns NULL.
pub fn alloc_elem(count: u32) -> Result<DicElem> {
    if count == 0 {
        return Err(cms_err!(Range, "dictionary column of 0 entries"));
    }
    let offsets = try_vec::<u32>(count as usize, MAX_MEMORY_FOR_ALLOC)?;
    let sizes = try_vec::<u32>(count as usize, MAX_MEMORY_FOR_ALLOC)?;
    Ok(DicElem { offsets, sizes })
}

/// C: `AllocArray`. Columns depend on the record length: Name and Value always, DisplayName when
/// `length > 16`, DisplayValue when `length > 24`.
///
/// FIDELITY: `FreeElem` / `FreeArray` are `Drop`; on error everything allocated so far is dropped.
pub fn alloc_array(count: u32, length: u32) -> Result<DicArray> {
    let mut a = DicArray::default();
    a.name = Some(alloc_elem(count)?);
    a.value = Some(alloc_elem(count)?);
    if length > 16 {
        a.display_name = Some(alloc_elem(count)?);
    }
    if length > 24 {
        a.display_value = Some(alloc_elem(count)?);
    }
    Ok(a)
}

fn missing_column() -> crate::error::Error {
    cms_err!(CorruptionDetected, "dictionary column not allocated")
}

/// C: `ReadOneElem`. An offset of zero is preserved, others get `base_offset` added (u32 wrapping).
pub fn read_one_elem(io: &mut dyn IoHandler, e: &mut DicElem, i: u32, base_offset: u32) -> Result<()> {
    let i = i as usize;
    let off = read_u32(io)?;
    let size = read_u32(io)?;
    *e.offsets.get_mut(i).ok_or_else(|| cms_err!(Range, "dictionary index"))? = off;
    e.sizes[i] = size;
    if off > 0 {
        e.offsets[i] = off.wrapping_add(base_offset);
    }
    Ok(())
}

/// C: `ReadOffsetArray`. `size_of_tag` is the remaining signed tag size; it is updated only on success.
pub fn read_offset_array(
    io: &mut dyn IoHandler,
    a: &mut DicArray,
    count: u32,
    length: u32,
    base_offset: u32,
    size_of_tag: &mut i32,
) -> Result<()> {
    let mut left = *size_of_tag;
    for i in 0..count {
        if left < 16 {
            return Err(cms_err!(CorruptionDetected, "dictionary directory exceeds the tag"));
        }
        left -= 16;
        read_one_elem(io, a.name.as_mut().ok_or_else(missing_column)?, i, base_offset)?;
        read_one_elem(io, a.value.as_mut().ok_or_else(missing_column)?, i, base_offset)?;
        if length > 16 {
            if left < 8 {
                return Err(cms_err!(CorruptionDetected, "dictionary directory exceeds the tag"));
            }
            left -= 8;
            read_one_elem(io, a.display_name.as_mut().ok_or_else(missing_column)?, i, base_offset)?;
        }
        if length > 24 {
            if left < 8 {
                return Err(cms_err!(CorruptionDetected, "dictionary directory exceeds the tag"));
            }
            left -= 8;
            read_one_elem(io, a.display_value.as_mut().ok_or_else(missing_column)?, i, base_offset)?;
        }
    }
    *size_of_tag = left;
    Ok(())
}

/// C: `WriteOneElem`.
pub fn write_one_elem(io: &mut dyn IoHandler, e: &DicElem, i: u32) -> Result<()> {
    let i = i as usize;
    let (o, s) = match (e.offsets.get(i), e.sizes.get(i)) {
        (Some(o), Some(s)) => (*o, *s),
        _ => return Err(cms_err!(Range, "dictionary index")),
    };
    write_u32(io, o)?;
    write_u32(io, s)
}

/// C: `WriteOffsetArray`.
pub fn write_offset_array(io: &mut dyn IoHandler, a: &DicArray, count: u32, length: u32) -> Result<()> {
    for i in 0..count {
        write_one_elem(io, a.name.as_ref().ok_or_else(missing_column)?, i)?;
        write_one_elem(io, a.value.as_ref().ok_or_else(missing_column)?, i)?;
        if length > 16 {
            write_one_elem(io, a.display_name.as_ref().ok_or_else(missing_column)?, i)?;
        }
        if length > 24 {
            write_one_elem(io, a.display_value.as_ref().ok_or_else(missing_column)?, i)?;
        }
    }
    Ok(())
}

/// C: `ReadOneWChar`. Offset 0 is the undefined string (`None`). Otherwise seeks to the offset and reads
/// `size / 2` UTF-16 units (more than 0x7ffff fails); the result is cut at the first NUL.
pub fn read_one_wchar(io: &mut dyn IoHandler, e: &DicElem, i: u32) -> Result<Option<Vec<WChar>>> {
    let i = i as usize;
    let (off, size) = match (e.offsets.get(i), e.sizes.get(i)) {
        (Some(o), Some(s)) => (*o, *s),
        _ => return Err(cms_err!(Range, "dictionary index")),
    };
    if off == 0 {
        return Ok(None);
    }
    io.seek(off)?;
    let n_chars = size / 2;
    if n_chars > 0x7ffff {
        return Err(cms_err!(CorruptionDetected, "dictionary string too long"));
    }
    let mut buf = try_vec::<WChar>(n_chars as usize + 1, MAX_MEMORY_FOR_ALLOC)?;
    read_wchar_array(io, n_chars, Some(&mut buf[..n_chars as usize]))?;
    let len = mywcslen(&buf);
    buf.truncate(len as usize);
    Ok(Some(buf))
}

/// C: `mywcslen` (cmstypes.c). Length up to the first NUL, or the slice length when there is none.
pub fn mywcslen(s: &[WChar]) -> u32 {
    s.iter().position(|&c| c == 0).unwrap_or(s.len()) as u32
}

/// C: `WriteOneWChar`. Records offset (relative to `base_offset`) and size of the written string;
/// `None` records 0/0 and writes nothing. Writes up to the first NUL of `wcstr`.
pub fn write_one_wchar(
    io: &mut dyn IoHandler,
    e: &mut DicElem,
    i: u32,
    wcstr: Option<&[WChar]>,
    base_offset: u32,
) -> Result<()> {
    let i = i as usize;
    let before = io.tell();
    if i >= e.offsets.len() || i >= e.sizes.len() {
        return Err(cms_err!(Range, "dictionary index"));
    }
    e.offsets[i] = before.wrapping_sub(base_offset);
    let Some(s) = wcstr else {
        e.sizes[i] = 0;
        e.offsets[i] = 0;
        return Ok(());
    };
    let n = mywcslen(s) as usize;
    write_wchar_array(io, &s[..n])?;
    e.sizes[i] = io.tell().wrapping_sub(before);
    Ok(())
}

/// C: `ReadOneMLUC`. `None` when offset or size is 0, otherwise seeks and reads an MLU of `size` bytes.
pub fn read_one_mluc(ctx: &Context, io: &mut dyn IoHandler, e: &DicElem, i: u32) -> Result<Option<Mlu>> {
    let i = i as usize;
    let (off, size) = match (e.offsets.get(i), e.sizes.get(i)) {
        (Some(o), Some(s)) => (*o, *s),
        _ => return Err(cms_err!(Range, "dictionary index")),
    };
    if off == 0 || size == 0 {
        return Ok(None);
    }
    io.seek(off)?;
    read_mlu(ctx, io, size).map(Some)
}

/// C: `WriteOneMLUC`. `e` is `None` for a column that was not allocated: the MLU bytes are still
/// written but nothing is recorded (the bug-compatible `e->Offsets == NULL` path of C).
///
/// DIVERGENCE(types-dict-elems): with `mlu == None` and an absent column C dereferences NULL
/// (`e->Sizes[i] = 0`); here nothing happens. That combination is never reached by `Type_Dictionary_Write`.
pub fn write_one_mluc(
    io: &mut dyn IoHandler,
    e: Option<&mut DicElem>,
    i: u32,
    mlu: Option<&Mlu>,
    base_offset: u32,
) -> Result<()> {
    let i = i as usize;
    let Some(m) = mlu else {
        if let Some(e) = e {
            if i >= e.offsets.len() || i >= e.sizes.len() {
                return Err(cms_err!(Range, "dictionary index"));
            }
            e.sizes[i] = 0;
            e.offsets[i] = 0;
        }
        return Ok(());
    };
    let before = io.tell();
    let mut e = e;
    if let Some(e) = e.as_deref_mut() {
        *e.offsets.get_mut(i).ok_or_else(|| cms_err!(Range, "dictionary index"))? =
            before.wrapping_sub(base_offset);
    }
    write_mlu(io, Some(m))?;
    if let Some(e) = e {
        *e.sizes.get_mut(i).ok_or_else(|| cms_err!(Range, "dictionary index"))? =
            io.tell().wrapping_sub(before);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    #[test]
    fn alloc_columns_follow_length() {
        assert!(alloc_array(0, 16).is_err());
        let a = alloc_array(2, 24).unwrap();
        assert!(a.display_name.is_some() && a.display_value.is_none());
        let a = alloc_array(2, 32).unwrap();
        assert!(a.display_value.is_some());
    }

    #[test]
    fn wchar_roundtrip_and_null() {
        let mut io = MemIo::open_write(64).unwrap();
        let mut e = alloc_elem(2).unwrap();
        write_one_wchar(&mut io, &mut e, 0, Some(&[65, 66, 0, 67]), 0).unwrap();
        write_one_wchar(&mut io, &mut e, 1, None, 0).unwrap();
        assert_eq!((e.offsets.clone(), e.sizes.clone()), (alloc::vec![0, 0], alloc::vec![4, 0]));
        // offset 0 is "undefined", so rebase the first string
        e.offsets[0] = 0;
        let mut rd = MemIo::open_read(&[0, 0, 0, 65, 0, 66]).unwrap();
        e.offsets[0] = 2;
        assert_eq!(read_one_wchar(&mut rd, &e, 0).unwrap(), Some(alloc::vec![65, 66]));
        assert_eq!(read_one_wchar(&mut rd, &e, 1).unwrap(), None);
    }
}
