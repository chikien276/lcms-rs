//! Tag types `ucrbg` ('bfd '), `crdi` ('crdi'), `scrn` ('scrn') and `view` ('view'). C: `Type_UcrBg_*`,
//! `ReadCountAndString`, `WriteCountAndString`, `Type_CrdInfo_*`, `Type_Screening_*` and
//! `Type_ViewingConditions_*` in src/cmstypes.c. Unit: types-ps-misc.
//!
//! `Free` is `Drop`. `Dup` is a deep copy of the curves and the MLU, or a plain clone for the value-only types.
//!
//! FIDELITY: the C `cmsInt32Number` size bookkeeping of `Type_UcrBg_Read` is kept as an `i32`. Curve sizes are
//! checked against the 32760-entry limit before any size product is formed, so the `size_t` products of C never
//! wrap. `ReadCountAndString` uses u64 for the `Count + 4` comparison, as the 64-bit C build does.
use crate::context::Context;
use crate::error::Result;
use crate::gamma::ToneCurve;
use crate::io::codec::{
    read_s15f16, read_u16_array, read_u32, read_xyz, write_s15f16, write_u16_array, write_u32, write_xyz,
};
use crate::io::IoHandler;
use crate::named::Mlu;
use crate::sig::TagTypeSig;
use crate::tagtypes::{HandlerCx, TagTypeHandler, TagValue};
use crate::types::{Screening, ScreeningChannel, UcrBg, ViewingConditions};
use alloc::vec;
use alloc::vec::Vec;

/// C: the entry limit of `AllocateToneCurveStruct` (src/cmsgamma.c). Larger curves fail to build.
const MAX_CURVE_ENTRIES: u32 = 32760;
/// C: the `SignedSizeOfTag > 32000` limit on the UcrBg description text.
const MAX_UCR_BG_TEXT: i32 = 32000;
/// C: `cmsMAXCHANNELS - 1`. `Type_Screening_Read` clamps `nChannels` to this value.
const MAX_SCREENING_READ_CHANNELS: u32 = 15;
/// C: the size of `cmsScreening.Channels` (`cmsMAXCHANNELS`).
const SCREENING_SLOTS: usize = 16;
/// The language code `"PS"` under which the CrdInfo strings are stored.
const CRD_LANGUAGE: &[u8] = b"PS";
/// The five CrdInfo sections, in tag order: product name, then the CRD names for intents 0 to 3.
pub const CRD_INFO_SECTIONS: [&[u8]; 5] = [b"nm", b"#0", b"#1", b"#2", b"#3"];

/// C: the curve part of `Type_UcrBg_Read`. The count is read by the caller and `signed` is the caller's remaining
/// tag size. A count that cannot build a curve fails before any size check, as in C. The table is read only after
/// the remaining size has been checked, so the allocation is bounded by the tag size.
fn read_curve16(ctx: &Context, io: &mut dyn IoHandler, signed: &mut i32, count: u32) -> Result<ToneCurve> {
    if count == 0 || count > MAX_CURVE_ENTRIES {
        return Err(cms_err!(Range, "Couldn't create tone curve of {} entries", count));
    }
    // count <= 32760 here, so the byte count fits in i32 (C computes it in size_t and then converts).
    let bytes = count as i32 * 2;
    if *signed < bytes {
        return Err(cms_err!(CorruptionDetected, "UcrBg tag too short for its curve"));
    }
    let mut values = vec![0u16; count as usize];
    read_u16_array(io, &mut values)?;
    *signed -= bytes;
    ToneCurve::build_tabulated16(ctx, &values)
}

/// C: `Type_UcrBg_Read`. Reads the UCR curve, the BG curve and the description. The description is the rest of the
/// tag (0 to 32000 bytes), read up to its first NUL like `strlen`.
pub fn read_ucr_bg(ctx: &Context, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<UcrBg> {
    // C: `cmsInt32Number SignedSizeOfTag = (cmsInt32Number) SizeOfTag;`
    let mut signed = size_of_tag as i32;
    if signed < 4 {
        return Err(cms_err!(CorruptionDetected, "UcrBg tag too short"));
    }
    let count_ucr = read_u32(io)?;
    signed -= 4;
    let ucr = read_curve16(ctx, io, &mut signed, count_ucr)?;

    if signed < 4 {
        return Err(cms_err!(CorruptionDetected, "UcrBg tag too short for the BG count"));
    }
    let count_bg = read_u32(io)?;
    signed -= 4;
    let bg = read_curve16(ctx, io, &mut signed, count_bg)?;

    if signed < 0 || signed > MAX_UCR_BG_TEXT {
        return Err(cms_err!(CorruptionDetected, "UcrBg description has an invalid size"));
    }
    let mut text = vec![0u8; signed as usize];
    if !text.is_empty() {
        io.read(&mut text)?;
    }
    let mut desc = Mlu::alloc(1);
    // C: cmsMLUsetASCII(Desc, cmsNoLanguage, cmsNoCountry, ASCIIString). The empty codes are both 0.
    let _ = desc.set_ascii(b"", b"", &text);
    Ok(UcrBg { ucr, bg, desc })
}

/// C: `Type_UcrBg_Write`. Writes the UCR and BG curves as a count and raw u16 entries, then the description
/// as ASCII including its terminating NUL.
///
/// FIDELITY: a description without entries fails the write. In C, `TextSize` is 0, `_cmsMalloc(0)` returns NULL,
/// and `MemoryWrite` rejects a NULL pointer, so `Type_UcrBg_Write` returns FALSE after the curves are written.
pub fn write_ucr_bg(io: &mut dyn IoHandler, v: &UcrBg) -> Result<()> {
    write_curve16(io, v.ucr.table16())?;
    write_curve16(io, v.bg.table16())?;
    // C: TextSize = cmsMLUgetASCII(Desc, cmsNoLanguage, cmsNoCountry, NULL, 0), which is the length plus one, or 0.
    let size = v.desc.get_ascii(b"", b"", None);
    if size == 0 {
        return Err(cms_err!(Write, "UcrBg description has no text to write"));
    }
    let mut text = vec![0u8; size as usize];
    if v.desc.get_ascii(b"", b"", Some(text.as_mut_slice())) != size {
        return Err(cms_err!(Range, "UcrBg description could not be encoded"));
    }
    io.write(&text)
}

fn write_curve16(io: &mut dyn IoHandler, table: &[u16]) -> Result<()> {
    write_u32(io, table.len() as u32)?;
    write_u16_array(io, table)
}

/// C: `Type_UcrBg_Dup`. A description with no entries becomes an empty MLU, which fails the write in the same way
/// as the NULL that C stores in that case (FIDELITY).
pub fn dup_ucr_bg(v: &UcrBg) -> UcrBg {
    UcrBg { ucr: v.ucr.dup(), bg: v.bg.dup(), desc: v.desc.dup().unwrap_or_else(|| Mlu::alloc(0)) }
}

/// C: `ReadCountAndString`. Reads a `count` followed by `count` bytes, stores the text as the ("PS", `section`)
/// translation and subtracts `count + 4` from the remaining tag size.
pub fn read_count_and_string(
    io: &mut dyn IoHandler,
    mlu: &mut Mlu,
    size_of_tag: &mut u32,
    section: &[u8],
) -> Result<()> {
    if *size_of_tag < 4 {
        return Err(cms_err!(CorruptionDetected, "CrdInfo entry too short"));
    }
    let count = read_u32(io)?;
    // C: `Count > UINT_MAX - sizeof(cmsUInt32Number)`
    if count > u32::MAX - 4 {
        return Err(cms_err!(CorruptionDetected, "CrdInfo string count out of range"));
    }
    // C: `*SizeOfTag < Count + sizeof(cmsUInt32Number)`, in 64-bit arithmetic.
    if (*size_of_tag as u64) < count as u64 + 4 {
        return Err(cms_err!(CorruptionDetected, "CrdInfo string exceeds the tag"));
    }
    // DIVERGENCE(types-ps-misc): C allocates `Count + 1` bytes and then fails on the short read. Checking the bytes
    // left in the stream first gives the same outcome without allocating for a string that cannot be read.
    if count > io.reported_size().wrapping_sub(io.tell()) {
        return Err(cms_err!(Read, "CrdInfo string does not fit in the stream"));
    }
    let mut text = vec![0u8; count as usize];
    if !text.is_empty() {
        io.read(&mut text)?;
    }
    // C: Text[Count] = 0; cmsMLUsetASCII(...) reads up to the first NUL. The result of the call is ignored there too.
    let _ = mlu.set_ascii(CRD_LANGUAGE, section, &text);
    *size_of_tag -= count + 4;
    Ok(())
}

/// C: `WriteCountAndString`. Writes the text length (its NUL included), then the text. A section that cannot be
/// found is an error, after the length has been written, as in C.
pub fn write_count_and_string(io: &mut dyn IoHandler, mlu: &Mlu, section: &[u8]) -> Result<()> {
    let size = mlu.get_ascii(CRD_LANGUAGE, section, None);
    write_u32(io, size)?;
    let mut text = vec![0u8; size as usize];
    if mlu.get_ascii(CRD_LANGUAGE, section, Some(text.as_mut_slice())) == 0 {
        return Err(cms_err!(Range, "CrdInfo section could not be read"));
    }
    io.write(&text)
}

/// C: `Type_CrdInfo_Read`. The result is an MLU with the five sections stored under the language "PS".
pub fn read_crd_info(io: &mut dyn IoHandler, size_of_tag: u32) -> Result<Mlu> {
    let mut mlu = Mlu::alloc(5);
    let mut size = size_of_tag;
    for section in CRD_INFO_SECTIONS {
        read_count_and_string(io, &mut mlu, &mut size, section)?;
    }
    Ok(mlu)
}

/// C: `Type_CrdInfo_Write`. Writes the five sections in tag order.
pub fn write_crd_info(io: &mut dyn IoHandler, mlu: &Mlu) -> Result<()> {
    for section in CRD_INFO_SECTIONS {
        write_count_and_string(io, mlu, section)?;
    }
    Ok(())
}

/// C: `Type_CrdInfo_Dup`. `cmsMLUdup` returns NULL for an MLU with an empty pool, and C reports that as a failed
/// duplicate.
pub fn dup_crd_info(mlu: &Mlu) -> Result<Mlu> {
    mlu.dup().ok_or_else(|| cms_err!(Range, "CrdInfo duplicate failed (empty pool)"))
}

/// C: `Type_Screening_Read`. Reads the flag, the channel count and the channels. The count is clamped to 15 without
/// an error, and `SizeOfTag` is not used.
pub fn read_screening(io: &mut dyn IoHandler) -> Result<Screening> {
    let flag = read_u32(io)?;
    let mut n = read_u32(io)?;
    if n > MAX_SCREENING_READ_CHANNELS {
        n = MAX_SCREENING_READ_CHANNELS;
    }
    let mut channels = Vec::with_capacity(n as usize);
    for _ in 0..n {
        let frequency = read_s15f16(io)?;
        let screen_angle = read_s15f16(io)?;
        let spot_shape = read_u32(io)?;
        channels.push(ScreeningChannel { frequency, screen_angle, spot_shape });
    }
    Ok(Screening { flag, channels })
}

/// C: `Type_Screening_Write`. Writes the flag, the channel count and the channels.
///
/// DIVERGENCE(types-ps-misc): C writes `nChannels` channels from a 16-slot array, so a count above 16 reads past
/// the array (UB). Rust returns `Err(Range)` before writing anything.
pub fn write_screening(io: &mut dyn IoHandler, sc: &Screening) -> Result<()> {
    if sc.channels.len() > SCREENING_SLOTS {
        return Err(cms_err!(Range, "Screening has more than {} channels", SCREENING_SLOTS));
    }
    write_u32(io, sc.flag)?;
    write_u32(io, sc.channels.len() as u32)?;
    for ch in &sc.channels {
        write_s15f16(io, ch.frequency)?;
        write_s15f16(io, ch.screen_angle)?;
        write_u32(io, ch.spot_shape)?;
    }
    Ok(())
}

/// C: `Type_ViewingConditions_Read`. Two XYZ triples and the illuminant type. `SizeOfTag` is not used.
pub fn read_viewing_conditions(io: &mut dyn IoHandler) -> Result<ViewingConditions> {
    let illuminant_xyz = read_xyz(io)?;
    let surround_xyz = read_xyz(io)?;
    let illuminant_type = read_u32(io)?;
    Ok(ViewingConditions { illuminant_xyz, surround_xyz, illuminant_type })
}

/// C: `Type_ViewingConditions_Write`.
pub fn write_viewing_conditions(io: &mut dyn IoHandler, vc: &ViewingConditions) -> Result<()> {
    write_xyz(io, &vc.illuminant_xyz)?;
    write_xyz(io, &vc.surround_xyz)?;
    write_u32(io, vc.illuminant_type)
}

/// Handler for `cmsSigUcrBgType`. `Type_UcrBg_Free` is `Drop`.
pub struct UcrBgHandler;

impl TagTypeHandler for UcrBgHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::UCR_BG
    }

    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::UcrBg(read_ucr_bg(cx.ctx, io, size_of_tag)?), 1))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::UcrBg(u) => write_ucr_bg(io, u),
            _ => Err(cms_err!(Range, "UcrBg handler given a different value")),
        }
    }

    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::UcrBg(u) => Ok(TagValue::UcrBg(dup_ucr_bg(u))),
            _ => Err(cms_err!(Range, "UcrBg handler given a different value")),
        }
    }
}

/// Handler for `cmsSigCrdInfoType`. `Type_CrdInfo_Free` is `Drop`.
pub struct CrdInfoHandler;

impl TagTypeHandler for CrdInfoHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::CRD_INFO
    }

    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::CrdInfo(read_crd_info(io, size_of_tag)?), 1))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::CrdInfo(m) => write_crd_info(io, m),
            _ => Err(cms_err!(Range, "CrdInfo handler given a different value")),
        }
    }

    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::CrdInfo(m) => Ok(TagValue::CrdInfo(dup_crd_info(m)?)),
            _ => Err(cms_err!(Range, "CrdInfo handler given a different value")),
        }
    }
}

/// Handler for `cmsSigScreeningType`. `Type_Screening_Free` is `Drop`.
pub struct ScreeningHandler;

impl TagTypeHandler for ScreeningHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::SCREENING
    }

    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::Screening(read_screening(io)?), 1))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::Screening(s) => write_screening(io, s),
            _ => Err(cms_err!(Range, "Screening handler given a different value")),
        }
    }

    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::Screening(s) => Ok(TagValue::Screening(s.clone())),
            _ => Err(cms_err!(Range, "Screening handler given a different value")),
        }
    }
}

/// Handler for `cmsSigViewingConditionsType`. `Type_ViewingConditions_Free` is `Drop`.
pub struct ViewingConditionsHandler;

impl TagTypeHandler for ViewingConditionsHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::VIEWING_CONDITIONS
    }

    fn read(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<(TagValue, u32)> {
        Ok((TagValue::ViewingConditions(read_viewing_conditions(io)?), 1))
    }

    fn write(&self, _cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::ViewingConditions(vc) => write_viewing_conditions(io, vc),
            _ => Err(cms_err!(Range, "ViewingConditions handler given a different value")),
        }
    }

    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        match v {
            TagValue::ViewingConditions(vc) => Ok(TagValue::ViewingConditions(*vc)),
            _ => Err(cms_err!(Range, "ViewingConditions handler given a different value")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::io::MemIo;

    fn be_u16s(v: &[u16]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_be_bytes()).collect()
    }

    fn be_u32(x: u32) -> [u8; 4] {
        x.to_be_bytes()
    }

    /// Writes with `f` into a buffer and returns the bytes that were written.
    fn write_with(f: impl FnOnce(&mut dyn IoHandler) -> Result<()>) -> Result<Vec<u8>> {
        let mut io = MemIo::open_write(1 << 16).unwrap();
        f(&mut io)?;
        let n = io.tell() as usize;
        Ok(io.data()[..n].to_vec())
    }

    fn ucr_bytes(ucr: &[u16], bg: &[u16], text: &[u8]) -> Vec<u8> {
        let mut b = be_u32(ucr.len() as u32).to_vec();
        b.extend(be_u16s(ucr));
        b.extend(be_u32(bg.len() as u32));
        b.extend(be_u16s(bg));
        b.extend_from_slice(text);
        b
    }

    #[test]
    fn ucr_bg_read_write_round_trip() {
        let ctx = Context::new();
        let blob = ucr_bytes(&[0x1234, 0xffff], &[0, 0x8000, 0xffff], b"ab\0cd");
        let size = blob.len() as u32;
        // C reads the description up to NUL; the bytes after the NUL are not kept.
        let mut io = MemIo::open_read(&blob).unwrap();
        let v = read_ucr_bg(&ctx, &mut io, size).unwrap();
        assert_eq!(v.ucr.table16(), &[0x1234, 0xffff]);
        assert_eq!(v.bg.table16(), &[0, 0x8000, 0xffff]);
        assert_eq!(v.desc.get_ascii(b"", b"", None), 3);
        let out = write_with(|io| write_ucr_bg(io, &v)).unwrap();
        assert_eq!(out, ucr_bytes(&[0x1234, 0xffff], &[0, 0x8000, 0xffff], b"ab\0"));
    }

    #[test]
    fn ucr_bg_size_rules() {
        let ctx = Context::new();
        let blob = ucr_bytes(&[1, 2], &[3], b"xyz");
        let full = blob.len() as u32;
        // exact size: empty description after the curves is fine too
        let mut io = MemIo::open_read(&blob).unwrap();
        assert!(read_ucr_bg(&ctx, &mut io, full).is_ok());
        // tag one byte short of the curves
        let mut io = MemIo::open_read(&blob).unwrap();
        assert!(read_ucr_bg(&ctx, &mut io, full - 4).is_err());
        // a zero-entry curve cannot be built
        let zero = ucr_bytes(&[], &[1], b"");
        let mut io = MemIo::open_read(&zero).unwrap();
        assert!(read_ucr_bg(&ctx, &mut io, zero.len() as u32).is_err());
        // a description longer than 32000 bytes is rejected
        let long = ucr_bytes(&[1], &[1], &vec![b'a'; 32001]);
        let mut io = MemIo::open_read(&long).unwrap();
        assert!(read_ucr_bg(&ctx, &mut io, long.len() as u32).is_err());
        // 32000 bytes is accepted
        let max = ucr_bytes(&[1], &[1], &vec![b'a'; 32000]);
        let mut io = MemIo::open_read(&max).unwrap();
        assert!(read_ucr_bg(&ctx, &mut io, max.len() as u32).is_ok());
        // a curve count beyond the 32760-entry limit fails before reading
        let mut big = be_u32(32761).to_vec();
        big.extend_from_slice(&[0; 8]);
        let mut io = MemIo::open_read(&big).unwrap();
        assert!(read_ucr_bg(&ctx, &mut io, 1 << 20).is_err());
    }

    #[test]
    fn ucr_bg_empty_desc_fails_write_like_c() {
        let ctx = Context::new();
        let v = UcrBg {
            ucr: ToneCurve::build_tabulated16(&ctx, &[7, 9]).unwrap(),
            bg: ToneCurve::build_tabulated16(&ctx, &[8, 10]).unwrap(),
            desc: Mlu::alloc(1),
        };
        assert!(write_with(|io| write_ucr_bg(io, &v)).is_err());
        let d = dup_ucr_bg(&v);
        assert!(write_with(|io| write_ucr_bg(io, &d)).is_err());
        // a description with a single empty string writes two NULs
        let mut v2 = v.clone();
        v2.desc = Mlu::alloc(1);
        assert!(v2.desc.set_ascii(b"", b"", b""));
        assert_eq!(write_with(|io| write_ucr_bg(io, &v2)).unwrap(), ucr_bytes(&[7, 9], &[8, 10], b"\0\0"));
    }

    fn crd_bytes(parts: &[&[u8]]) -> Vec<u8> {
        let mut b = Vec::new();
        for p in parts {
            b.extend(be_u32(p.len() as u32));
            b.extend_from_slice(p);
        }
        b
    }

    #[test]
    fn crd_info_round_trip() {
        let blob = crd_bytes(&[b"Product", b"", b"CRD0", b"c1", b"d"]);
        let size = blob.len() as u32;
        let mut io = MemIo::open_read(&blob).unwrap();
        let m = read_crd_info(&mut io, size).unwrap();
        assert_eq!(io.tell(), size);
        // strings with a NUL in the middle are cut at the NUL
        let out = write_with(|io| write_crd_info(io, &m)).unwrap();
        // an empty string is stored as one NUL wide char (cmsMLUsetASCII), so it is written as two NULs
        let expect = crd_bytes(&[b"Product\0", b"\0\0", b"CRD0\0", b"c1\0", b"d\0"]);
        assert_eq!(out, expect);
        let d = dup_crd_info(&m).unwrap();
        assert_eq!(write_with(|io| write_crd_info(io, &d)).unwrap(), out);
    }

    #[test]
    fn crd_info_size_accounting() {
        let blob = crd_bytes(&[b"a", b"b", b"c", b"d", b"e"]);
        let size = blob.len() as u32;
        // one byte short: the last string does not fit
        let mut io = MemIo::open_read(&blob).unwrap();
        assert!(read_crd_info(&mut io, size - 1).is_err());
        // extra trailing tag bytes are ignored
        let mut io = MemIo::open_read(&blob).unwrap();
        assert!(read_crd_info(&mut io, size + 10).is_ok());
    }

    #[test]
    fn crd_info_missing_section_fails_only_when_empty() {
        let mut m = Mlu::alloc(1);
        assert!(write_with(|io| write_crd_info(io, &m)).is_err());
        // with one PS entry, the missing sections fall back to it (cmsMLUgetASCII best-match)
        assert!(m.set_ascii(CRD_LANGUAGE, b"#2", b"x"));
        let out = write_with(|io| write_crd_info(io, &m)).unwrap();
        assert_eq!(out, crd_bytes(&[b"x\0", b"x\0", b"x\0", b"x\0", b"x\0"]));
    }

    #[test]
    fn screening_read_clamps_channels() {
        let mut b = be_u32(5).to_vec();
        b.extend(be_u32(20));
        for i in 0..15u32 {
            b.extend(be_u32(0x0001_8000 + i)); // frequency
            b.extend(be_u32(0x0000_4000)); // angle
            b.extend(be_u32(i));
        }
        let mut io = MemIo::open_read(&b).unwrap();
        let s = read_screening(&mut io).unwrap();
        assert_eq!(s.flag, 5);
        assert_eq!(s.channels.len(), 15);
        assert_eq!(s.channels[2].spot_shape, 2);
        assert_eq!(s.channels[0].frequency, 1.5);
        assert_eq!(s.channels[0].screen_angle, 0.25);
        let out = write_with(|io| write_screening(io, &s)).unwrap();
        assert_eq!(out.len(), 8 + 15 * 12);
    }

    #[test]
    fn screening_write_limits() {
        let ch = ScreeningChannel { frequency: 1.0, screen_angle: 0.0, spot_shape: 0 };
        let ok = Screening { flag: 0, channels: vec![ch; 16] };
        assert_eq!(write_with(|io| write_screening(io, &ok)).unwrap().len(), 8 + 16 * 12);
        let too_many = Screening { flag: 0, channels: vec![ch; 17] };
        assert!(write_with(|io| write_screening(io, &too_many)).is_err());
        assert!(read_screening(&mut MemIo::open_read(&be_u32(1)).unwrap()).is_err());
    }

    #[test]
    fn viewing_conditions_round_trip() {
        let vc = ViewingConditions {
            illuminant_xyz: crate::types::CieXyz { X: 0.9642, Y: 1.0, Z: 0.8249 },
            surround_xyz: crate::types::CieXyz { X: 0.2, Y: 0.2, Z: 0.2 },
            illuminant_type: 3,
        };
        let out = write_with(|io| write_viewing_conditions(io, &vc)).unwrap();
        assert_eq!(out.len(), 28);
        let back = read_viewing_conditions(&mut MemIo::open_read(&out).unwrap()).unwrap();
        assert_eq!(back.illuminant_type, 3);
        assert!((back.illuminant_xyz.X - 0.9642).abs() < 1e-4);
        assert!(read_viewing_conditions(&mut MemIo::open_read(&out[..27]).unwrap()).is_err());
    }

    #[test]
    fn handlers_reject_foreign_values() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: 0x0400_0000 };
        let mut io = MemIo::open_write(64).unwrap();
        assert!(CrdInfoHandler.write(&cx, &mut io, &TagValue::Signature(0), 1).is_err());
        assert!(ScreeningHandler.dup(&TagValue::Signature(0), 1).is_err());
        assert!(ViewingConditionsHandler.dup(&TagValue::Signature(0), 1).is_err());
        assert!(UcrBgHandler.dup(&TagValue::Signature(0), 1).is_err());
    }
}
