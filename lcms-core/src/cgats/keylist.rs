//! cgats::keylist: the keyword lists of `src/cmscgats.c`. Unit: cgats-keylist.
//!
//! C: `IsAvailableOnList`, `AddToList`, `AddAvailableProperty`, `AddAvailableSampleID`.
//!
//! The C list is a singly linked list through `Next`, with a second chain through `NextSubkey`. Here the `Next`
//! order is the vector order (nodes are never removed, so indices are stable) and `NextSubkey` is
//! [`KeyVal::next_subkey`]. The links are kept exactly as C builds them, including the C quirk that a subkey
//! entry for a key not yet in the list is chained off the list tail, whatever its keyword.
//!
//! Keys are C strings: the first NUL ends them. Comparison is `strcasecmp`.

use alloc::vec::Vec;

use super::strings::string_ptr;
use super::types::{It8, KeyVal, Symbol, WriteMode};
use crate::error::strcasecmp;

/// The error of [`add_to_list`]: C `SynError("duplicate key <%s>")` for `NUMBER_OF_FIELDS` / `NUMBER_OF_SETS`.
/// The caller reports it (C also sets `it8->sy = SSYNERROR`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DuplicateKey(pub Vec<u8>);

/// C: `IsAvailableOnList`. Returns `(found, last)`. `last` is C `*LastPtr` (C `NULL` is `None`): the last node
/// visited in the `Next` list, or the matching keyword node, or the last subkey node visited.
/// A key starting with `#` (comment) matches nothing.
pub fn is_available_on_list(list: &[KeyVal], key: &[u8], subkey: Option<&[u8]>) -> (bool, Option<usize>) {
    let key = string_ptr(key);
    let mut last: Option<usize> = if list.is_empty() { None } else { Some(0) };
    let mut p: Option<usize> = last;

    while let Some(i) = p {
        last = Some(i);
        if key.first() != Some(&b'#') && strcasecmp(key, &list[i].keyword) == 0 {
            break;
        }
        p = if i + 1 < list.len() { Some(i + 1) } else { None };
    }

    let Some(mut i) = p else {
        return (false, last);
    };
    let Some(subkey) = subkey else {
        return (true, last);
    };
    let subkey = string_ptr(subkey);

    loop {
        if let Some(sk) = &list[i].subkey {
            last = Some(i);
            if strcasecmp(subkey, sk) == 0 {
                return (true, last);
            }
        }
        match list[i].next_subkey {
            Some(n) => i = n,
            None => return (false, last),
        }
    }
}

/// C: `AddToList`. Adds or edits a property and returns the index of its node, or the duplicate-key error.
/// `value` `None` is C `NULL`. An existing node keeps its keyword and subkey, and gets the new value and mode.
pub fn add_to_list(
    head: &mut Vec<KeyVal>,
    key: &[u8],
    subkey: Option<&[u8]>,
    value: Option<&[u8]>,
    write_as: WriteMode,
) -> Result<usize, DuplicateKey> {
    // DIVERGENCE(cgats-keylist): duplicate key is returned as Err instead of C SynError.
    let key = string_ptr(key);
    let (found, last) = is_available_on_list(head, key, subkey);

    let idx = if found {
        let p = last.expect("found implies a node");
        if strcasecmp(key, b"NUMBER_OF_FIELDS") == 0 || strcasecmp(key, b"NUMBER_OF_SETS") == 0 {
            return Err(DuplicateKey(key.to_vec()));
        }
        p
    } else {
        let new_idx = head.len();
        head.push(KeyVal {
            keyword: key.to_vec(),
            subkey: subkey.map(|s| string_ptr(s).to_vec()),
            value: None,
            write_as,
            next_subkey: None,
        });
        // `last` is `None` only for an empty list (C: `*Head == NULL`), where no link is made.
        if let Some(last) = last {
            if subkey.is_some() {
                head[last].next_subkey = Some(new_idx);
            }
            // C walks `last` to the list end and sets `Next`; the vector order already is that link.
        }
        new_idx
    };

    head[idx].write_as = write_as;
    head[idx].value = value.map(|v| string_ptr(v).to_vec());
    Ok(idx)
}

/// C: `AddAvailableProperty`. Adds `key` to `ValidKeywords`. On the duplicate-key error, sets `it8.sy` to
/// `SynError` as C `SynError` does, and returns `None`.
pub fn add_available_property(it8: &mut It8, key: &[u8], write_as: WriteMode) -> Option<usize> {
    match add_to_list(&mut it8.valid_keywords, key, None, None, write_as) {
        Ok(i) => Some(i),
        Err(_) => {
            it8.sy = Symbol::SynError;
            None
        }
    }
}

/// C: `AddAvailableSampleID`. Adds `key` to `ValidSampleID` with `WRITE_UNCOOKED`.
pub fn add_available_sample_id(it8: &mut It8, key: &[u8]) -> Option<usize> {
    match add_to_list(&mut it8.valid_sample_id, key, None, None, WriteMode::Uncooked) {
        Ok(i) => Some(i),
        Err(_) => {
            it8.sy = Symbol::SynError;
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_edit_and_case() {
        let mut l = Vec::new();
        add_to_list(&mut l, b"Foo", None, Some(b"1"), WriteMode::Uncooked).unwrap();
        let i = add_to_list(&mut l, b"FOO", None, Some(b"2"), WriteMode::Stringify).unwrap();
        assert_eq!((l.len(), i), (1, 0));
        assert_eq!(l[0].value.as_deref(), Some(&b"2"[..]));
        assert_eq!(l[0].keyword, b"Foo");
    }

    #[test]
    fn comments_always_append() {
        let mut l = Vec::new();
        add_to_list(&mut l, b"# ", None, Some(b"a"), WriteMode::Uncooked).unwrap();
        add_to_list(&mut l, b"# ", None, Some(b"b"), WriteMode::Uncooked).unwrap();
        assert_eq!(l.len(), 2);
    }

    #[test]
    fn duplicate_number_of_fields() {
        let mut l = Vec::new();
        add_to_list(&mut l, b"NUMBER_OF_FIELDS", None, Some(b"1"), WriteMode::Uncooked).unwrap();
        assert!(add_to_list(&mut l, b"number_of_fields", None, Some(b"2"), WriteMode::Uncooked).is_err());
        assert_eq!(l[0].value.as_deref(), Some(&b"1"[..]));
    }

    #[test]
    fn subkeys() {
        let mut l = Vec::new();
        add_to_list(&mut l, b"K", Some(b"a"), Some(b"1"), WriteMode::Pair).unwrap();
        add_to_list(&mut l, b"K", Some(b"b"), Some(b"2"), WriteMode::Pair).unwrap();
        add_to_list(&mut l, b"K", Some(b"A"), Some(b"3"), WriteMode::Pair).unwrap();
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].value.as_deref(), Some(&b"3"[..]));
    }
}
