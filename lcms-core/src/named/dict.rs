//! Dictionaries (`cmsHANDLE` over `_cmsDICT`), used by the `meta` tag. C: cmsnamed.c. Unit: pseq-dict.
//!
//! C keeps a singly linked list and `cmsDictAddEntry` prepends. This module keeps the entries in
//! insertion order in a `Vec` (`Dict::entries`, oldest first) and iterates in reverse, which is C's list
//! order (newest first). Both are the same sequence.
use alloc::vec::Vec;

use super::codec::{wcslen, WChar};
use super::{Dict, DictEntry, Mlu};

impl Dict {
    /// C: `cmsDictAlloc` (src/cmsnamed.c). Empty dictionary. The C allocation failure path is not
    /// modelled.
    pub fn alloc() -> Dict {
        Dict::default()
    }

    /// C: `cmsDictFree` (src/cmsnamed.c). Storage is released by `Drop`.
    pub fn free(self) {
        drop(self);
    }

    /// C: `cmsDictAddEntry` (src/cmsnamed.c). Appends the entry, which becomes the newest, so it is the
    /// first one `iter` yields.
    ///
    /// `name` and `value` are read up to their first NUL, like `DupWcs` (`mywcslen + 1` chars). An empty
    /// name is stored as an empty sequence. `value: None` is a NULL value, and `Some(&[])` is a stored
    /// empty value. Display MLUs go through `cmsMLUdup`, so an absent or empty MLU is stored as `None`.
    ///
    /// Returns `true`. C returns FALSE only on allocation failure, which is not modelled.
    pub fn add_entry(
        &mut self,
        name: &[WChar],
        value: Option<&[WChar]>,
        display_name: Option<&Mlu>,
        display_value: Option<&Mlu>,
    ) -> bool {
        self.entries.push(DictEntry {
            name: prefix_until_nul(name),
            value: value.map(prefix_until_nul),
            display_name: display_name.and_then(Mlu::dup),
            display_value: display_value.and_then(Mlu::dup),
        });
        true
    }

    /// C: `cmsDictDup` (src/cmsnamed.c). Walks the old list from its head (newest first) and re-adds
    /// each entry, which prepends it. The new list is therefore in the reverse of the old list order.
    /// In insertion order terms the vector is reversed.
    pub fn dup(&self) -> Dict {
        Dict {
            entries: self
                .entries
                .iter()
                .rev()
                .map(|e| DictEntry {
                    name: e.name.clone(),
                    value: e.value.clone(),
                    display_name: e.display_name.as_ref().and_then(Mlu::dup),
                    display_value: e.display_value.as_ref().and_then(Mlu::dup),
                })
                .collect(),
        }
    }

    /// Entries in C list order (newest first). Replaces `cmsDictGetEntryList` and `cmsDictNextEntry`.
    pub fn iter(&self) -> core::iter::Rev<core::slice::Iter<'_, DictEntry>> {
        self.entries.iter().rev()
    }

    /// Number of entries.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the dictionary has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// `DupWcs` copies `mywcslen(ptr) + 1` wide chars. Without the terminator this is the prefix up to the
/// first NUL, or the whole slice when there is none (see `codec::wcslen`).
fn prefix_until_nul(s: &[WChar]) -> Vec<WChar> {
    s[..wcslen(s) as usize].to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(d: &Dict) -> Vec<Vec<WChar>> {
        d.iter().map(|e| e.name.clone()).collect()
    }

    fn w(s: &str) -> Vec<WChar> {
        s.chars().map(|c| c as WChar).collect()
    }

    #[test]
    fn empty_dict() {
        let d = Dict::alloc();
        assert!(d.is_empty());
        assert_eq!(d.len(), 0);
        assert!(d.iter().next().is_none());
        assert!(d.dup().is_empty());
    }

    #[test]
    fn iteration_is_newest_first() {
        let mut d = Dict::alloc();
        assert!(d.add_entry(&w("A"), None, None, None));
        assert!(d.add_entry(&w("B"), None, None, None));
        assert!(d.add_entry(&w("C"), None, None, None));
        assert_eq!(names(&d), alloc::vec![w("C"), w("B"), w("A")]);
    }

    #[test]
    fn dup_reverses_list_order_and_dup_of_dup_restores_it() {
        let mut d = Dict::alloc();
        for n in ["A", "B", "C"] {
            assert!(d.add_entry(&w(n), None, None, None));
        }
        let once = d.dup();
        assert_eq!(names(&once), alloc::vec![w("A"), w("B"), w("C")]);
        let twice = once.dup();
        assert_eq!(names(&twice), names(&d));
    }

    #[test]
    fn name_and_value_stop_at_first_nul() {
        let mut d = Dict::alloc();
        assert!(d.add_entry(&[b'x' as WChar, 0, b'y' as WChar], Some(&[b'v' as WChar, 0, 1]), None, None));
        let e = d.iter().next().unwrap();
        assert_eq!(e.name, alloc::vec![b'x' as WChar]);
        assert_eq!(e.value.as_deref(), Some(&[b'v' as WChar][..]));
    }

    #[test]
    fn value_none_and_empty_are_distinct() {
        let mut d = Dict::alloc();
        assert!(d.add_entry(&w("n"), None, None, None));
        assert!(d.add_entry(&w("m"), Some(&[]), None, None));
        let mut it = d.iter();
        assert_eq!(it.next().unwrap().value.as_deref(), Some(&[][..]));
        assert!(it.next().unwrap().value.is_none());
    }

    #[test]
    fn empty_display_mlu_is_stored_as_none() {
        let empty = Mlu::alloc(0);
        let mut full = Mlu::alloc(0);
        assert!(full.set_ascii(b"en", b"US", b"Shown"));
        let mut d = Dict::alloc();
        assert!(d.add_entry(&w("k"), None, Some(&empty), Some(&full)));
        let e = d.iter().next().unwrap();
        assert!(e.display_name.is_none());
        assert_eq!(e.display_value.as_ref().unwrap().translations_count(), 1);
        empty.free();
    }

    #[test]
    fn dup_is_deep_for_mlus() {
        let mut full = Mlu::alloc(0);
        assert!(full.set_ascii(b"en", b"US", b"Shown"));
        let mut d = Dict::alloc();
        assert!(d.add_entry(&w("k"), Some(&w("v")), Some(&full), None));
        let copy = d.dup();
        let e = copy.iter().next().unwrap();
        assert_eq!(e.display_name.as_ref().unwrap().translations_count(), 1);
        assert_eq!(e.value.as_deref(), Some(&w("v")[..]));
        assert!(e.display_value.is_none());
    }
}
