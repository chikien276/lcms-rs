//! Differential tests for lcms_core::cgats::strings (unit cgats-charclass-strings) against the statics of
//! src/cmscgats.c, reached through c/shim_cgats.c: the character classes (exhaustive over the C domain),
//! isabsolutepath, BuildAbsolutePath, NoMeta, atoi and satoi.
//!
//! The C side runs on the host libc (64-bit long), so atoi and satoi compare against glibc/macOS behaviour,
//! including the truncating overflow that C leaves undefined.
//!
//! DIVERGENCE(cgats-charclass-strings): BuildAbsolutePath with MaxLen 0 (C undefined) is not compared. When a
//! result is too long for the buffer, C leaves no terminator inside it, and Rust terminates at MaxLen - 1. The
//! comparison covers that case explicitly.
use core::ffi::{c_char, CStr};
use std::ffi::CString;

use lcms_core::cgats::strings::*;
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

extern "C" {
    fn ref_isseparator(c: i32) -> i32;
    fn ref_ismiddle(c: i32) -> i32;
    fn ref_isidchar(c: i32) -> i32;
    fn ref_isfirstidchar(c: i32) -> i32;
    fn ref_isabsolutepath(path: *const c_char) -> i32;
    fn ref_NoMeta(s: *const c_char) -> *const c_char;
    fn ref_atoi(b: *const c_char) -> i32;
    fn ref_satoi(b: *const c_char) -> i32;
    fn ref_BuildAbsolutePath(
        rel: *const c_char,
        base: *const c_char,
        buffer: *mut c_char,
        max_len: u32,
    ) -> i32;
}

/// C string for `b`. Callers only pass bytes without NUL.
fn cstring(b: &[u8]) -> CString {
    CString::new(b).expect("no interior NUL")
}

#[test]
fn char_classes_match_c_exhaustively() {
    // The C domain of `int c` for isalnum/isdigit is EOF (-1) and 0..=255. Pure comparisons are checked wider.
    for c in -1000..=1000 {
        let s = unsafe { ref_isseparator(c) } != 0;
        assert_eq!(isseparator(c), s, "isseparator({c})");
        let m = unsafe { ref_ismiddle(c) } != 0;
        assert_eq!(ismiddle(c), m, "ismiddle({c})");
    }
    for c in -1..=255 {
        let i = unsafe { ref_isidchar(c) } != 0;
        assert_eq!(isidchar(c), i, "isidchar({c})");
        let f = unsafe { ref_isfirstidchar(c) } != 0;
        assert_eq!(isfirstidchar(c), f, "isfirstidchar({c})");
    }
}

#[test]
fn is_absolute_path_fixed_cases() {
    for s in ["", "/", "/a", "a", "./a", "\\a", "C:\\a", "c:a", "C", ":a", "/:", "x/"] {
        let cs = cstring(s.as_bytes());
        let c = unsafe { ref_isabsolutepath(cs.as_ptr()) } != 0;
        assert_eq!(is_absolute_path(s.as_bytes(), PathStyle::Unix), c, "isabsolutepath({s:?})");
    }
}

#[test]
fn no_meta_fixed_cases() {
    for s in ["", "plain", "%", "100%", "%d %s", "a%%b", "no percent"] {
        let cs = cstring(s.as_bytes());
        let c = unsafe { CStr::from_ptr(ref_NoMeta(cs.as_ptr())) }.to_str().unwrap();
        assert_eq!(no_meta(s), c, "NoMeta({s:?})");
    }
}

fn check_atoi(s: &[u8]) {
    let cs = cstring(s);
    let c = unsafe { ref_atoi(cs.as_ptr()) };
    assert_eq!(atoi(s), c, "atoi({s:?})");
    let sc = unsafe { ref_satoi(cs.as_ptr()) };
    assert_eq!(satoi(Some(s)), sc, "satoi({s:?})");
}

#[test]
fn satoi_fixed_cases() {
    assert_eq!(satoi(None), unsafe { ref_satoi(core::ptr::null()) });
    for s in [
        "",
        " ",
        "0",
        "-0",
        "+0",
        "  12",
        "\t\n\x0b\x0c\r-7",
        "+5",
        "0x10",
        "12abc",
        "-",
        "+",
        "2147483632",
        "2147483633",
        "-2147483632",
        "-2147483633",
        "2147483647",
        "-2147483647",
        "2147483648",
        "-2147483648",
        "4294967297",
        "4294967296",
        "9223372036854775807",
        "9223372036854775808",
        "-9223372036854775808",
        "-9223372036854775809",
        "99999999999",
        "-99999999999",
        "99999999999999999999999999",
        "-99999999999999999999999999",
        "007",
        "1 2",
    ] {
        check_atoi(s.as_bytes());
    }
}

fn num_text() -> impl Strategy<Value = Vec<u8>> {
    (
        prop::collection::vec(prop::sample::select(vec![b' ', b'\t', b'\n', 0x0b, 0x0c, b'\r']), 0..3),
        prop::option::of(prop::sample::select(vec![b'+', b'-'])),
        prop::collection::vec(prop::sample::select(b"0123456789".to_vec()), 0..30),
        prop::collection::vec(1u8..=255, 0..4),
    )
        .prop_map(|(ws, sign, digits, tail)| {
            let mut v = ws;
            v.extend(sign);
            v.extend(digits);
            v.extend(tail);
            v
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn p_atoi_satoi_numeric(s in num_text()) {
        check_atoi(&s);
    }

    #[test]
    fn p_atoi_satoi_bytes(s in prop::collection::vec(1u8..=255, 0..40)) {
        check_atoi(&s);
    }

    #[test]
    fn p_is_absolute_path(s in prop_oneof![
        prop::collection::vec(1u8..=255, 0..5),
        prop::collection::vec(prop::sample::select(b"/\\:aC.1".to_vec()), 0..5),
    ]) {
        let cs = cstring(&s);
        let c = unsafe { ref_isabsolutepath(cs.as_ptr()) } != 0;
        prop_assert_eq!(is_absolute_path(&s, PathStyle::Unix), c, "{:?}", s);
    }

    #[test]
    fn p_no_meta(s in "[a%b ]{0,20}") {
        let cs = cstring(s.as_bytes());
        let c = unsafe { CStr::from_ptr(ref_NoMeta(cs.as_ptr())) }.to_str().unwrap();
        prop_assert_eq!(no_meta(&s), c);
    }
}

/// Runs C BuildAbsolutePath on `rel`, `base` and `max` (>= 1). Inputs are padded so that memcpy's MaxLen read
/// stays inside the allocation. The buffer has one extra byte, because C's strncpy writes one byte past
/// MaxLen - 1. Returns the C return value and the buffer.
fn c_build(rel: &[u8], base: &[u8], max: usize) -> (bool, Vec<u8>) {
    let mut relp = rel.to_vec();
    relp.resize(rel.len().max(max) + 1, 0);
    let mut basep = base.to_vec();
    basep.resize(base.len().max(max) + 1, 0);
    let mut buf = vec![0u8; max + 1];
    // SAFETY: relp and basep are NUL-terminated (no interior NUL in the inputs, and zero padding follows) and at
    // least MaxLen bytes long. buf has MaxLen + 1 bytes, so the one-byte overflow of strncpy stays in bounds.
    let ok = unsafe {
        ref_BuildAbsolutePath(
            relp.as_ptr() as *const c_char,
            basep.as_ptr() as *const c_char,
            buf.as_mut_ptr() as *mut c_char,
            max as u32,
        )
    } != 0;
    (ok, buf)
}

fn check_build(rel: &[u8], base: &[u8], max: usize) {
    let (c_ok, buf) = c_build(rel, base, max);
    let r = build_absolute_path(rel, base, max, PathStyle::Unix);
    assert_eq!(r.is_some(), c_ok, "ok rel={rel:?} base={base:?} max={max}");
    let Some(r) = r else { return };
    match buf[..max].iter().position(|&b| b == 0) {
        // C has a terminator inside its buffer: the strings must be identical.
        Some(k) => assert_eq!(r, &buf[..k], "rel={rel:?} base={base:?} max={max}"),
        // No terminator inside the buffer (too long). C's first MaxLen - 1 bytes are the result, and Rust
        // terminates there (DIVERGENCE(cgats-charclass-strings)).
        None => assert_eq!(r, &buf[..max - 1], "too long: rel={rel:?} base={base:?} max={max}"),
    }
}

#[test]
fn build_absolute_path_small_exhaustive() {
    // Every rel and base of length <= 3 over {'/', 'a'}, and every MaxLen in 1..=8.
    let mut strs: Vec<Vec<u8>> = vec![Vec::new()];
    for len in 1..=3u32 {
        for bits in 0..(1u32 << len) {
            strs.push((0..len).map(|i| if bits >> i & 1 == 1 { b'/' } else { b'a' }).collect());
        }
    }
    for rel in &strs {
        for base in &strs {
            for max in 1..=8 {
                check_build(rel, base, max);
            }
        }
    }
}

#[test]
fn build_absolute_path_max_zero_is_rust_only() {
    // DIVERGENCE(cgats-charclass-strings): C writes buffer[-1] here, so there is nothing to compare with.
    assert_eq!(build_absolute_path(b"/x", b"/d/", 0, PathStyle::Unix), None);
    assert_eq!(build_absolute_path(b"x", b"/d/", 0, PathStyle::Unix), None);
}

#[test]
fn build_absolute_path_fixed_cases() {
    let long_rel = vec![b'a'; 300];
    let mut long_abs = vec![b'/'];
    long_abs.extend_from_slice(&long_rel);
    let cases: &[(&[u8], &[u8], usize)] = &[
        (b"a.it8", b"/dir/x.cgats", 256),
        (b"a.it8", b"x.cgats", 256),
        (b"/abs/a", b"/dir/x", 256),
        (b"/x", b"", 256),
        (long_rel.as_slice(), b"/d/x", 256),
        (long_rel.as_slice(), b"/d/x", 5),
        (long_abs.as_slice(), b"", 256),
        (long_abs.as_slice(), b"", 3),
        (b"", b"/", 1),
        (b"a", b"/", 2),
        (b"a", b"/", 3),
        (b"a", b"/d/", 4),
        (b"a", b"/d/", 5),
    ];
    for &(rel, base, max) in cases {
        check_build(rel, base, max);
    }
}

fn path_text(alpha: &'static [u8], max: usize) -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(prop::sample::select(alpha.to_vec()), 0..max)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 50_000, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn p_build_absolute_path(
        rel in prop_oneof![path_text(b"/a.:", 300), path_text(b"/", 300)],
        base in prop_oneof![path_text(b"/a.:", 300), path_text(b"/", 300)],
        max in prop_oneof![1usize..=300, Just(256usize), Just(255usize)],
    ) {
        check_build(&rel, &base, max);
    }
}
