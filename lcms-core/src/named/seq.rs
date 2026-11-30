//! Profile sequence descriptions (`cmsSEQ`). C: cmsnamed.c. Unit: pseq-dict.
//!
//! An empty [`Mlu`] stands for a C NULL `cmsMLU*` in a descriptor. Both duplicate to NULL
//! (`Mlu::dup` returns `None` for an empty pool), so `dup` maps the NULL result back to an empty `Mlu`.
use alloc::vec;

use super::{ProfileSeqDesc, Seq};
use crate::named::Mlu;
use crate::sig::TechnologySig;

/// C: `cmsDupProfileSequenceDescription` (src/cmsnamed.c), per-descriptor copy. Each MLU goes through
/// `cmsMLUdup`: a NULL or empty source yields NULL, which is represented here as an empty `Mlu`.
fn dup_desc(d: &ProfileSeqDesc) -> ProfileSeqDesc {
    fn dup_mlu(m: &Mlu) -> Mlu {
        m.dup().unwrap_or_default()
    }
    ProfileSeqDesc {
        device_mfg: d.device_mfg,
        device_model: d.device_model,
        attributes: d.attributes,
        technology: d.technology,
        profile_id: d.profile_id,
        manufacturer: dup_mlu(&d.manufacturer),
        model: dup_mlu(&d.model),
        description: dup_mlu(&d.description),
    }
}

impl Seq {
    /// C: `cmsAllocProfileSequenceDescription` (src/cmsnamed.c). Returns `None` when `n == 0` or
    /// `n > 255` (C's arbitrary cap on devicelink length). Descriptors start zeroed, with empty MLUs.
    pub fn alloc(n: u32) -> Option<Seq> {
        if n == 0 || n > 255 {
            return None;
        }
        Some(Seq { seq: vec![ProfileSeqDesc::default(); n as usize] })
    }

    /// C: `cmsFreeProfileSequenceDescription` (src/cmsnamed.c). Storage is released by `Drop`.
    pub fn free(self) {
        drop(self);
    }

    /// C: `cmsDupProfileSequenceDescription` (src/cmsnamed.c). Returns `None` when there are no
    /// descriptors: C calls `_cmsCalloc(n = 0, ...)`, which returns NULL in `_cmsCallocDefaultFn`
    /// (`Total == 0`), so the duplicate fails. Only a tag reader can produce such a `Seq`.
    pub fn dup(&self) -> Option<Seq> {
        if self.seq.is_empty() {
            return None;
        }
        Some(Seq { seq: self.seq.iter().map(dup_desc).collect() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::ProfileId;

    fn mlu_with(ascii: &[u8]) -> Mlu {
        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(b"en", b"US", ascii));
        m
    }

    #[test]
    fn alloc_bounds() {
        assert!(Seq::alloc(0).is_none());
        assert!(Seq::alloc(256).is_none());
        assert!(Seq::alloc(u32::MAX).is_none());
        assert_eq!(Seq::alloc(1).unwrap().seq.len(), 1);
        assert_eq!(Seq::alloc(255).unwrap().seq.len(), 255);
    }

    #[test]
    fn alloc_descriptors_are_zeroed_with_empty_mlus() {
        let s = Seq::alloc(3).unwrap();
        for d in &s.seq {
            assert_eq!(d.device_mfg, 0);
            assert_eq!(d.device_model, 0);
            assert_eq!(d.attributes, 0);
            assert_eq!(d.technology, TechnologySig::default());
            assert_eq!(d.profile_id, ProfileId::default());
            assert!(d.manufacturer.dup().is_none());
            assert!(d.model.dup().is_none());
            assert!(d.description.dup().is_none());
        }
    }

    #[test]
    fn dup_copies_fields_and_drops_empty_mlus_to_empty() {
        let mut s = Seq::alloc(2).unwrap();
        s.seq[0].device_mfg = 0x4150_504C;
        s.seq[0].device_model = 7;
        s.seq[0].attributes = 0x0123_4567_89AB_CDEF;
        s.seq[0].technology = TechnologySig::CRT_DISPLAY;
        s.seq[0].profile_id = ProfileId([9; 16]);
        s.seq[0].manufacturer = mlu_with(b"Acme");
        s.seq[1].description = mlu_with(b"desc");
        let d = s.dup().unwrap();
        assert_eq!(d.seq.len(), 2);
        assert_eq!(d.seq[0].device_mfg, 0x4150_504C);
        assert_eq!(d.seq[0].device_model, 7);
        assert_eq!(d.seq[0].attributes, 0x0123_4567_89AB_CDEF);
        assert_eq!(d.seq[0].technology, TechnologySig::CRT_DISPLAY);
        assert_eq!(d.seq[0].profile_id, ProfileId([9; 16]));
        assert_eq!(d.seq[0].manufacturer.translations_count(), 1);
        assert!(d.seq[0].model.dup().is_none());
        assert!(d.seq[0].description.dup().is_none());
        assert!(d.seq[1].manufacturer.dup().is_none());
        assert_eq!(d.seq[1].description.translations_count(), 1);
    }

    #[test]
    fn dup_of_empty_sequence_is_none() {
        let s = Seq { seq: alloc::vec::Vec::new() };
        assert!(s.dup().is_none());
    }
}
