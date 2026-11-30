//! Differential tests for lcms_core::cgats::types (unit cgats-types-tables) against the static tables and
//! `BinSrchKey` of src/cmscgats.c, reached through c/shim_cgats.c (`ref_cgats_table_*`, `ref_BinSrchKey`).
//!
//! The keyword search is exhaustive over single-byte edits of every keyword of both tables, plus random
//! identifiers. It also covers the unsorted Cube table, where C misses two keywords and Rust must miss them too.
use core::ffi::{c_char, CStr};
use std::ffi::CString;

use lcms_core::cgats::types::*;
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

extern "C" {
    fn ref_cgats_table_len(which: i32) -> i32;
    fn ref_cgats_table_entry(which: i32, i: i32, val: *mut i32) -> *const c_char;
    fn ref_BinSrchKey(id: *const c_char, cube: i32) -> i32;
}

/// Name and value of entry `i` of C table `which` (0 IT8 keywords, 1 Cube keywords, 2 properties, 3 sample IDs).
fn c_entry(which: i32, i: i32) -> (String, i32) {
    let mut val = -1i32;
    // SAFETY: `i` is below `ref_cgats_table_len(which)`, checked by the caller. The returned pointer is a
    // string literal or a static table entry, valid for the whole run.
    let p = unsafe { ref_cgats_table_entry(which, i, &mut val) };
    let name = unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_owned();
    (name, val)
}

/// C `BinSrchKey` result for `id` (no interior NUL), as the Symbol discriminant.
fn c_bsearch(id: &[u8], cube: bool) -> i32 {
    let cs = CString::new(id).expect("no interior NUL");
    // SAFETY: `cs` is a valid NUL-terminated C string for the duration of the call.
    unsafe { ref_BinSrchKey(cs.as_ptr(), cube as i32) }
}

fn rust_bsearch(id: &[u8], cube: bool) -> i32 {
    bin_srch_key(id, keyword_table(cube)) as i32
}

fn check_bsearch(id: &[u8], cube: bool) {
    let c = c_bsearch(id, cube);
    let r = rust_bsearch(id, cube);
    assert_eq!(r, c, "BinSrchKey({:?}, cube={cube}): rust {r} c {c}", String::from_utf8_lossy(id));
}

#[test]
fn tables_match_c() {
    let rust: [Vec<(String, i32)>; 4] = [
        TAB_KEYS_IT8.iter().map(|k| (k.id.to_owned(), k.sy as i32)).collect(),
        TAB_KEYS_CUBE.iter().map(|k| (k.id.to_owned(), k.sy as i32)).collect(),
        PREDEFINED_PROPERTIES.iter().map(|p| (p.id.to_owned(), p.write_as as i32)).collect(),
        PREDEFINED_SAMPLE_ID.iter().map(|s| ((*s).to_owned(), 0)).collect(),
    ];
    for (which, r) in rust.iter().enumerate() {
        let which = which as i32;
        let n = unsafe { ref_cgats_table_len(which) };
        assert_eq!(n as usize, r.len(), "table {which} length");
        for (i, want) in r.iter().enumerate() {
            let got = c_entry(which, i as i32);
            assert_eq!(&got, want, "table {which} entry {i}");
        }
    }
}

#[test]
fn keyword_tables_are_searched_identically_to_c_on_their_keywords() {
    for (cube, tab) in [(false, &TAB_KEYS_IT8[..]), (true, &TAB_KEYS_CUBE[..])] {
        for k in tab {
            let variants = [
                k.id.to_owned(),
                k.id.to_ascii_lowercase(),
                k.id.to_ascii_uppercase(),
                format!("{}X", k.id),
                format!("X{}", k.id),
                k.id[..k.id.len() - 1].to_owned(),
            ];
            for v in variants {
                check_bsearch(v.as_bytes(), cube);
            }
        }
    }
}

#[test]
fn cube_bsearch_misses_input_range_keywords_in_c_too() {
    // The unsorted TabKeysCUBE quirk (D14): C never finds these two keywords.
    assert_eq!(c_bsearch(b"LUT_1D_INPUT_RANGE", true), Symbol::Undefined as i32);
    assert_eq!(c_bsearch(b"LUT_3D_INPUT_RANGE", true), Symbol::Undefined as i32);
    assert_eq!(c_bsearch(b"LUT_1D_SIZE", true), Symbol::Lut1dSize as i32);
    assert_eq!(rust_bsearch(b"LUT_1D_INPUT_RANGE", true), Symbol::Undefined as i32);
    assert_eq!(rust_bsearch(b"LUT_3D_INPUT_RANGE", true), Symbol::Undefined as i32);
}

/// Every single-byte substitution, insertion and deletion of every keyword of both tables, with every
/// byte value 1..=255 (NUL ends a C string, so it is excluded). Compares the full search result.
#[test]
fn keyword_single_byte_edits_exhaustive() {
    for (cube, tab) in [(false, &TAB_KEYS_IT8[..]), (true, &TAB_KEYS_CUBE[..])] {
        for k in tab {
            let base = k.id.as_bytes();
            for pos in 0..base.len() {
                for b in 1u8..=255 {
                    let mut v = base.to_vec();
                    v[pos] = b;
                    check_bsearch(&v, cube);

                    let mut w = base.to_vec();
                    w.insert(pos, b);
                    check_bsearch(&w, cube);
                }
                let mut d = base.to_vec();
                d.remove(pos);
                check_bsearch(&d, cube);
            }
            for b in 1u8..=255 {
                let mut v = base.to_vec();
                v.push(b);
                check_bsearch(&v, cube);
            }
        }
    }
}

#[test]
fn edge_identifiers() {
    for id in
        [&b""[..], b"$", b".", b"$INCLUDE", b".include", b"KEYWORD", b"TITLE", b"title", b"\xff\xfe", b"_"]
    {
        check_bsearch(id, false);
        check_bsearch(id, true);
    }
}

fn ident_strategy() -> impl Strategy<Value = Vec<u8>> {
    // Mostly keyword-like text (letters, `_`, `$`, `.`, digits), with some arbitrary non-NUL bytes.
    prop_oneof![
        4 => proptest::collection::vec(
            prop::sample::select(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz_$.0123456789".to_vec()),
            0..24,
        ),
        1 => proptest::collection::vec(1u8..=255, 0..12),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    #[test]
    fn random_identifiers_match_c(id in ident_strategy(), cube in any::<bool>()) {
        let c = c_bsearch(&id, cube);
        let r = rust_bsearch(&id, cube);
        prop_assert_eq!(r, c, "id {:?} cube {}", id, cube);
    }
}
