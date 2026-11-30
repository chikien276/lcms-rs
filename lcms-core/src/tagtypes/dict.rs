//! Tag type `dict` (`cmsSigDictType`). C: src/cmstypes.c, `Type_Dictionary_Read`, `Type_Dictionary_Write`,
//! `Type_Dictionary_Dup`, `Type_Dictionary_Free`. Unit: types-dictionary. The directory and element helpers
//! live in `dict_elems`.
//!
//! The payload is [`Dict`]. C `cmsDictAddEntry` prepends, so a read reverses the file order and a write walks
//! the list newest first (`Dict::iter`). `Free` is `Drop`; `Dup` is [`Dict::dup`].
use super::dict_elems::*;
use super::{HandlerCx, TagTypeHandler, TagValue};
use crate::error::Result;
use crate::io::codec::{read_u32, write_u32};
use crate::io::IoHandler;
use crate::named::Dict;
use crate::sig::TagTypeSig;

/// C: `Type_Dictionary_Read`. The type base was already consumed by the caller; `size_of_tag` is the size of
/// the tag payload.
pub fn type_dictionary_read(cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<Dict> {
    let mut signed_size = size_of_tag as i32;

    // Get actual position as a basis for element offsets
    let base_offset = io.tell().wrapping_sub(TAG_BASE_SIZE);

    // Get name-value record count
    signed_size = signed_size.wrapping_sub(4);
    if signed_size < 0 {
        return Err(cms_err!(CorruptionDetected, "dictionary: tag too small"));
    }
    let count = read_u32(io)?;

    // Get rec length
    signed_size = signed_size.wrapping_sub(4);
    if signed_size < 0 {
        return Err(cms_err!(CorruptionDetected, "dictionary: tag too small"));
    }
    let length = read_u32(io)?;

    // Check for valid lengths
    if length != 16 && length != 24 && length != 32 {
        return Err(cms_err!(UnknownExtension, "Unknown record length in dictionary '{}'", length));
    }

    // FIDELITY: C allocates the column arrays with the unvalidated Count and then fails in ReadOffsetArray
    // when the records do not fit in the tag. Rejecting early gives the same failure without a huge
    // allocation (matters on wasm32).
    if (count as u64) * (length as u64) > signed_size as u64 {
        return Err(cms_err!(CorruptionDetected, "dictionary directory exceeds the tag"));
    }

    let mut dict = Dict::alloc();

    // On depending on record size, create column arrays
    let mut a = alloc_array(count, length)?;

    // Read column arrays
    read_offset_array(io, &mut a, count, length, base_offset, &mut signed_size)?;

    // Seek to each element and read it
    for i in 0..count {
        let name = read_one_wchar(io, a.name.as_ref().expect("name column"), i)?;
        let value = read_one_wchar(io, a.value.as_ref().expect("value column"), i)?;

        let mut display_name = None;
        let mut display_value = None;
        if length > 16 {
            display_name = read_one_mluc(cx.ctx, io, a.display_name.as_ref().expect("display name column"), i)?;
        }
        if length > 24 {
            display_value =
                read_one_mluc(cx.ctx, io, a.display_value.as_ref().expect("display value column"), i)?;
        }

        let (Some(name), Some(value)) = (name, value) else {
            return Err(cms_err!(CorruptionDetected, "Bad dictionary Name/Value"));
        };
        if !dict.add_entry(&name, Some(&value), display_name.as_ref(), display_value.as_ref()) {
            return Err(cms_err!(Internal, "dictionary: cannot add entry"));
        }
    }
    Ok(dict)
}

/// C: `Type_Dictionary_Write`. The type base was already written by the caller.
///
/// FIDELITY: an empty dictionary fails: `AllocArray` -> `_cmsCalloc(0, ..)` returns NULL in this C library
/// (`Total == 0`), so the write (and the read of `Count == 0`) fails, as in C.
///
/// FIDELITY: `Length` is 16, plus 8 when any entry has a DisplayName, plus 8 when any has a DisplayValue.
/// With DisplayValues but no DisplayNames, `Length == 24` allocates the DisplayName column but not the
/// DisplayValue one, so the DisplayValue MLUs are written to the stream and never recorded in the directory
/// (bug-compatible with C).
pub fn type_dictionary_write(io: &mut dyn IoHandler, dict: &Dict) -> Result<()> {
    let base_offset = io.tell().wrapping_sub(TAG_BASE_SIZE);

    // Let's inspect the dictionary
    let mut count = 0u32;
    let (mut any_name, mut any_value) = (false, false);
    for p in dict.iter() {
        if p.display_name.is_some() {
            any_name = true;
        }
        if p.display_value.is_some() {
            any_value = true;
        }
        count += 1;
    }

    let mut length = 16;
    if any_name {
        length += 8;
    }
    if any_value {
        length += 8;
    }

    write_u32(io, count)?;
    write_u32(io, length)?;

    // Keep starting position of offsets table
    let directory_pos = io.tell();

    // Allocate offsets array
    let mut a = alloc_array(count, length)?;

    // Write a fake directory to be filled latter on
    write_offset_array(io, &a, count, length)?;

    // Write each element. Keep track of the size as well.
    for (i, p) in dict.iter().enumerate() {
        let i = i as u32;
        write_one_wchar(io, a.name.as_mut().expect("name column"), i, Some(&p.name), base_offset)?;
        write_one_wchar(io, a.value.as_mut().expect("value column"), i, p.value.as_deref(), base_offset)?;

        if p.display_name.is_some() {
            write_one_mluc(io, a.display_name.as_mut(), i, p.display_name.as_ref(), base_offset)?;
        }
        if p.display_value.is_some() {
            write_one_mluc(io, a.display_value.as_mut(), i, p.display_value.as_ref(), base_offset)?;
        }
    }

    // Write the directory
    let current_pos = io.tell();
    io.seek(directory_pos)?;
    write_offset_array(io, &a, count, length)?;
    io.seek(current_pos)?;
    Ok(())
}

/// C: `Type_Dictionary_Dup`, `cmsDictDup`. Note the copy has the reverse list order.
pub fn type_dictionary_dup(dict: &Dict) -> Dict {
    dict.dup()
}

/// Handler for `cmsSigDictType`. `Type_Dictionary_Free` is `Drop`.
pub struct DictionaryHandler;

fn bad_payload() -> crate::error::Error {
    cms_err!(Internal, "tag value is not a dictionary")
}

impl TagTypeHandler for DictionaryHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::DICT
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        type_dictionary_read(cx, io, size_of_tag).map(|d| (TagValue::Dict(d), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Dict(d) => type_dictionary_write(io, d),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Dict(d) => Ok(TagValue::Dict(type_dictionary_dup(d))),
            _ => Err(bad_payload()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;
    use crate::context::Context;
    use crate::io::codec::write_type_base;
    use crate::io::MemIo;
    use crate::named::codec::WChar;
    use crate::named::Mlu;

    fn w(s: &str) -> Vec<WChar> {
        s.chars().map(|c| c as WChar).collect()
    }

    fn mlu(s: &[u8]) -> Mlu {
        let mut m = Mlu::alloc(1);
        assert!(m.set_ascii(b"en", b"US", s));
        m
    }

    fn write_bytes(d: &Dict) -> Vec<u8> {
        let mut io = MemIo::open_write(4096).unwrap();
        write_type_base(&mut io, TagTypeSig::DICT).unwrap();
        type_dictionary_write(&mut io, d).unwrap();
        let n = io.tell() as usize;
        io.data()[..n].to_vec()
    }

    fn read_bytes(b: &[u8]) -> Result<Dict> {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: 0x0430_0000 };
        let mut io = MemIo::open_read(b).unwrap();
        io.seek(8).unwrap();
        type_dictionary_read(&cx, &mut io, b.len() as u32 - 8)
    }

    #[test]
    fn roundtrip_reverses_order() {
        let mut d = Dict::alloc();
        d.add_entry(&w("A"), Some(&w("1")), Some(&mlu(b"Aa")), None);
        d.add_entry(&w("B"), Some(&w("2")), None, Some(&mlu(b"Bb")));
        d.add_entry(&w("C"), Some(&[]), None, None);
        let r = read_bytes(&write_bytes(&d)).unwrap();
        let names: Vec<_> = r.iter().map(|e| e.name.clone()).collect();
        assert_eq!(names, alloc::vec![w("A"), w("B"), w("C")]);
    }

    #[test]
    fn empty_dict_fails_like_c() {
        let mut io = MemIo::open_write(64).unwrap();
        write_type_base(&mut io, TagTypeSig::DICT).unwrap();
        assert!(type_dictionary_write(&mut io, &Dict::alloc()).is_err());
        let mut b = [0u8; 16];
        b[..4].copy_from_slice(b"dict");
        b[15] = 16;
        assert!(read_bytes(&b).is_err());
    }

    #[test]
    fn display_value_only_is_unrecorded() {
        let mut d = Dict::alloc();
        d.add_entry(&w("A"), Some(&w("1")), None, Some(&mlu(b"x")));
        let r = read_bytes(&write_bytes(&d)).unwrap();
        let e = r.iter().next().unwrap();
        assert!(e.display_name.is_none() && e.display_value.is_none());
    }

    #[test]
    fn bad_length_and_missing_value_fail() {
        let mut d = Dict::alloc();
        d.add_entry(&w("A"), None, None, None);
        let mut b = write_bytes(&d);
        assert!(read_bytes(&b).is_err());
        b[15] = 20;
        assert!(read_bytes(&b).is_err());
    }

    #[test]
    fn handler_dup_and_payload_check() {
        let mut d = Dict::alloc();
        d.add_entry(&w("A"), Some(&w("1")), None, None);
        d.add_entry(&w("B"), Some(&w("2")), None, None);
        let v = DictionaryHandler.dup(&TagValue::Dict(d), 1).unwrap();
        let TagValue::Dict(c) = v else { panic!() };
        assert_eq!(c.iter().next().unwrap().name, w("A"));
        assert!(DictionaryHandler.dup(&TagValue::Signature(0), 1).is_err());
    }
}
