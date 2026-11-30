//! Profile sequence glue: merges the `pseq` and `psid` tags into one [`Seq`], writes both, and compiles a
//! [`Seq`] from a list of profiles. C: cmsio1.c. Unit: io1-profile-sequence.
//!
//! C returns `cmsSEQ*` and NULL on failure. A tag that is absent, or that cannot be read, is `None` here
//! (C's `cmsReadTag` also returns NULL for both). `ContextID` is dropped (no plug-in contexts, D11).
use crate::error::Result;
use crate::named::{Mlu, ProfileSeqDesc, Seq};
use crate::profile::Profile;
use crate::sig::{TagSig, TechnologySig};
use crate::tagtypes::TagValue;
use alloc::sync::Arc;

/// C: `0x4000000` in `_cmsWriteProfileSequence`, the encoded version 4.0.0. The `psid` tag is written from
/// this version on.
const ICC_VERSION_4: u32 = 0x0400_0000;

/// C: `cmsReadTag` as a NULL-or-value. An error reading the tag is the same as an absent tag, as in C.
fn read_opt(p: &Profile, sig: TagSig) -> Option<Arc<TagValue>> {
    p.read_tag(sig).ok().flatten()
}

/// The `cmsSEQ` held by a decoded tag value. Any other variant is treated as absent.
fn seq_of(v: Option<&TagValue>) -> Option<&Seq> {
    match v {
        Some(TagValue::ProfileSeq(s)) => Some(s),
        _ => None,
    }
}

/// C: `_cmsReadProfileSequence` (src/cmsio1.c). Reads `pseq` and `psid` and merges them. The `pseq`
/// descriptions are the base. When both tags are present with the same count, each descriptor takes the
/// `psid` `ProfileID` and its `Description`, which replaces the `pseq` one (C leaks the old one). When the
/// counts differ, only the `pseq` copy is returned. `None` where C returns NULL.
pub fn read_profile_sequence(p: &Profile) -> Option<Seq> {
    let desc_v = read_opt(p, TagSig::PROFILE_SEQUENCE_DESC);
    let id_v = read_opt(p, TagSig::PROFILE_SEQUENCE_ID);
    let desc = seq_of(desc_v.as_deref());
    let id = seq_of(id_v.as_deref());

    match (desc, id) {
        (None, None) => None,
        (Some(d), None) => d.dup(),
        (None, Some(i)) => i.dup(),
        (Some(d), Some(i)) => {
            if d.seq.len() != i.seq.len() {
                return d.dup();
            }
            let mut new = d.dup()?;
            for (dst, src) in new.seq.iter_mut().zip(&i.seq) {
                dst.profile_id = src.profile_id;
                // C: cmsMLUdup of the psid description. A NULL source stays NULL, which is an empty Mlu here.
                dst.description = src.description.dup().unwrap_or_default();
            }
            Some(new)
        }
    }
}

/// C: `_cmsWriteProfileSequence` (src/cmsio1.c). Writes `pseq`, then `psid` when the encoded version is 4.0
/// or later. `Err` where C returns FALSE, and then the later tag is not written.
pub fn write_profile_sequence(p: &mut Profile, seq: &Seq) -> Result<()> {
    p.write_tag(TagSig::PROFILE_SEQUENCE_DESC, Some(TagValue::ProfileSeq(seq.clone())))?;
    if p.encoded_icc_version() >= ICC_VERSION_4 {
        p.write_tag(TagSig::PROFILE_SEQUENCE_ID, Some(TagValue::ProfileSeq(seq.clone())))?;
    }
    Ok(())
}

/// C: `GetMLUFromProfile` (src/cmsio1.c, static). Reads a text tag and duplicates its MLU. `None` where C
/// returns NULL (absent tag, or an MLU with no pool, which `cmsMLUdup` rejects).
fn get_mlu_from_profile(p: &Profile, sig: TagSig) -> Option<Mlu> {
    match read_opt(p, sig)?.as_ref() {
        TagValue::Mlu(m) => m.dup(),
        // Unreachable through the tag registry: the description tags only accept desc and mluc types.
        _ => None,
    }
}

/// One `cmsPSEQDESC` from a profile's header and tags (the body of the `_cmsCompileProfileSequence` loop).
fn compile_desc(h: &Profile) -> ProfileSeqDesc {
    // C: a NULL `cmsReadTag` leaves the technology at 0.
    let technology = match read_opt(h, TagSig::TECHNOLOGY).as_deref() {
        Some(TagValue::Signature(s)) => TechnologySig(*s),
        _ => TechnologySig::default(),
    };
    ProfileSeqDesc {
        device_mfg: h.header_manufacturer(),
        device_model: h.header_model(),
        attributes: h.header_attributes(),
        technology,
        profile_id: h.header_profile_id(),
        manufacturer: get_mlu_from_profile(h, TagSig::DEVICE_MFG_DESC).unwrap_or_default(),
        model: get_mlu_from_profile(h, TagSig::DEVICE_MODEL_DESC).unwrap_or_default(),
        description: get_mlu_from_profile(h, TagSig::PROFILE_DESCRIPTION).unwrap_or_default(),
    }
}

/// C: `_cmsCompileProfileSequence` (src/cmsio1.c). One descriptor per profile, in order. `None` when the
/// count is 0 or above 255 (`cmsAllocProfileSequenceDescription` refuses both).
pub fn compile_profile_sequence(profiles: &[&Profile]) -> Option<Seq> {
    let n = u32::try_from(profiles.len()).ok()?;
    let mut seq = Seq::alloc(n)?;
    for (ps, h) in seq.seq.iter_mut().zip(profiles) {
        *ps = compile_desc(h);
    }
    Some(seq)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::types::ProfileId;
    use alloc::vec;
    use alloc::vec::Vec;

    fn mlu(lang: &[u8], country: &[u8], s: &[u8]) -> Mlu {
        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(lang, country, s));
        m
    }

    fn desc(id: u8, text: &[u8]) -> ProfileSeqDesc {
        ProfileSeqDesc {
            device_mfg: 0x4150_504C,
            device_model: 7,
            attributes: 0x0102_0304_0506_0708,
            technology: TechnologySig::CRT_DISPLAY,
            profile_id: ProfileId([id; 16]),
            manufacturer: mlu(b"en", b"US", text),
            model: Mlu::default(),
            description: mlu(b"en", b"US", text),
        }
    }

    fn seq_of_descs(v: Vec<ProfileSeqDesc>) -> Seq {
        Seq { seq: v }
    }

    fn profile() -> Profile {
        Profile::placeholder(&Context::new())
    }

    #[test]
    fn read_none_when_both_absent() {
        assert!(read_profile_sequence(&profile()).is_none());
    }

    #[test]
    fn read_pseq_only_keeps_its_own_ids_and_descriptions() {
        let mut p = profile();
        p.write_tag(
            TagSig::PROFILE_SEQUENCE_DESC,
            Some(TagValue::ProfileSeq(seq_of_descs(vec![desc(1, b"pseq")]))),
        )
        .unwrap();
        let s = read_profile_sequence(&p).unwrap();
        assert_eq!(s.seq.len(), 1);
        assert_eq!(s.seq[0].profile_id, ProfileId([1; 16]));
        assert_eq!(s.seq[0].description.translations_count(), 1);
    }

    #[test]
    fn read_psid_only_is_returned_as_is() {
        let mut p = profile();
        p.write_tag(
            TagSig::PROFILE_SEQUENCE_ID,
            Some(TagValue::ProfileSeq(seq_of_descs(vec![desc(5, b"psid")]))),
        )
        .unwrap();
        let s = read_profile_sequence(&p).unwrap();
        assert_eq!(s.seq[0].profile_id, ProfileId([5; 16]));
    }

    #[test]
    fn read_merges_matching_counts_and_replaces_description() {
        let mut p = profile();
        p.write_tag(
            TagSig::PROFILE_SEQUENCE_DESC,
            Some(TagValue::ProfileSeq(seq_of_descs(vec![desc(1, b"pseq"), desc(2, b"pseq2")]))),
        )
        .unwrap();
        p.write_tag(
            TagSig::PROFILE_SEQUENCE_ID,
            Some(TagValue::ProfileSeq(seq_of_descs(vec![
                ProfileSeqDesc {
                    description: mlu(b"fr", b"FR", b"psid-a"),
                    profile_id: ProfileId([9; 16]),
                    ..Default::default()
                },
                ProfileSeqDesc { ..Default::default() },
            ]))),
        )
        .unwrap();
        let s = read_profile_sequence(&p).unwrap();
        assert_eq!(s.seq.len(), 2);
        // The ID comes from psid, and so does the description (an empty psid MLU becomes empty).
        assert_eq!(s.seq[0].profile_id, ProfileId([9; 16]));
        assert_eq!(s.seq[0].description.translations_codes(0), Some((*b"fr\0", *b"FR\0")));
        assert_eq!(s.seq[1].profile_id, ProfileId::default());
        assert_eq!(s.seq[1].description.translations_count(), 0);
        // The other fields stay the pseq ones.
        assert_eq!(s.seq[0].device_mfg, 0x4150_504C);
        assert_eq!(s.seq[0].manufacturer.translations_count(), 1);
    }

    #[test]
    fn read_mismatched_counts_returns_pseq_copy() {
        let mut p = profile();
        p.write_tag(
            TagSig::PROFILE_SEQUENCE_DESC,
            Some(TagValue::ProfileSeq(seq_of_descs(vec![desc(1, b"a")]))),
        )
        .unwrap();
        p.write_tag(
            TagSig::PROFILE_SEQUENCE_ID,
            Some(TagValue::ProfileSeq(seq_of_descs(vec![desc(4, b"b"), desc(5, b"c")]))),
        )
        .unwrap();
        let s = read_profile_sequence(&p).unwrap();
        assert_eq!(s.seq.len(), 1);
        assert_eq!(s.seq[0].profile_id, ProfileId([1; 16]));
    }

    #[test]
    fn write_v2_writes_only_pseq() {
        let mut p = profile();
        p.set_encoded_icc_version(0x0210_0000);
        write_profile_sequence(&mut p, &seq_of_descs(vec![desc(3, b"x")])).unwrap();
        assert!(p.read_tag(TagSig::PROFILE_SEQUENCE_DESC).unwrap().is_some());
        assert!(p.read_tag(TagSig::PROFILE_SEQUENCE_ID).unwrap().is_none());
    }

    #[test]
    fn write_v4_writes_both_tags() {
        let mut p = profile();
        p.set_encoded_icc_version(0x0400_0000);
        write_profile_sequence(&mut p, &seq_of_descs(vec![desc(3, b"x")])).unwrap();
        assert!(p.read_tag(TagSig::PROFILE_SEQUENCE_DESC).unwrap().is_some());
        assert!(p.read_tag(TagSig::PROFILE_SEQUENCE_ID).unwrap().is_some());
        // Both carry the ID, so the merge gives back the same ID.
        assert_eq!(read_profile_sequence(&p).unwrap().seq[0].profile_id, ProfileId([3; 16]));
    }

    #[test]
    fn write_empty_sequence_fails() {
        let mut p = profile();
        p.set_encoded_icc_version(0x0400_0000);
        assert!(write_profile_sequence(&mut p, &Seq { seq: Vec::new() }).is_err());
        assert!(p.read_tag(TagSig::PROFILE_SEQUENCE_ID).unwrap().is_none());
    }

    #[test]
    fn compile_fields_from_headers_and_tags() {
        let mut h = profile();
        h.set_header_attributes(0x1122_3344_5566_7788);
        h.set_header_manufacturer(0x4D4F_4E4B);
        h.set_header_model(0x0000_00AA);
        h.set_header_profile_id(ProfileId([0xEE; 16]));
        h.write_tag(TagSig::TECHNOLOGY, Some(TagValue::Signature(0x6463_616D))).unwrap();
        h.write_tag(TagSig::DEVICE_MFG_DESC, Some(TagValue::Mlu(mlu(b"en", b"US", b"Mfg")))).unwrap();
        h.write_tag(TagSig::PROFILE_DESCRIPTION, Some(TagValue::Mlu(mlu(b"de", b"DE", b"Desc")))).unwrap();

        let bare = profile();
        let s = compile_profile_sequence(&[&h, &bare]).unwrap();
        assert_eq!(s.seq.len(), 2);
        assert_eq!(s.seq[0].attributes, 0x1122_3344_5566_7788);
        assert_eq!(s.seq[0].device_mfg, 0x4D4F_4E4B);
        assert_eq!(s.seq[0].device_model, 0xAA);
        assert_eq!(s.seq[0].profile_id, ProfileId([0xEE; 16]));
        assert_eq!(s.seq[0].technology, TechnologySig::DIGITAL_CAMERA);
        assert_eq!(s.seq[0].manufacturer.translations_count(), 1);
        assert_eq!(s.seq[0].model.translations_count(), 0);
        assert_eq!(s.seq[0].description.translations_codes(0), Some((*b"de\0", *b"DE\0")));
        // No tags: technology 0, all MLUs NULL.
        assert_eq!(s.seq[1].technology, TechnologySig::default());
        assert_eq!(s.seq[1].manufacturer.translations_count(), 0);
        assert_eq!(s.seq[1].description.translations_count(), 0);
    }

    #[test]
    fn compile_count_bounds() {
        assert!(compile_profile_sequence(&[]).is_none());
        let p = profile();
        let many: Vec<&Profile> = (0..255).map(|_| &p).collect();
        assert_eq!(compile_profile_sequence(&many).unwrap().seq.len(), 255);
        let too_many: Vec<&Profile> = (0..256).map(|_| &p).collect();
        assert!(compile_profile_sequence(&too_many).is_none());
    }

    #[test]
    fn get_mlu_absent_or_empty_is_none() {
        let p = profile();
        assert!(get_mlu_from_profile(&p, TagSig::DEVICE_MODEL_DESC).is_none());
        // An empty MLU cannot be written (its duplicate fails), so the tag stays absent.
        let mut q = profile();
        assert!(q.write_tag(TagSig::DEVICE_MODEL_DESC, Some(TagValue::Mlu(Mlu::default()))).is_err());
        assert!(get_mlu_from_profile(&q, TagSig::DEVICE_MODEL_DESC).is_none());
    }
}
