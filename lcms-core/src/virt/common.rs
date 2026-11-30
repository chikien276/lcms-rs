//! Shared helpers for the virtual profile creators. C: static `SetTextTags`, `SetSeqDescTag` and `IsPCS`
//! (src/cmsvirt.c). Unit: virt-common-simple.
//!
//! `set_text_tags` and `set_seq_desc_tag` write through `Profile::write_tag` and `write_profile_sequence`,
//! so the tag order (and therefore the tag table order in saved bytes) matches C.
use crate::error::Result;
use crate::iccio::seq::write_profile_sequence;
use crate::named::codec::WChar;
use crate::named::{Mlu, Seq};
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, TagSig};
use crate::tagtypes::TagValue;
use alloc::vec::Vec;

/// C: the copyright string of `SetTextTags`.
const COPYRIGHT_TEXT: &str = "No copyright, use freely";

/// C: `wchar_t` string literal. Code points map one to one, as in C on a 32-bit `wchar_t` platform.
fn wide(s: &str) -> Vec<WChar> {
    s.chars().map(|c| c as WChar).collect()
}

/// C: static `SetTextTags` (src/cmsvirt.c). Writes the `en/US` description MLU, then the copyright MLU
/// ("No copyright, use freely"). The description and copyright tags are written in that order.
pub fn set_text_tags(p: &mut Profile, description: &str) -> Result<()> {
    let mut desc = Mlu::alloc(1);
    let mut copy = Mlu::alloc(1);
    if !desc.set_wide(b"en", b"US", &wide(description)) || !copy.set_wide(b"en", b"US", &wide(COPYRIGHT_TEXT)) {
        return Err(cms_err!(Internal, "SetTextTags: MLU allocation failed"));
    }
    p.write_tag(TagSig::PROFILE_DESCRIPTION, Some(TagValue::Mlu(desc)))?;
    p.write_tag(TagSig::COPYRIGHT, Some(TagValue::Mlu(copy)))?;
    Ok(())
}

/// C: static `SetSeqDescTag` (src/cmsvirt.c). Writes a one-entry profile sequence description.
///
/// Quirk, replicated (PLAN 4.2): C intends the manufacturer to be "Little CMS" and the model to be
/// `model`, but `cmsAllocProfileSequenceDescription` leaves `Manufacturer`, `Model` and `Description` NULL,
/// and `cmsMLUsetASCII(NULL, ...)` returns FALSE without writing. The written descriptor therefore has
/// empty (NULL) manufacturer and model MLUs, and `model` is never used. Output bytes match C, so the
/// same happens here: the descriptor's MLUs stay empty and `model` is ignored.
pub fn set_seq_desc_tag(p: &mut Profile, _model: &str) -> Result<()> {
    let seq = Seq::alloc(1).ok_or_else(|| cms_err!(Internal, "SetSeqDescTag: sequence allocation failed"))?;
    write_profile_sequence(p, &seq)
}

/// C: static `IsPCS` (src/cmsvirt.c). True for XYZ and Lab, the two profile connection spaces.
pub fn is_pcs(cs: ColorSpaceSig) -> bool {
    cs == ColorSpaceSig::XYZ || cs == ColorSpaceSig::LAB
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::io::FixedClock;
    use crate::sig::ColorSpaceSig;
    use crate::types::DateTime;

    #[test]
    fn is_pcs_xyz_and_lab_only() {
        assert!(is_pcs(ColorSpaceSig::XYZ));
        assert!(is_pcs(ColorSpaceSig::LAB));
        assert!(!is_pcs(ColorSpaceSig::RGB));
        assert!(!is_pcs(ColorSpaceSig::GRAY));
        assert!(!is_pcs(ColorSpaceSig::CMYK));
        assert!(!is_pcs(ColorSpaceSig(0)));
    }

    #[test]
    fn text_tags_are_written_with_copyright() {
        let ctx = Context::default();
        let mut p = Profile::placeholder(&ctx);
        set_text_tags(&mut p, "sRGB built-in").unwrap();
        let d = p.read_tag(TagSig::PROFILE_DESCRIPTION).unwrap().expect("description");
        let c = p.read_tag(TagSig::COPYRIGHT).unwrap().expect("copyright");
        let mut buf = [0u8; 64];
        match (&*d, &*c) {
            (TagValue::Mlu(d), TagValue::Mlu(c)) => {
                let n = d.get_ascii(b"en", b"US", Some(&mut buf)) as usize;
                assert_eq!(&buf[..n - 1], b"sRGB built-in");
                let n = c.get_ascii(b"en", b"US", Some(&mut buf)) as usize;
                assert_eq!(&buf[..n - 1], b"No copyright, use freely");
            }
            _ => panic!("text tags must be MLUs"),
        }
    }

    #[test]
    fn text_tag_order_description_then_copyright() {
        let ctx = Context::default();
        let mut p = Profile::placeholder_with_clock(&ctx, &FixedClock(DateTime::default()));
        set_text_tags(&mut p, "x").unwrap();
        let sigs: Vec<TagSig> = p.tags.iter().map(|t| t.sig).collect();
        assert_eq!(sigs, [TagSig::PROFILE_DESCRIPTION, TagSig::COPYRIGHT]);
    }

    #[test]
    fn seq_desc_tag_has_one_empty_descriptor() {
        let ctx = Context::default();
        let mut p = Profile::placeholder(&ctx);
        set_seq_desc_tag(&mut p, "Linearization built-in").unwrap();
        let v = p.read_tag(TagSig::PROFILE_SEQUENCE_DESC).unwrap().expect("pseq");
        match &*v {
            TagValue::ProfileSeq(s) => {
                // C leaves the MLUs NULL (see set_seq_desc_tag), so they are empty here.
                assert_eq!(s.seq.len(), 1);
                assert_eq!(s.seq[0].device_mfg, 0);
                assert_eq!(s.seq[0].attributes, 0);
                assert_eq!(s.seq[0].manufacturer.translations_count(), 0);
                assert_eq!(s.seq[0].model.translations_count(), 0);
            }
            _ => panic!("pseq must be a profile sequence"),
        }
    }
}
