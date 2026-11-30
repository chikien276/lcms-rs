//! Tag directory: lookup, slot creation and deletion, link queries, and the bodies of `cmsWriteRawTag` and
//! `cmsLinkTag`. Unit: io0-tag-dir. C: cmsio0.c (`SearchOneTag`, `_cmsSearchTag`, `_cmsDeleteTagByPos`,
//! `_cmsNewTag`, `cmsIsTag`, `freeOneTag`, `IsTypeSupported`, `cmsLinkTag`, `cmsTagLinkedTo`, `cmsWriteRawTag`,
//! `_cmsGetTagTrueType`).
//!
//! The C directory is seven parallel arrays indexed by position. Here it is `Profile::tags`, one [`TagSlot`]
//! per position. A position is stable: deleting a payload keeps the slot, and the directory never shrinks.
//!
//! Wiring: the public `cmsWriteRawTag` and `cmsLinkTag` are `Profile::write_raw_tag` and `Profile::link_tag` in
//! `tagrw.rs` (unit io0-tag-rw). Their bodies are [`Profile::dir_write_raw_tag`] and [`Profile::dir_link_tag`].
use super::{Profile, TagSlot};
use crate::alloc_util::try_dup;
use crate::error::{ErrorCode, Result};
use crate::sig::{TagSig, TagTypeSig, MAX_TYPES_IN_LCMS_PLUGIN};
use crate::tagtypes::TagDescriptor;
use crate::types::MAX_TABLE_TAG;
use alloc::vec::Vec;
use core::cell::OnceCell;

/// Links followed by [`Profile::search_tag`] before it gives up. An acyclic chain visits distinct signatures,
/// and the directory holds at most `MAX_TABLE_TAG` of them, so a valid chain has at most `MAX_TABLE_TAG - 1`
/// links. Reaching this bound therefore means the chain is cyclic.
///
/// DIVERGENCE(io0-tag-dir): C loops forever on a cyclic link chain. Rust returns `None` (not found).
const MAX_LINK_HOPS: usize = MAX_TABLE_TAG;

/// C: a `TagLinked` value of 0 means "not linked".
fn link_of(slot: &TagSlot) -> Option<TagSig> {
    slot.linked.filter(|s| s.0 != 0)
}

/// C: `TagLinked[i] = dest` where a zero `dest` is stored as "not linked".
fn nonzero(s: TagSig) -> Option<TagSig> {
    if s.0 == 0 {
        None
    } else {
        Some(s)
    }
}

impl TagSlot {
    /// C: `TagPtrs[i] != NULL`. True when a raw or decoded payload is held.
    fn has_payload(&self) -> bool {
        self.raw.is_some() || self.cooked.get().is_some()
    }

    /// C: the payload half of `freeOneTag`. `TagPtrs[i] = NULL` without touching `TagSaveAsRaw`.
    fn clear_payload(&mut self) {
        self.raw = None;
        self.cooked.take();
    }
}

/// One directory position, as the C parallel arrays would show it. Test hook for the differential tests.
#[doc(hidden)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirEntry {
    /// C: `TagNames[i]`
    pub sig: TagSig,
    /// C: `TagLinked[i]`, with 0 as `None`
    pub linked: Option<TagSig>,
    /// C: `TagOffsets[i]`
    pub offset: u32,
    /// C: `TagSizes[i]`
    pub size: u32,
    /// C: `TagSaveAsRaw[i]`
    pub save_as_raw: bool,
    /// C: `TagPtrs[i] != NULL`
    pub has_payload: bool,
    /// C: `TagTypeHandlers[i] != NULL`
    pub has_handler: bool,
}

/// C: `IsTypeSupported` (static). True when `ty` is one of the first `MAX_TYPES_IN_LCMS_PLUGIN` supported types
/// of the descriptor. Entries past the cap are never looked at.
pub fn is_type_supported(desc: &TagDescriptor, ty: TagTypeSig) -> bool {
    desc.supported_types.iter().take(MAX_TYPES_IN_LCMS_PLUGIN).any(|t| *t == ty)
}

impl Profile {
    /// C: `SearchOneTag` (static). Position of the first slot named `sig`, or `None`.
    pub fn search_one_tag(&self, sig: TagSig) -> Option<usize> {
        self.tags.iter().position(|t| t.sig == sig)
    }

    /// C: `_cmsSearchTag`. Position of `sig`. With `follow_links`, the position of the end of its link chain is
    /// returned instead, and a link to a missing signature gives `None`.
    ///
    /// DIVERGENCE(io0-tag-dir): a cyclic chain gives `None` after `MAX_LINK_HOPS` links (C does not terminate).
    pub fn search_tag(&self, sig: TagSig, follow_links: bool) -> Option<usize> {
        let mut sig = sig;
        let mut hops = 0usize;
        loop {
            let n = self.search_one_tag(sig)?;
            if !follow_links {
                return Some(n);
            }
            match link_of(&self.tags[n]) {
                None => return Some(n),
                Some(next) => {
                    hops += 1;
                    if hops >= MAX_LINK_HOPS {
                        self.ctx.warn(ErrorCode::CorruptionDetected, "Cyclic tag link ignored");
                        return None;
                    }
                    sig = next;
                }
            }
        }
    }

    /// C: `cmsIsTag`. Existence check. Links are not followed.
    pub fn is_tag(&self, sig: TagSig) -> bool {
        self.search_tag(sig, false).is_some()
    }

    /// C: `_cmsDeleteTagByPos`. Frees the payload of slot `i` and clears `save_as_raw`. The slot and its
    /// handler stay, as in C.
    ///
    /// DIVERGENCE(io0-tag-dir): C frees a decoded payload only when the slot has a type handler, so a decoded
    /// payload without a handler leaks. Rust drops it in every case. No API path builds that state.
    /// An index past the end is ignored (C reads past the array there).
    pub fn delete_tag_by_pos(&mut self, i: usize) {
        if let Some(slot) = self.tags.get_mut(i) {
            if slot.has_payload() {
                slot.clear_payload();
                slot.save_as_raw = false;
            }
        }
    }

    /// C: `_cmsNewTag`. Returns the position for `sig`. An existing slot keeps its position, its payload is
    /// deleted, and its offset, size, link, raw flag and handler stay as they were. A new slot is appended with
    /// zeroed fields and signature 0, because C leaves `TagNames[i]` unset and the caller names the slot. Fails with
    /// `Range` once the directory holds `MAX_TABLE_TAG` slots.
    pub fn new_tag(&mut self, sig: TagSig) -> Result<usize> {
        if let Some(i) = self.search_tag(sig, false) {
            self.delete_tag_by_pos(i);
            return Ok(i);
        }
        if self.tags.len() >= MAX_TABLE_TAG {
            return Err(cms_err!(Range, "Too many tags ({})", MAX_TABLE_TAG));
        }
        self.tags.push(TagSlot::new(TagSig(0)));
        Ok(self.tags.len() - 1)
    }

    /// C: `freeOneTag` (static). Frees the payload of slot `i` and keeps `save_as_raw`. Out-of-range indices are
    /// ignored.
    pub fn free_one_tag(&mut self, i: usize) {
        if let Some(slot) = self.tags.get_mut(i) {
            slot.clear_payload();
        }
    }

    /// C: `_cmsGetTagTrueType`. Signature of the type handler of `sig` (links are followed). `None` when the tag is
    /// missing or has no handler.
    pub fn tag_true_type(&self, sig: TagSig) -> Option<TagTypeSig> {
        let n = self.search_tag(sig, true)?;
        self.tags[n].handler_ref().map(|h| h.signature())
    }

    /// C: `cmsTagLinkedTo`. The link target of `sig` (not followed further). `None` when the tag is missing or
    /// not linked.
    pub fn tag_linked_to(&self, sig: TagSig) -> Option<TagSig> {
        let n = self.search_tag(sig, false)?;
        link_of(&self.tags[n])
    }

    /// C: `cmsLinkTag`. Body of `Profile::link_tag` (tagrw.rs). Makes `sig` a slot that links to `dest` and holds
    /// no payload. `dest` is not checked against the directory. The handler is left alone, as in C.
    pub fn dir_link_tag(&mut self, sig: TagSig, dest: TagSig) -> Result<()> {
        let i = self.new_tag(sig)?;
        let slot = &mut self.tags[i];
        slot.sig = sig;
        slot.save_as_raw = false;
        slot.linked = nonzero(dest);
        slot.clear_payload();
        slot.size = 0;
        slot.offset = 0;
        Ok(())
    }

    /// C: `cmsWriteRawTag`. Body of `Profile::write_raw_tag` (tagrw.rs). Stores a copy of `data` as a raw payload.
    /// The offset is kept for an existing slot, as in C. An empty or over-cap copy fails with the slot left as a
    /// placeholder (signature 0, raw flag set), which is what C does when `_cmsDupMem` returns NULL.
    pub fn dir_write_raw_tag(&mut self, sig: TagSig, data: &[u8]) -> Result<()> {
        let i = self.new_tag(sig)?;
        let slot = &mut self.tags[i];
        slot.save_as_raw = true;
        slot.sig = sig;
        slot.linked = None;
        slot.handler = None;
        slot.read_handler.take();
        slot.clear_payload();
        // C: `TagSizes[i] = Size` (a u32 parameter, so a longer slice truncates the same way).
        slot.size = data.len() as u32;
        match try_dup(data) {
            Ok(copy) => {
                slot.raw = Some(copy);
                Ok(())
            }
            Err(e) => {
                slot.sig = TagSig(0);
                Err(e)
            }
        }
    }

    /// Test hook for the differential tests: the whole directory, one entry per position (C: all parallel arrays
    /// up to `TagCount`).
    #[doc(hidden)]
    pub fn tag_dir_entries(&self) -> Vec<DirEntry> {
        self.tags
            .iter()
            .map(|t| DirEntry {
                sig: t.sig,
                linked: link_of(t),
                offset: t.offset,
                size: t.size,
                save_as_raw: t.save_as_raw,
                has_payload: t.has_payload(),
                has_handler: t.handler_ref().is_some(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::error::Result as LcmsResult;
    use crate::io::IoHandler;
    use crate::tagtypes::{HandlerCx, TagTypeHandler, TagValue};
    use alloc::borrow::Cow;
    use alloc::sync::Arc;
    use alloc::vec;

    fn sig(n: u32) -> TagSig {
        TagSig(0x4100_0000 + n)
    }

    /// Adds `sig` with the offset and size given, as a plain directory slot (no payload, no link).
    fn push(p: &mut Profile, s: TagSig, offset: u32, size: u32) {
        assert!(p.push_raw_tag_slot(s, offset, size));
    }

    /// Handler stub. Only `signature` is used by the tests.
    struct Stub(TagTypeSig);
    impl TagTypeHandler for Stub {
        fn signature(&self) -> TagTypeSig {
            self.0
        }
        fn read(&self, _: &HandlerCx, _: &mut dyn IoHandler, _: u32) -> LcmsResult<(TagValue, u32)> {
            Err(cms_err!(Internal, "stub"))
        }
        fn write(&self, _: &HandlerCx, _: &mut dyn IoHandler, _: &TagValue, _: u32) -> LcmsResult<()> {
            Err(cms_err!(Internal, "stub"))
        }
        fn dup(&self, _: &TagValue, _: u32) -> LcmsResult<TagValue> {
            Err(cms_err!(Internal, "stub"))
        }
    }

    #[test]
    fn search_finds_first_match_and_misses() {
        let mut p = Profile::placeholder(&Context::new());
        push(&mut p, sig(1), 0, 0);
        push(&mut p, sig(2), 0, 0);
        push(&mut p, sig(1), 0, 0);
        assert_eq!(p.search_one_tag(sig(1)), Some(0));
        assert_eq!(p.search_one_tag(sig(2)), Some(1));
        assert_eq!(p.search_one_tag(sig(9)), None);
        assert!(p.is_tag(sig(2)) && !p.is_tag(sig(9)));
    }

    #[test]
    fn search_follows_chain_to_its_end() {
        let mut p = Profile::placeholder(&Context::new());
        push(&mut p, sig(1), 0, 0);
        push(&mut p, sig(2), 0, 0);
        push(&mut p, sig(3), 0, 0);
        p.dir_link_tag(sig(1), sig(2)).unwrap();
        p.dir_link_tag(sig(2), sig(3)).unwrap();
        assert_eq!(p.search_tag(sig(1), false), Some(0));
        assert_eq!(p.search_tag(sig(1), true), Some(2));
        assert_eq!(p.search_tag(sig(3), true), Some(2));
    }

    #[test]
    fn search_follow_to_missing_target_is_none() {
        let mut p = Profile::placeholder(&Context::new());
        push(&mut p, sig(1), 0, 0);
        p.dir_link_tag(sig(1), sig(7)).unwrap();
        assert_eq!(p.search_tag(sig(1), false), Some(0));
        assert_eq!(p.search_tag(sig(1), true), None);
    }

    #[test]
    fn cyclic_links_terminate() {
        let mut p = Profile::placeholder(&Context::new());
        push(&mut p, sig(1), 0, 0);
        push(&mut p, sig(2), 0, 0);
        p.dir_link_tag(sig(1), sig(2)).unwrap();
        p.dir_link_tag(sig(2), sig(1)).unwrap();
        assert_eq!(p.search_tag(sig(1), true), None);
        assert_eq!(p.search_tag(sig(1), false), Some(0));
        // Self link.
        let mut q = Profile::placeholder(&Context::new());
        q.dir_link_tag(sig(5), sig(5)).unwrap();
        assert_eq!(q.search_tag(sig(5), true), None);
    }

    #[test]
    fn longest_acyclic_chain_is_followed() {
        // 100 slots, each linked to the next: 99 links, the last one unlinked. Must not hit the cycle bound.
        let mut p = Profile::placeholder(&Context::new());
        for k in 0..MAX_TABLE_TAG as u32 {
            push(&mut p, sig(k), 0, 0);
        }
        for k in 0..(MAX_TABLE_TAG as u32 - 1) {
            p.tags[k as usize].linked = Some(sig(k + 1));
        }
        assert_eq!(p.search_tag(sig(0), true), Some(MAX_TABLE_TAG - 1));
    }

    #[test]
    fn new_tag_appends_then_caps() {
        let mut p = Profile::placeholder(&Context::new());
        for k in 0..MAX_TABLE_TAG as u32 {
            assert_eq!(p.new_tag(sig(k)).unwrap(), k as usize);
        }
        assert_eq!(p.tags.len(), MAX_TABLE_TAG);
        // C leaves a new slot unnamed (signature 0) until the caller names it.
        assert!(p.tags.iter().all(|t| t.sig == TagSig(0)));
        let e = p.new_tag(sig(500)).unwrap_err();
        assert_eq!(e.code, ErrorCode::Range);
        // Existing names are found at the cap, so they are reused.
        let mut q = Profile::placeholder(&Context::new());
        for k in 0..MAX_TABLE_TAG as u32 {
            q.dir_link_tag(sig(k), TagSig(0)).unwrap();
        }
        assert_eq!(q.new_tag(sig(3)).unwrap(), 3);
        assert_eq!(q.tags.len(), MAX_TABLE_TAG);
        assert!(q.new_tag(sig(500)).is_err());
    }

    #[test]
    fn new_tag_existing_keeps_position_and_drops_payload() {
        let mut p = Profile::placeholder(&Context::new());
        push(&mut p, sig(1), 10, 20);
        push(&mut p, sig(2), 30, 40);
        p.dir_write_raw_tag(sig(2), &[1, 2, 3]).unwrap();
        p.tags[1].cooked.set(Arc::new(TagValue::Signature(1))).ok();
        assert_eq!(p.new_tag(sig(2)).unwrap(), 1);
        assert_eq!(p.tags.len(), 2);
        assert!(!p.tags[1].save_as_raw);
        assert!(!p.tags[1].has_payload());
        // offset and size are not touched by _cmsNewTag itself.
        assert_eq!((p.tags[1].offset, p.tags[1].size), (30, 3));
    }

    #[test]
    fn delete_by_pos_keeps_slot_and_handler() {
        let mut p = Profile::placeholder(&Context::new());
        p.dir_write_raw_tag(sig(1), &[9; 4]).unwrap();
        p.tags[0].handler = Some(Arc::new(Stub(TagTypeSig::XYZ)));
        p.delete_tag_by_pos(0);
        assert_eq!(p.tags.len(), 1);
        assert!(!p.tags[0].save_as_raw && !p.tags[0].has_payload());
        assert!(p.tags[0].handler.is_some());
        // Out of range: no panic, no change.
        p.delete_tag_by_pos(7);
        assert_eq!(p.tags.len(), 1);
    }

    #[test]
    fn delete_by_pos_drops_decoded_payload() {
        let mut p = Profile::placeholder(&Context::new());
        push(&mut p, sig(1), 0, 0);
        p.tags[0].cooked.set(Arc::new(TagValue::Signature(7))).ok();
        assert!(p.tags[0].has_payload());
        p.delete_tag_by_pos(0);
        assert!(p.tags[0].cooked.get().is_none());
    }

    #[test]
    fn free_one_tag_keeps_raw_flag() {
        let mut p = Profile::placeholder(&Context::new());
        p.dir_write_raw_tag(sig(1), &[1, 2]).unwrap();
        p.free_one_tag(0);
        assert!(p.tags[0].save_as_raw);
        assert!(!p.tags[0].has_payload());
        assert_eq!(p.tags[0].size, 2);
        p.free_one_tag(5); // ignored
    }

    #[test]
    fn write_raw_tag_stores_copy() {
        let mut p = Profile::placeholder(&Context::new());
        p.dir_write_raw_tag(sig(1), &[1, 2, 3]).unwrap();
        let e = &p.tag_dir_entries()[0];
        assert_eq!(e.sig, sig(1));
        assert!(e.save_as_raw && e.has_payload && !e.has_handler);
        assert_eq!((e.offset, e.size, e.linked), (0, 3, None));
        assert_eq!(p.tags[0].raw.as_deref(), Some(&[1u8, 2, 3][..]));
    }

    #[test]
    fn write_raw_tag_keeps_offset_of_existing_slot() {
        let mut p = Profile::placeholder(&Context::new());
        push(&mut p, sig(1), 128, 4);
        p.dir_write_raw_tag(sig(1), &[0; 8]).unwrap();
        assert_eq!((p.tags[0].offset, p.tags[0].size), (128, 8));
    }

    #[test]
    fn write_raw_tag_empty_leaves_placeholder() {
        let mut p = Profile::placeholder(&Context::new());
        let e = p.dir_write_raw_tag(sig(1), &[]).unwrap_err();
        assert_eq!(e.code, ErrorCode::Range);
        assert_eq!(p.tags.len(), 1);
        let d = &p.tag_dir_entries()[0];
        assert_eq!(d.sig, TagSig(0));
        assert!(d.save_as_raw && !d.has_payload);
        assert_eq!(d.size, 0);
        // The placeholder is not found by its real name any more.
        assert!(!p.is_tag(sig(1)));
    }

    #[test]
    fn write_raw_tag_clears_link_and_handler() {
        let mut p = Profile::placeholder(&Context::new());
        push(&mut p, sig(1), 0, 0);
        p.dir_link_tag(sig(1), sig(2)).unwrap();
        p.tags[0].handler = Some(Arc::new(Stub(TagTypeSig::XYZ)));
        p.dir_write_raw_tag(sig(1), &[5]).unwrap();
        assert_eq!(p.tags[0].linked, None);
        assert!(p.tags[0].handler.is_none());
    }

    #[test]
    fn link_tag_zeroes_extent_and_keeps_handler() {
        let mut p = Profile::placeholder(&Context::new());
        p.dir_write_raw_tag(sig(1), &[1, 2, 3]).unwrap();
        p.tags[0].offset = 77;
        p.tags[0].handler = Some(Arc::new(Stub(TagTypeSig::XYZ)));
        p.dir_link_tag(sig(1), sig(2)).unwrap();
        let e = &p.tag_dir_entries()[0];
        assert_eq!(e.sig, sig(1));
        assert_eq!(e.linked, Some(sig(2)));
        assert_eq!((e.offset, e.size), (0, 0));
        assert!(!e.save_as_raw && !e.has_payload);
        assert!(e.has_handler);
    }

    #[test]
    fn link_to_zero_is_not_linked() {
        let mut p = Profile::placeholder(&Context::new());
        p.dir_link_tag(sig(1), TagSig(0)).unwrap();
        assert_eq!(p.tags[0].linked, None);
        assert_eq!(p.tag_linked_to(sig(1)), None);
        assert_eq!(p.search_tag(sig(1), true), Some(0));
    }

    #[test]
    fn tag_linked_to_reports_direct_target() {
        let mut p = Profile::placeholder(&Context::new());
        p.dir_link_tag(sig(1), sig(2)).unwrap();
        p.dir_link_tag(sig(2), sig(3)).unwrap();
        assert_eq!(p.tag_linked_to(sig(1)), Some(sig(2)));
        assert_eq!(p.tag_linked_to(sig(2)), Some(sig(3)));
        assert_eq!(p.tag_linked_to(sig(9)), None);
    }

    #[test]
    fn tag_true_type_follows_links_and_needs_handler() {
        let mut p = Profile::placeholder(&Context::new());
        push(&mut p, sig(1), 0, 0);
        assert_eq!(p.tag_true_type(sig(1)), None);
        p.tags[0].handler = Some(Arc::new(Stub(TagTypeSig::CURVE)));
        assert_eq!(p.tag_true_type(sig(1)), Some(TagTypeSig::CURVE));
        p.dir_link_tag(sig(2), sig(1)).unwrap();
        assert_eq!(p.tag_true_type(sig(2)), Some(TagTypeSig::CURVE));
        assert_eq!(p.tag_true_type(sig(9)), None);
    }

    #[test]
    fn is_type_supported_caps_at_twenty() {
        let mut types: Vec<TagTypeSig> = (0..25).map(|k| TagTypeSig(0x1000 + k)).collect();
        // The 21st entry (index 20) is outside the cap.
        types[20] = TagTypeSig(0xBEEF);
        let desc = TagDescriptor { elem_count: 1, supported_types: Cow::Owned(types), decide_type: None };
        assert!(is_type_supported(&desc, TagTypeSig(0x1000)));
        assert!(is_type_supported(&desc, TagTypeSig(0x1000 + 19)));
        assert!(!is_type_supported(&desc, TagTypeSig(0xBEEF)));
        assert!(!is_type_supported(&desc, TagTypeSig(0x1000 + 24)));
    }

    #[test]
    fn is_type_supported_empty_list() {
        let desc = TagDescriptor { elem_count: 0, supported_types: Cow::Borrowed(&[]), decide_type: None };
        assert!(!is_type_supported(&desc, TagTypeSig::XYZ));
    }

    #[test]
    fn dir_entries_mirror_slots() {
        let mut p = Profile::placeholder(&Context::new());
        push(&mut p, sig(1), 128, 12);
        p.dir_link_tag(sig(2), sig(1)).unwrap();
        assert_eq!(
            p.tag_dir_entries(),
            vec![
                DirEntry {
                    sig: sig(1),
                    linked: None,
                    offset: 128,
                    size: 12,
                    save_as_raw: false,
                    has_payload: false,
                    has_handler: false,
                },
                DirEntry {
                    sig: sig(2),
                    linked: Some(sig(1)),
                    offset: 0,
                    size: 0,
                    save_as_raw: false,
                    has_payload: false,
                    has_handler: false,
                },
            ]
        );
    }
}
