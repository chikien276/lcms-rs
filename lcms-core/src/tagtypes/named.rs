//! `colorantTableType` ('clrt') and `namedColor2Type` ('ncl2') tag handlers. C: src/cmstypes.c
//! (`Type_ColorantTable_Read/Write/Dup/Free`, `Type_NamedColor_Read/Write/Dup/Free`). Unit: types-named-color.
//!
//! Both types serialise a `NamedColorList`. C returns that list as `void*` and signals failure with NULL or
//! FALSE; here the read functions return `Result<NamedColorList>`, and `Dup`/`Free` are `Clone`/`Drop`.
//!
//! Field layout: a name is a 32-byte field, NUL-padded when shorter. C writes the first 32 bytes of the name
//! and never a terminator, so a 32-byte name is written with no NUL. A name is read as the bytes up to its
//! first NUL, within the 32-byte field. A prefix or suffix (namedColor2 only) is read as 32 bytes, but C
//! zeroes byte 31 before use, so at most 31 bytes are kept.
use crate::context::Context;
use crate::error::{signal_error, ErrorCode, Result};
use crate::io::codec::{read_u16_array, read_u32, write_u16_array, write_u32};
use crate::io::IoHandler;
use crate::named::NamedColorList;
use crate::sig::TagTypeSig;
use crate::tagtypes::{HandlerCx, TagTypeHandler, TagValue};
use crate::types::MAX_CHANNELS;

/// C: `cmsMAXCHANNELS`. Largest colorant count accepted in both types.
const MAX_CHANNELS_U32: u32 = MAX_CHANNELS as u32;

/// On-disk size of a name field, prefix and suffix (C: `char Name[32]`, `Prefix[32]`).
const NAME_FIELD_LEN: usize = 32;

/// Reads one 32-byte name field. C: `io->Read(io, Name, 32, 1) != 1`.
fn read_name_field(io: &mut dyn IoHandler) -> Result<[u8; NAME_FIELD_LEN]> {
    let mut b = [0u8; NAME_FIELD_LEN];
    io.read(&mut b)?;
    Ok(b)
}

/// Writes `s` as a 32-byte field: the first 32 bytes of `s`, zero padded. C: `root[32] = 0; io->Write(io, 32,
/// root)`, where `root` holds the name up to its first NUL.
fn write_name_field(io: &mut dyn IoHandler, s: &[u8]) -> Result<()> {
    let mut b = [0u8; NAME_FIELD_LEN];
    let n = s.len().min(NAME_FIELD_LEN);
    b[..n].copy_from_slice(&s[..n]);
    io.write(&b)
}

/// C: `Type_ColorantTable_Read` (src/cmstypes.c). The list has no device colorants (ColorantCount 0), and
/// each entry is a 32-byte name followed by three PCS values.
pub fn read_colorant_table(ctx: &Context, io: &mut dyn IoHandler) -> Result<NamedColorList> {
    let count = read_u32(io)?;
    if count > MAX_CHANNELS_U32 {
        return Err(signal_error(ctx, ErrorCode::Range, "Too many colorants"));
    }

    let mut list = NamedColorList::alloc(count, 0, b"", b"")
        .ok_or_else(|| signal_error(ctx, ErrorCode::Range, "Too many colorants"))?;

    for _ in 0..count {
        let name = read_name_field(io)?;
        let mut pcs = [0u16; 3];
        read_u16_array(io, &mut pcs)?;
        if !list.append(Some(&name), Some(&pcs), None) {
            return Err(signal_error(ctx, ErrorCode::Range, "Too many named colors"));
        }
    }
    Ok(list)
}

/// C: `Type_ColorantTable_Write` (src/cmstypes.c). Writes the color count, then each name field and PCS
/// triple. Device colorants are not written.
pub fn write_colorant_table(io: &mut dyn IoHandler, list: &NamedColorList) -> Result<()> {
    write_u32(io, list.count())?;
    for i in 0..list.count() {
        let info = list.info(i).ok_or_else(|| cms_err!(Range, "named color index out of range"))?;
        write_name_field(io, info.name)?;
        write_u16_array(io, &info.pcs)?;
    }
    Ok(())
}

/// C: `Type_NamedColor_Read` (src/cmstypes.c). Reads the vendor flag (discarded), the color count, the number
/// of device coordinates, the prefix and suffix, then each color.
///
/// Order matches C: the list is allocated after the header and the affixes are read, and `nDeviceCoords`
/// above 16 is refused at allocation, which gives the same failure.
pub fn read_named_color2(ctx: &Context, io: &mut dyn IoHandler) -> Result<NamedColorList> {
    let _vendor_flag = read_u32(io)?;
    let count = read_u32(io)?;
    let n_device = read_u32(io)?;

    let mut prefix = [0u8; NAME_FIELD_LEN];
    io.read(&mut prefix)?;
    let mut suffix = [0u8; NAME_FIELD_LEN];
    io.read(&mut suffix)?;

    // C: prefix[31] = suffix[31] = 0, so an affix keeps at most 31 bytes.
    let mut list = NamedColorList::alloc(count, n_device, &prefix[..31], &suffix[..31])
        .ok_or_else(|| signal_error(ctx, ErrorCode::Range, "Too many named colors"))?;

    let nd = n_device as usize;
    for _ in 0..count {
        let name = read_name_field(io)?;
        let mut pcs = [0u16; 3];
        read_u16_array(io, &mut pcs)?;
        let mut colorant = [0u16; MAX_CHANNELS];
        read_u16_array(io, &mut colorant[..nd])?;
        if !list.append(Some(&name), Some(&pcs), Some(&colorant[..nd])) {
            return Err(signal_error(ctx, ErrorCode::Range, "Too many named colors"));
        }
    }
    Ok(list)
}

/// C: `Type_NamedColor_Write` (src/cmstypes.c). The vendor flag is always written as 0. The prefix and suffix
/// are written as 32-byte fields, then each color's name field, PCS triple and device colorants.
pub fn write_named_color2(io: &mut dyn IoHandler, list: &NamedColorList) -> Result<()> {
    write_u32(io, 0)?;
    write_u32(io, list.count())?;
    write_u32(io, list.colorant_count())?;
    write_name_field(io, list.prefix())?;
    write_name_field(io, list.suffix())?;
    for i in 0..list.count() {
        let info = list.info(i).ok_or_else(|| cms_err!(Range, "named color index out of range"))?;
        write_name_field(io, info.name)?;
        write_u16_array(io, &info.pcs)?;
        write_u16_array(io, info.colorant)?;
    }
    Ok(())
}

/// Handler for `cmsSigColorantTableType`. `Type_ColorantTable_Dup` is `Clone`, `Type_ColorantTable_Free` is
/// `Drop`.
pub struct ColorantTableHandler;

impl TagTypeHandler for ColorantTableHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::COLORANT_TABLE
    }

    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::NamedColors(read_colorant_table(cx.ctx, io)?), 1))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::NamedColors(list) => write_colorant_table(io, list),
            _ => Err(cms_err!(Internal, "colorant table handler given a non-named-color value")),
        }
    }

    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::NamedColors(list) => Ok(TagValue::NamedColors(list.dup())),
            _ => Err(cms_err!(Internal, "colorant table handler given a non-named-color value")),
        }
    }
}

/// Handler for `cmsSigNamedColor2Type`. `Type_NamedColor_Dup` is `Clone`, `Type_NamedColor_Free` is `Drop`.
pub struct NamedColor2Handler;

impl TagTypeHandler for NamedColor2Handler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::NAMED_COLOR2
    }

    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::NamedColors(read_named_color2(cx.ctx, io)?), 1))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::NamedColors(list) => write_named_color2(io, list),
            _ => Err(cms_err!(Internal, "named color handler given a non-named-color value")),
        }
    }

    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::NamedColors(list) => Ok(TagValue::NamedColors(list.dup())),
            _ => Err(cms_err!(Internal, "named color handler given a non-named-color value")),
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

    fn sample_list() -> NamedColorList {
        let mut l = NamedColorList::alloc(2, 3, b"Pre-", b"-Suf").unwrap();
        assert!(l.append(Some(b"Red"), Some(&[1, 2, 3]), Some(&[10, 20, 30])));
        assert!(l.append(Some(b"Green"), Some(&[4, 5, 6]), Some(&[40, 50, 60])));
        l
    }

    #[test]
    fn colorant_table_bytes() {
        let mut l = NamedColorList::alloc(1, 0, b"", b"").unwrap();
        assert!(l.append(Some(b"Cy"), Some(&[0x1234, 0x5678, 0x9abc]), None));
        let mut io = MemIo::open_write(4 + 32 + 6).unwrap();
        write_colorant_table(&mut io, &l).unwrap();
        let data = io.into_data();
        assert_eq!(&data[..4], &[0, 0, 0, 1]);
        assert_eq!(&data[4..6], b"Cy");
        assert!(data[6..36].iter().all(|&b| b == 0));
        assert_eq!(&data[36..42], &[0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc]);
    }

    #[test]
    fn colorant_table_round_trip_and_long_name() {
        let mut l = NamedColorList::alloc(1, 0, b"", b"").unwrap();
        let long = [b'n'; 40];
        assert!(l.append(Some(&long), Some(&[7, 8, 9]), None));
        let mut io = MemIo::open_write(128).unwrap();
        write_colorant_table(&mut io, &l).unwrap();
        let data = io.into_data();
        // A name of 32 or more bytes is written as its first 32 bytes, with no terminator.
        assert_eq!(&data[4..36], &[b'n'; 32][..]);
        let back = read_colorant_table(&ctx(), &mut MemIo::open_read(&data[..42]).unwrap()).unwrap();
        assert_eq!(back.info(0).unwrap().name, &[b'n'; 32][..]);
        assert_eq!(back.info(0).unwrap().pcs, [7, 8, 9]);
        assert_eq!(back.colorant_count(), 0);
    }

    #[test]
    fn colorant_table_count_limit() {
        // 17 colorants: refused right after the count.
        let mut io = MemIo::open_read(&[0, 0, 0, 17]).unwrap();
        assert!(read_colorant_table(&ctx(), &mut io).is_err());
        assert_eq!(io.tell(), 4);
        // Zero colorants is a valid empty table.
        let l = read_colorant_table(&ctx(), &mut MemIo::open_read(&[0, 0, 0, 0]).unwrap()).unwrap();
        assert_eq!(l.count(), 0);
    }

    #[test]
    fn named_color2_header_and_affixes() {
        let l = sample_list();
        let mut io = MemIo::open_write(8 + 64 + 2 * (38 + 6 + 6)).unwrap();
        write_named_color2(&mut io, &l).unwrap();
        let data = io.into_data();
        assert_eq!(&data[..12], &[0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 3]);
        assert_eq!(&data[12..16], b"Pre-");
        assert!(data[16..44].iter().all(|&b| b == 0));
        assert_eq!(&data[44..50], b"-Suf\0\0");
        let back = read_named_color2(&ctx(), &mut MemIo::open_read(&data).unwrap()).unwrap();
        assert_eq!(back.prefix(), b"Pre-");
        assert_eq!(back.suffix(), b"-Suf");
        assert_eq!(back.colorant_count(), 3);
        assert_eq!(back.info(1).unwrap().name, b"Green");
        assert_eq!(back.info(1).unwrap().colorant, &[40, 50, 60]);
    }

    #[test]
    fn named_color2_keeps_only_31_affix_bytes_on_read() {
        // A 32-byte prefix whose byte 31 is non-zero: C zeroes it, so only 31 bytes survive.
        let mut data = alloc::vec::Vec::new();
        data.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        data.extend_from_slice(&[b'p'; 32]);
        data.extend_from_slice(&[b's'; 32]);
        let l = read_named_color2(&ctx(), &mut MemIo::open_read(&data).unwrap()).unwrap();
        assert_eq!(l.prefix(), &[b'p'; 31][..]);
        assert_eq!(l.suffix(), &[b's'; 31][..]);
        assert_eq!(l.count(), 0);
    }

    #[test]
    fn named_color2_device_coordinate_limit() {
        // nDeviceCoords = 17: allocation fails and the read stops after the affixes.
        let mut data = alloc::vec::Vec::new();
        data.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 17]);
        data.extend_from_slice(&[0u8; 64]);
        let mut io = MemIo::open_read(&data).unwrap();
        assert!(read_named_color2(&ctx(), &mut io).is_err());
        assert_eq!(io.tell(), 76);
    }

    #[test]
    fn handlers_dispatch_and_dup_is_deep() {
        let cx_ctx = ctx();
        let cx = HandlerCx { ctx: &cx_ctx, icc_version: 0x0400_0000 };
        assert_eq!(ColorantTableHandler.signature(), TagTypeSig::COLORANT_TABLE);
        assert_eq!(NamedColor2Handler.signature(), TagTypeSig::NAMED_COLOR2);

        let v = TagValue::NamedColors(sample_list());
        let dup = NamedColor2Handler.dup(&v, 1).unwrap();
        let mut io = MemIo::open_write(256).unwrap();
        NamedColor2Handler.write(&cx, &mut io, &dup, 1).unwrap();
        let data = io.into_data();
        let (back, n) = NamedColor2Handler.read(&cx, &mut MemIo::open_read(&data).unwrap(), 0).unwrap();
        assert_eq!(n, 1);
        match back {
            TagValue::NamedColors(l) => assert_eq!(l.count(), 2),
            _ => panic!("wrong value kind"),
        }
        // Wrong value kind is an error, not a panic.
        let mut io = MemIo::open_write(16).unwrap();
        assert!(ColorantTableHandler.write(&cx, &mut io, &TagValue::Signature(0), 1).is_err());
    }
}
