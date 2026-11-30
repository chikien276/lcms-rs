//! Tag types `pseq` (profileSequenceDescType) and `psid` (profileSequenceIdType). C: src/cmstypes.c,
//! the "Type cmsSigProfileSequenceDescType" and "Type cmsSigProfileSequenceIdType" sections, with
//! `ReadEmbeddedText`, `SaveDescription` and the `ReadSeqID`/`WriteSeqID` callbacks. Unit: types-profile-sequence.
//!
//! The in-memory value is [`Seq`] (`cmsSEQ`, see named/seq.rs). An empty [`Mlu`] is the C NULL pointer. Both
//! writers emit the same bytes for an empty MLU as C emits for NULL: the MLU writer's empty placeholder
//! (count 0, record size 12) and the text writer's empty block.
//!
//! `Free` is `Drop`. `Dup` is [`Seq::dup`], which fails for an empty sequence as in C.
use super::common::{read_position_table, write_position_table};
use super::mluc::{read_mlu, write_mlu};
use super::text::{type_text_description_read, type_text_description_write, type_text_read};
use super::{HandlerCx, TagTypeHandler, TagValue};
use crate::error::Result;
use crate::io::codec::{read_type_base, read_u32, read_u64, write_type_base, write_u32, write_u64};
use crate::io::IoHandler;
use crate::named::{Mlu, ProfileSeqDesc, Seq};
use crate::sig::{TagTypeSig, TechnologySig};
use crate::types::ProfileId;

/// C: `sizeof(_cmsTagBase)`, the type signature plus four reserved bytes. Position-table offsets are relative
/// to the start of this base.
const TAG_BASE_SIZE: u32 = 8;

/// C: the ICC version at which `SaveDescription` switches from `desc` to `mluc` (4.0.0).
const ICC_VERSION_4: u32 = 0x0400_0000;

/// Wrong payload kind passed to a writer or `dup`. C has no equivalent (the `void*` is trusted).
fn bad_payload() -> crate::error::Error {
    cms_err!(Internal, "tag value is not a profile sequence")
}

/// Subtracts a fixed field of `n` bytes from the remaining tag size, failing when fewer remain.
/// C: `if (SizeOfTag < sizeof(X)) goto Error; SizeOfTag -= sizeof(X);`
fn take(size_of_tag: u32, n: u32) -> Result<u32> {
    size_of_tag
        .checked_sub(n)
        .ok_or_else(|| cms_err!(Read, "profile sequence: tag too small for its records"))
}

/// C: `ReadEmbeddedText` (src/cmstypes.c). Reads a type base and decodes the embedded value as `text`, `desc`
/// or `mluc`. Any other base type fails. C returns FALSE there and the caller reports failure; Rust returns `Err`.
///
/// `size_of_tag` is passed through unchanged. C does not reduce it by the bytes an earlier embedded value
/// used, and the text readers use it only as an upper bound, so the same value is passed here.
pub fn read_embedded_text(cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<Mlu> {
    let base = read_type_base(io)?;
    if base == TagTypeSig::TEXT {
        type_text_read(io, size_of_tag)
    } else if base == TagTypeSig::TEXT_DESCRIPTION {
        type_text_description_read(io, size_of_tag)
    } else if base == TagTypeSig::MULTI_LOCALIZED_UNICODE {
        read_mlu(cx.ctx, io, size_of_tag)
    } else {
        Err(cms_err!(UnknownExtension, "profile sequence: unsupported embedded text type {:#010x}", base.0))
    }
}

/// C: `SaveDescription` (src/cmstypes.c). Writes a type base and then a `desc` value when the ICC version is
/// below 4.0, or an `mluc` value otherwise. Each value is written with its writer's NULL-equivalent form for an
/// empty MLU.
pub fn save_description(cx: &HandlerCx, io: &mut dyn IoHandler, mlu: &Mlu) -> Result<()> {
    if cx.icc_version < ICC_VERSION_4 {
        write_type_base(io, TagTypeSig::TEXT_DESCRIPTION)?;
        type_text_description_write(io, mlu)
    } else {
        write_type_base(io, TagTypeSig::MULTI_LOCALIZED_UNICODE)?;
        write_mlu(io, Some(mlu))
    }
}

/// C: `Type_ProfileSequenceDesc_Read` (src/cmstypes.c). Reads the count, then for each record the device
/// manufacturer, model, attributes (u64), technology and two embedded texts (manufacturer and model).
///
/// FIDELITY: the remaining tag size is decremented only by the fixed fields, as in C. The embedded values
/// are given the size as it stands at that point. A count of 0 or above 255 fails in [`Seq::alloc`].
pub fn read_profile_sequence_desc(cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<Seq> {
    let count = read_u32(io)?;
    let mut sot = take(size_of_tag, 4)?;
    let mut seq =
        Seq::alloc(count).ok_or_else(|| cms_err!(Range, "profile sequence: invalid count {count}"))?;

    for d in seq.seq.iter_mut() {
        d.device_mfg = read_u32(io)?;
        sot = take(sot, 4)?;
        d.device_model = read_u32(io)?;
        sot = take(sot, 4)?;
        d.attributes = read_u64(io)?;
        sot = take(sot, 8)?;
        d.technology = TechnologySig(read_u32(io)?);
        sot = take(sot, 4)?;
        d.manufacturer = read_embedded_text(cx, io, sot)?;
        d.model = read_embedded_text(cx, io, sot)?;
    }
    Ok(seq)
}

/// C: `Type_ProfileSequenceDesc_Write` (src/cmstypes.c). Writes the count and, per record, the fixed fields
/// and the manufacturer and model texts through [`save_description`].
pub fn write_profile_sequence_desc(cx: &HandlerCx, io: &mut dyn IoHandler, seq: &Seq) -> Result<()> {
    write_u32(io, seq.seq.len() as u32)?;
    for d in &seq.seq {
        write_u32(io, d.device_mfg)?;
        write_u32(io, d.device_model)?;
        write_u64(io, d.attributes)?;
        write_u32(io, d.technology.0)?;
        save_description(cx, io, &d.manufacturer)?;
        save_description(cx, io, &d.model)?;
    }
    Ok(())
}

/// C: `ReadSeqID` (src/cmstypes.c). Position-table callback. Reads the 16-byte profile ID, then the embedded
/// description. `size_of_tag` is the element size from the position table.
fn read_seq_id(
    cx: &HandlerCx,
    io: &mut dyn IoHandler,
    d: &mut ProfileSeqDesc,
    size_of_tag: u32,
) -> Result<()> {
    let mut id = [0u8; 16];
    io.read(&mut id)?;
    d.profile_id = ProfileId(id);
    d.description = read_embedded_text(cx, io, size_of_tag)?;
    Ok(())
}

/// C: `Type_ProfileSequenceId_Read` (src/cmstypes.c). Reads the count, then the position table whose elements
/// are [`read_seq_id`] records.
///
/// FIDELITY: `BaseOffset` is `Tell - 8` in u32 wrapping arithmetic, as in C. The position table is read from
/// the current position, so the type base must already be consumed.
pub fn read_profile_sequence_id(cx: &HandlerCx, io: &mut dyn IoHandler, _size_of_tag: u32) -> Result<Seq> {
    let base_offset = io.tell().wrapping_sub(TAG_BASE_SIZE);
    let count = read_u32(io)?;
    let mut seq =
        Seq::alloc(count).ok_or_else(|| cms_err!(Range, "profile sequence: invalid count {count}"))?;
    read_position_table(io, count, base_offset, |io, i, size| {
        read_seq_id(cx, io, &mut seq.seq[i as usize], size)
    })?;
    Ok(seq)
}

/// C: `WriteSeqID` (src/cmstypes.c). Position-table callback. Writes the 16-byte profile ID, then the
/// description through [`save_description`].
fn write_seq_id(cx: &HandlerCx, io: &mut dyn IoHandler, d: &ProfileSeqDesc) -> Result<()> {
    io.write(&d.profile_id.0)?;
    save_description(cx, io, &d.description)
}

/// C: `Type_ProfileSequenceId_Write` (src/cmstypes.c). Writes the count and the position table (size 0 per
/// element, as in C). Needs a seekable `io` for the directory back-patch.
pub fn write_profile_sequence_id(cx: &HandlerCx, io: &mut dyn IoHandler, seq: &Seq) -> Result<()> {
    let base_offset = io.tell().wrapping_sub(TAG_BASE_SIZE);
    let n = seq.seq.len() as u32;
    write_u32(io, n)?;
    write_position_table(io, 0, n, base_offset, |io, i, _size| write_seq_id(cx, io, &seq.seq[i as usize]))
}

/// C: `Type_ProfileSequenceDesc_Dup` and `Type_ProfileSequenceId_Dup`. Both call `cmsDupProfileSequenceDescription`,
/// which fails for an empty sequence.
fn dup_seq(v: &TagValue) -> Result<TagValue> {
    match v {
        TagValue::ProfileSeq(s) => s
            .dup()
            .map(TagValue::ProfileSeq)
            .ok_or_else(|| cms_err!(Range, "profile sequence duplicate failed")),
        _ => Err(bad_payload()),
    }
}

/// Handler for `cmsSigProfileSequenceDescType` (`pseq`). `Type_ProfileSequenceDesc_Free` is `Drop`.
pub struct ProfileSequenceDescHandler;

impl TagTypeHandler for ProfileSequenceDescHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::PROFILE_SEQUENCE_DESC
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        read_profile_sequence_desc(cx, io, size_of_tag).map(|s| (TagValue::ProfileSeq(s), 1))
    }
    fn write(&self, cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::ProfileSeq(s) => write_profile_sequence_desc(cx, io, s),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        dup_seq(v)
    }
}

/// Handler for `cmsSigProfileSequenceIdType` (`psid`). `Type_ProfileSequenceId_Free` is `Drop`.
pub struct ProfileSequenceIdHandler;

impl TagTypeHandler for ProfileSequenceIdHandler {
    fn signature(&self) -> TagTypeSig {
        TagTypeSig::PROFILE_SEQUENCE_ID
    }
    fn read(&self, cx: &HandlerCx, io: &mut dyn IoHandler, size_of_tag: u32) -> Result<(TagValue, u32)> {
        read_profile_sequence_id(cx, io, size_of_tag).map(|s| (TagValue::ProfileSeq(s), 1))
    }
    fn write(&self, cx: &HandlerCx, io: &mut dyn IoHandler, v: &TagValue, _n_items: u32) -> Result<()> {
        match v {
            TagValue::ProfileSeq(s) => write_profile_sequence_id(cx, io, s),
            _ => Err(bad_payload()),
        }
    }
    fn dup(&self, v: &TagValue, _n_items: u32) -> Result<TagValue> {
        dup_seq(v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::io::MemIo;
    use alloc::vec::Vec;

    const V2: u32 = 0x0210_0000;
    const V4: u32 = 0x0400_0000;

    fn text(s: &[u8]) -> Mlu {
        let mut m = Mlu::alloc(1);
        assert!(m.set_ascii(&[0, 0], &[0, 0], s));
        m
    }

    /// `short` uses one-character texts. A `desc` value of text length L is 90 + 3L bytes with its base,
    /// and the writer pads it to a multiple of four. The C reader does not consume that padding, so a
    /// second embedded value after an unaligned `desc` reads misaligned (as in C). `L == 2` is aligned.
    fn sample(n: usize, short: bool) -> Seq {
        let mut s = Seq::alloc(n as u32).unwrap();
        for (i, d) in s.seq.iter_mut().enumerate() {
            d.device_mfg = 0x4150_504C + i as u32;
            d.device_model = 0x1234_5678 ^ i as u32;
            d.attributes = 0xFEED_0000_0000_0001 ^ i as u64;
            d.technology = TechnologySig::CRT_DISPLAY;
            d.profile_id = ProfileId([i as u8 + 1; 16]);
            if short {
                d.manufacturer = text(b"A");
                d.model = text(b"B");
            } else {
                d.manufacturer = text(b"Acme");
                d.model = text(b"Model X");
            }
            d.description = text(b"desc");
        }
        s
    }

    fn write_tag(
        cx: &HandlerCx,
        sig: TagTypeSig,
        f: impl Fn(&HandlerCx, &mut dyn IoHandler) -> Result<()>,
    ) -> Vec<u8> {
        let mut io = MemIo::open_write(4096).unwrap();
        write_type_base(&mut io, sig).unwrap();
        f(cx, &mut io as &mut dyn IoHandler).unwrap();
        let n = io.tell() as usize;
        io.data()[..n].to_vec()
    }

    #[test]
    fn save_description_picks_type_by_version() {
        let ctx = Context::new();
        let m = text(b"Hi");
        for (icc, sig) in [(V2, b"desc"), (0x0390_0000, b"desc"), (V4, b"mluc"), (0x0430_0000, b"mluc")] {
            let cx = HandlerCx { ctx: &ctx, icc_version: icc };
            let mut io = MemIo::open_write(64).unwrap();
            save_description(&cx, &mut io, &m).unwrap();
            assert_eq!(&io.data()[..4], sig, "icc {icc:#x}");
        }
    }

    #[test]
    fn desc_round_trip_both_versions() {
        let ctx = Context::new();
        for icc in [V2, V4] {
            let s = sample(3, icc == V2);
            let cx = HandlerCx { ctx: &ctx, icc_version: icc };
            let bytes = write_tag(&cx, TagTypeSig::PROFILE_SEQUENCE_DESC, |c, io| {
                write_profile_sequence_desc(c, io, &s)
            });
            let mut io = MemIo::open_read(&bytes).unwrap();
            read_type_base(&mut io).unwrap();
            let back = read_profile_sequence_desc(&cx, &mut io, bytes.len() as u32 - 8).unwrap();
            assert_eq!(io.tell() as usize, bytes.len());
            assert_eq!(back.seq.len(), 3);
            assert_eq!(back.seq[1].device_model, s.seq[1].device_model);
            assert_eq!(back.seq[2].attributes, s.seq[2].attributes);
            assert_eq!(back.seq[0].technology, TechnologySig::CRT_DISPLAY);
            // A `desc` read yields the ASCII and the V2 Unicode entries (two); an `mluc` read yields one.
            assert_eq!(back.seq[0].manufacturer.translations_count(), if icc == V2 { 2 } else { 1 });
            // Re-writing the read value reproduces the bytes.
            let again = write_tag(&cx, TagTypeSig::PROFILE_SEQUENCE_DESC, |c, io| {
                write_profile_sequence_desc(c, io, &back)
            });
            assert_eq!(again, bytes, "icc {icc:#x}");
        }
    }

    #[test]
    fn id_round_trip_both_versions() {
        let ctx = Context::new();
        for icc in [V2, V4] {
            let s = sample(2, false);
            let cx = HandlerCx { ctx: &ctx, icc_version: icc };
            let bytes =
                write_tag(&cx, TagTypeSig::PROFILE_SEQUENCE_ID, |c, io| write_profile_sequence_id(c, io, &s));
            let mut io = MemIo::open_read(&bytes).unwrap();
            read_type_base(&mut io).unwrap();
            let back = read_profile_sequence_id(&cx, &mut io, bytes.len() as u32 - 8).unwrap();
            assert_eq!(back.seq[1].profile_id, ProfileId([2; 16]));
            // A `desc` read yields the ASCII and the V2 Unicode entries; an `mluc` read yields what was written.
            let mut buf = [0u8; 8];
            assert_eq!(back.seq[0].description.get_ascii(&[0, 0], &[0, 0], Some(&mut buf)), 5);
            assert_eq!(&buf[..5], b"desc\0");
            let again = write_tag(&cx, TagTypeSig::PROFILE_SEQUENCE_ID, |c, io| {
                write_profile_sequence_id(c, io, &back)
            });
            assert_eq!(again, bytes, "icc {icc:#x}");
        }
    }

    #[test]
    fn id_offsets_are_relative_to_the_tag_base() {
        // Tag base at position 16: element offsets must be relative to it, not to the start of the stream.
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: V4 };
        let s = sample(2, false);
        let mut io = MemIo::open_write(512).unwrap();
        io.write(&[0xAA; 16]).unwrap();
        write_type_base(&mut io, TagTypeSig::PROFILE_SEQUENCE_ID).unwrap();
        write_profile_sequence_id(&cx, &mut io, &s).unwrap();
        let data = io.into_data();
        let mut rd = MemIo::open_read(&data).unwrap();
        rd.seek(16).unwrap();
        read_type_base(&mut rd).unwrap();
        let back = read_profile_sequence_id(&cx, &mut rd, (data.len() - 24) as u32).unwrap();
        assert_eq!(back.seq[0].profile_id, ProfileId([1; 16]));
        assert_eq!(back.seq[1].profile_id, ProfileId([2; 16]));
    }

    #[test]
    fn count_bounds_fail() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: V2 };
        for count in [0u32, 256, u32::MAX] {
            let mut data = count.to_be_bytes().to_vec();
            data.extend_from_slice(&[0u8; 64]);
            assert!(read_profile_sequence_desc(&cx, &mut MemIo::open_read(&data).unwrap(), 200).is_err());
            assert!(read_profile_sequence_id(&cx, &mut MemIo::open_read(&data).unwrap(), 200).is_err());
        }
    }

    #[test]
    fn size_of_tag_is_checked_for_fixed_fields() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: V4 };
        let s = sample(1, false);
        let bytes =
            write_tag(&cx, TagTypeSig::PROFILE_SEQUENCE_DESC, |c, io| write_profile_sequence_desc(c, io, &s));
        let body = bytes.len() as u32 - 8;
        // 4 (count) + 4 + 4 + 8 + 4 fixed bytes: a tag size of 24 is too small for the first record's
        // embedded texts only, and the fixed fields run out one byte short of 24.
        for sot in 0..=body {
            let mut io = MemIo::open_read(&bytes).unwrap();
            read_type_base(&mut io).unwrap();
            let r = read_profile_sequence_desc(&cx, &mut io, sot);
            if sot < 24 {
                assert!(r.is_err(), "sot {sot}");
            }
        }
        let mut io = MemIo::open_read(&bytes).unwrap();
        read_type_base(&mut io).unwrap();
        assert!(read_profile_sequence_desc(&cx, &mut io, body).is_ok());
    }

    #[test]
    fn unknown_embedded_type_fails() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: V4 };
        let mut data = Vec::new();
        data.extend_from_slice(&1u32.to_be_bytes());
        data.extend_from_slice(&[0; 4 + 4 + 8 + 4]);
        data.extend_from_slice(b"abcd\0\0\0\0\0\0\0\0");
        assert!(read_profile_sequence_desc(&cx, &mut MemIo::open_read(&data).unwrap(), 1000).is_err());
    }

    #[test]
    fn dup_matches_original_and_empty_fails() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: V4 };
        let s = sample(2, false);
        let h = ProfileSequenceDescHandler;
        let v = TagValue::ProfileSeq(s.clone());
        let d = h.dup(&v, 1).unwrap();
        let a = write_tag(&cx, TagTypeSig::PROFILE_SEQUENCE_DESC, |c, io| h.write(c, io, &v, 1));
        let b = write_tag(&cx, TagTypeSig::PROFILE_SEQUENCE_DESC, |c, io| h.write(c, io, &d, 1));
        assert_eq!(a, b);
        let empty = TagValue::ProfileSeq(Seq::default());
        assert!(ProfileSequenceIdHandler.dup(&empty, 1).is_err());
        assert!(h.write(&cx, &mut MemIo::open_write(8).unwrap(), &TagValue::Signature(0), 1).is_err());
    }

    #[test]
    fn handlers_report_their_signatures_and_one_item() {
        let ctx = Context::new();
        let cx = HandlerCx { ctx: &ctx, icc_version: V2 };
        let s = sample(1, false);
        let bytes =
            write_tag(&cx, TagTypeSig::PROFILE_SEQUENCE_ID, |c, io| write_profile_sequence_id(c, io, &s));
        assert_eq!(ProfileSequenceIdHandler.signature(), TagTypeSig::PROFILE_SEQUENCE_ID);
        let mut io = MemIo::open_read(&bytes).unwrap();
        read_type_base(&mut io).unwrap();
        let (v, n) = ProfileSequenceIdHandler.read(&cx, &mut io, bytes.len() as u32 - 8).unwrap();
        assert_eq!(n, 1);
        assert!(matches!(v, TagValue::ProfileSeq(_)));
    }
}
