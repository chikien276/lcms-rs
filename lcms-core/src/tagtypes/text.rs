//! Tag types `text` and `textDescription` (C: `Type_Text_*`, `Type_Text_Description_*`, `DecideTextType`,
//! `DecideTextDescType` in src/cmstypes.c). Both carry an `Mlu` payload (`TagValue::Mlu`).
//!
//! Unit: types-text-desc. `Free` is `Drop`; `Dup` is `Mlu::dup`.
use super::common::{read_wchar_array, write_wchar_array};
use super::{HandlerCx, TagTypeHandler, TagValue};
use crate::alloc_util::{try_vec, MAX_MEMORY_FOR_ALLOC};
use crate::error::Result;
use crate::io::codec::{read_u16, read_u32, read_u8, write_u16, write_u32, write_u8};
use crate::io::IoHandler;
use crate::named::codec::WChar;
use crate::named::Mlu;
use crate::sig::TagTypeSig;
use alloc::vec::Vec;

/// C: `cmsNoLanguage` / `cmsNoCountry` (`"\0\0"`).
const NO_CODE: &[u8] = &[0, 0];
/// C: `cmsV2Unicode` (`"\xff\xff"`).
const V2_UNICODE: &[u8] = &[0xff, 0xff];

/// Wrong payload kind passed to a writer or `dup`. C has no equivalent (the `void*` is trusted).
fn bad_payload() -> crate::error::Error {
    cms_err!(Internal, "tag value is not a multi-localized string")
}

fn dup_mlu(v: &TagValue) -> Result<TagValue> {
    match v {
        TagValue::Mlu(m) => {
            m.dup().map(TagValue::Mlu).ok_or_else(|| cms_err!(Internal, "cannot duplicate empty MLU"))
        }
        _ => Err(bad_payload()),
    }
}

/// C: `Type_Text_*` handler for `cmsSigTextType`.
pub struct TextHandler;

impl TagTypeHandler for TextHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::TEXT
    }
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        type_text_read(io, size_of_tag).map(|m| (TagValue::Mlu(m), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Mlu(m) => type_text_write(io, m),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        dup_mlu(v)
    }
}

/// C: `Type_Text_Read`. Whole payload is the string; it ends at the first NUL (`cmsMLUsetASCII`).
///
/// FIDELITY: `size_of_tag == UINT_MAX` is rejected; a payload longer than the stream fails at the read.
pub fn type_text_read(io: &mut dyn IoHandler, size_of_tag: u32) -> Result<Mlu> {
    let mut mlu = Mlu::alloc(1);
    if size_of_tag == u32::MAX {
        return Err(cms_err!(Range, "text tag size too large"));
    }
    // DIVERGENCE(types-text-desc): reject sizes beyond the stream before allocating (the C read would
    // fail anyway, but only after a SizeOfTag+1 allocation).
    if size_of_tag > io.reported_size() {
        return Err(cms_err!(Read, "text tag larger than the stream"));
    }
    let mut text: Vec<u8> = try_vec(size_of_tag as usize + 1, MAX_MEMORY_FOR_ALLOC)?;
    io.read(&mut text[..size_of_tag as usize])?;
    text[size_of_tag as usize] = 0;
    if !mlu.set_ascii(NO_CODE, NO_CODE, &text) {
        return Err(cms_err!(Internal, "cannot store text"));
    }
    Ok(mlu)
}

/// C: `Type_Text_Write`. Writes the ASCII rendering including the terminating NUL; an empty rendering
/// (no entry) fails.
pub fn type_text_write(io: &mut dyn IoHandler, mlu: &Mlu) -> Result<()> {
    let size = mlu.get_ascii(NO_CODE, NO_CODE, None);
    if size == 0 {
        return Err(cms_err!(Write, "text tag cannot be empty"));
    }
    let mut text: Vec<u8> = try_vec(size as usize, MAX_MEMORY_FOR_ALLOC)?;
    mlu.get_ascii(NO_CODE, NO_CODE, Some(&mut text));
    io.write(&text)
}

/// C: `DecideTextType`.
pub fn decide_text_type(icc_version: f64, _v: &TagValue) -> TagTypeSig {
    if icc_version >= 4.0 {
        TagTypeSig::MULTI_LOCALIZED_UNICODE
    } else {
        TagTypeSig::TEXT
    }
}

/// C: `Type_Text_Description_*` handler for `cmsSigTextDescriptionType`.
pub struct TextDescriptionHandler;

impl TagTypeHandler for TextDescriptionHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::TEXT_DESCRIPTION
    }
    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        type_text_description_read(io, size_of_tag).map(|m| (TagValue::Mlu(m), 1))
    }
    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Mlu(m) => type_text_description_write(io, m),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        dup_mlu(v)
    }
}

/// C: `Type_Text_Description_Read`. After the ASCII part everything is tolerant: a short or bad Unicode
/// or ScriptCode section ends the read successfully with what was parsed, except for a failed read
/// inside the 67 script bytes, which fails the whole tag.
///
/// FIDELITY: the stream is left right after the parsed parts (no seek to the end of the tag), as embedded
/// readers rely on it.
pub fn type_text_description_read(io: &mut dyn IoHandler, mut size_of_tag: u32) -> Result<Mlu> {
    if size_of_tag < 4 {
        return Err(cms_err!(Read, "textDescription too short"));
    }
    let ascii_count = read_u32(io)?;
    if ascii_count > 0x7ffff {
        return Err(cms_err!(Range, "textDescription ASCII count too large"));
    }
    size_of_tag -= 4;
    if size_of_tag < ascii_count {
        return Err(cms_err!(Read, "textDescription ASCII part does not fit"));
    }

    let mut mlu = Mlu::alloc(2);
    let mut text: Vec<u8> = try_vec(ascii_count as usize + 1, MAX_MEMORY_FOR_ALLOC)?;
    io.read(&mut text[..ascii_count as usize])?;
    size_of_tag -= ascii_count;
    text[ascii_count as usize] = 0;
    if !mlu.set_ascii(NO_CODE, NO_CODE, &text) {
        return Err(cms_err!(Internal, "cannot store text"));
    }

    // From here on the parse is tolerant (`goto Done`).
    if size_of_tag < 8 {
        return Ok(mlu);
    }
    if read_u32(io).is_err() {
        return Ok(mlu);
    }
    let unicode_count = match read_u32(io) {
        Ok(v) => v,
        Err(_) => return Ok(mlu),
    };
    size_of_tag -= 8;

    if unicode_count == 0 || unicode_count > 0x7ffff || size_of_tag < unicode_count * 2 {
        return Ok(mlu);
    }

    let mut wide: Vec<WChar> = match try_vec(unicode_count as usize + 1, MAX_MEMORY_FOR_ALLOC) {
        Ok(v) => v,
        Err(_) => return Ok(mlu),
    };
    if read_wchar_array(io, unicode_count, Some(&mut wide)).is_err() {
        return Ok(mlu);
    }
    wide[unicode_count as usize] = 0;
    if !mlu.set_wide(V2_UNICODE, V2_UNICODE, &wide) {
        return Ok(mlu);
    }
    size_of_tag -= unicode_count * 2;

    // ScriptCode part, present only when complete.
    if size_of_tag >= 2 + 1 + 67 {
        if read_u16(io).is_err() || read_u8(io).is_err() {
            return Ok(mlu);
        }
        let mut dummy = [0u8; 1];
        for _ in 0..67 {
            io.read(&mut dummy)?;
        }
    }
    Ok(mlu)
}

/// C: `Type_Text_Description_Write`. Writes ASCII, Unicode (language code 0) and an empty ScriptCode
/// part, then zero padding so that `8 + payload` is a multiple of 4.
///
/// FIDELITY: `len_text` is `strlen(ascii) + 1`, so an embedded NUL truncates both strings.
pub fn type_text_description_write(io: &mut dyn IoHandler, mlu: &Mlu) -> Result<()> {
    let filler = [0u8; 68];
    let len = mlu.get_ascii(NO_CODE, NO_CODE, None);

    let (text, wide): (Vec<u8>, Vec<WChar>) = if len == 0 {
        (alloc::vec![0u8], alloc::vec![0 as WChar])
    } else {
        let mut t: Vec<u8> = try_vec(len as usize, MAX_MEMORY_FOR_ALLOC)?;
        let mut w: Vec<WChar> = try_vec(len as usize, MAX_MEMORY_FOR_ALLOC)?;
        mlu.get_ascii(NO_CODE, NO_CODE, Some(&mut t));
        mlu.get_wide(V2_UNICODE, V2_UNICODE, Some(&mut w));
        (t, w)
    };

    let strlen = text.iter().position(|&b| b == 0).unwrap_or(text.len());
    let len_text = strlen as u32 + 1;
    let len_tag_requirement = 8 + 4 + len_text + 4 + 4 + 2 * len_text + 2 + 1 + 67;
    let len_aligned = (len_tag_requirement + 3) & !3;

    write_u32(io, len_text)?;
    // `text` has at least `len_text` bytes: strlen + 1 <= len.
    io.write(&text[..len_text as usize])?;
    write_u32(io, 0)?;
    write_u32(io, len_text)?;
    write_wchar_array(io, &wide[..len_text as usize])?;
    write_u16(io, 0)?;
    write_u8(io, 0)?;
    io.write(&filler[..67])?;
    if len_aligned > len_tag_requirement {
        io.write(&filler[..(len_aligned - len_tag_requirement) as usize])?;
    }
    Ok(())
}

/// C: `DecideTextDescType`.
pub fn decide_text_desc_type(icc_version: f64, _v: &TagValue) -> TagTypeSig {
    if icc_version >= 4.0 {
        TagTypeSig::MULTI_LOCALIZED_UNICODE
    } else {
        TagTypeSig::TEXT_DESCRIPTION
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    fn mk(s: &[u8]) -> Mlu {
        let mut m = Mlu::alloc(1);
        assert!(m.set_ascii(NO_CODE, NO_CODE, s));
        m
    }

    #[test]
    fn text_round_trip() {
        let m = mk(b"Hello");
        let mut io = MemIo::open_write(64).unwrap();
        type_text_write(&mut io, &m).unwrap();
        let d = io.data().to_vec();
        assert_eq!(&d[..6], b"Hello\0");
        let mut r = MemIo::open_read(&d[..6]).unwrap();
        let m2 = type_text_read(&mut r, 6).unwrap();
        assert_eq!(m2.get_ascii(NO_CODE, NO_CODE, None), 6);
        assert!(type_text_read(&mut MemIo::open_read(&d[..6]).unwrap(), u32::MAX).is_err());
        assert!(type_text_read(&mut MemIo::open_read(&d[..6]).unwrap(), 7).is_err());
    }

    #[test]
    fn desc_write_layout() {
        let m = mk(b"ABC");
        let mut io = MemIo::open_write(256).unwrap();
        type_text_description_write(&mut io, &m).unwrap();
        let d = io.data().to_vec();
        // 102 - 8 = 94 payload bytes + 2 pad
        assert_eq!(io.tell(), 96);
        assert_eq!(&d[..8], &[0, 0, 0, 4, b'A', b'B', b'C', 0]);
        let mut r = MemIo::open_read(&d[..96]).unwrap();
        let m2 = type_text_description_read(&mut r, 96).unwrap();
        let mut b = [0u8; 8];
        assert_eq!(m2.get_ascii(NO_CODE, NO_CODE, Some(&mut b)), 4);
        assert_eq!(&b[..4], b"ABC\0");
        assert_eq!(r.tell(), 94);
    }

    #[test]
    fn desc_tolerant() {
        let d = [0, 0, 0, 2, b'x', 0];
        assert!(type_text_description_read(&mut MemIo::open_read(&d).unwrap(), 6).is_ok());
        assert!(type_text_description_read(&mut MemIo::open_read(&d).unwrap(), 3).is_err());
        // script part claimed present but stream ends
        let mut d = alloc::vec![0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0x41];
        d.extend_from_slice(&[0u8; 2 + 1 + 10]);
        assert!(type_text_description_read(&mut MemIo::open_read(&d).unwrap(), 4 + 1 + 8 + 2 + 70).is_err());
        // same but the stream also lacks the u16/u8: Done
        let d2 = &d[..15];
        assert!(type_text_description_read(&mut MemIo::open_read(d2).unwrap(), 4 + 1 + 8 + 2 + 70).is_ok());
    }

    #[test]
    fn decide() {
        let v = TagValue::Mlu(mk(b"a"));
        assert_eq!(decide_text_type(4.0, &v), TagTypeSig::MULTI_LOCALIZED_UNICODE);
        assert_eq!(decide_text_type(2.1, &v), TagTypeSig::TEXT);
        assert_eq!(decide_text_desc_type(4.2, &v), TagTypeSig::MULTI_LOCALIZED_UNICODE);
        assert_eq!(decide_text_desc_type(3.9, &v), TagTypeSig::TEXT_DESCRIPTION);
    }
}
