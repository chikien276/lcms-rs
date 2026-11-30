//! Differential tests for the mlu-store unit: `lcms_core::named::mlu` against the C `cmsMLU*` API
//! (src/cmsnamed.c, built unmodified). The C externs are declared here because `ffi.rs` belongs to the
//! diff-harness unit.
//!
//! Scope: return values, translation counts and codes, and dup NULL-ness, over random operation
//! sequences. Byte-level content comparison needs `cmsMLUgetWide` on the Rust side (mlu-get unit) and is
//! not covered here yet; the in-crate unit tests check the pool layout directly.
#![allow(non_snake_case)]
use core::ffi::{c_char, c_void};

use lcms_core::named::Mlu;
use proptest::prelude::*;

// The whole archive is pulled in: nothing else references cmsnamed.o from the Rust side.
#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn cmsMLUalloc(ctx: *mut c_void, n_items: u32) -> *mut c_void;
    fn cmsMLUfree(mlu: *mut c_void);
    fn cmsMLUsetASCII(mlu: *mut c_void, lang: *const c_char, country: *const c_char, s: *const c_char)
        -> i32;
    fn cmsMLUsetUTF8(mlu: *mut c_void, lang: *const c_char, country: *const c_char, s: *const c_char) -> i32;
    fn cmsMLUsetWide(mlu: *mut c_void, lang: *const c_char, country: *const c_char, s: *const i32) -> i32;
    fn cmsMLUdup(mlu: *const c_void) -> *mut c_void;
    fn cmsMLUtranslationsCount(mlu: *const c_void) -> u32;
    fn cmsMLUtranslationsCodes(mlu: *const c_void, idx: u32, lang: *mut c_char, country: *mut c_char) -> i32;
}

/// Owns a C `cmsMLU*` and frees it on drop.
struct CMlu(*mut c_void);

impl CMlu {
    fn new() -> Self {
        let p = unsafe { cmsMLUalloc(core::ptr::null_mut(), 0) };
        assert!(!p.is_null());
        CMlu(p)
    }
}

impl Drop for CMlu {
    fn drop(&mut self) {
        unsafe { cmsMLUfree(self.0) }
    }
}

const LANGS: [[u8; 3]; 5] = [[b'e', b'n', 0], [b'f', b'r', 0], [b'd', b'e', 0], [0, 0, 0], [b'e', 0, 0]];
const COUNTRIES: [[u8; 3]; 3] = [[b'U', b'S', 0], [b'G', b'B', 0], [0, 0, 0]];

#[derive(Debug, Clone)]
enum Op {
    Ascii(usize, usize, Vec<u8>),
    Utf8(usize, usize, Vec<u8>),
    Wide(usize, usize, Vec<i32>),
}

fn nonzero_bytes(max: usize) -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(1u8..=255, 0..max)
}

fn utf8_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        4 => nonzero_bytes(24),
        // Lead byte 0xF7 with continuation bytes: decodes to zero chars (codepoint > 0x10FFFF).
        1 => Just(vec![0xf7, 0xbf, 0xbf, 0xbf]),
        // Valid multi-byte text, including a surrogate-range encoding.
        1 => Just("\u{e9}\u{20ac}\u{1f600}".as_bytes().to_vec()),
        1 => Just(vec![0xed, 0xa0, 0x80, b'a']),
    ]
}

fn wide_chars() -> impl Strategy<Value = Vec<i32>> {
    let elem = prop_oneof![
        Just(-2i32),
        Just(-1i32),
        Just(0x7fi32),
        Just(0xffi32),
        Just(0x100i32),
        Just(0xd800i32),
        Just(0xdc00i32),
        Just(0x10000i32),
        0i32..0x12000,
    ];
    prop::collection::vec(elem, 0..16)
}

fn op_strategy() -> impl Strategy<Value = Op> {
    let li = 0..LANGS.len();
    let ci = 0..COUNTRIES.len();
    prop_oneof![
        (li.clone(), ci.clone(), nonzero_bytes(20)).prop_map(|(l, c, s)| Op::Ascii(l, c, s)),
        (li.clone(), ci.clone(), utf8_bytes()).prop_map(|(l, c, s)| Op::Utf8(l, c, s)),
        (li, ci, wide_chars()).prop_map(|(l, c, s)| Op::Wide(l, c, s)),
    ]
}

fn cstr(bytes: &[u8]) -> Vec<u8> {
    let mut v = bytes.to_vec();
    v.push(0);
    v
}

/// Applies one op to both sides and returns (rust_rc, c_rc).
fn apply(op: &Op, rust: &mut Mlu, c: &CMlu) -> (bool, bool) {
    match op {
        Op::Ascii(l, k, s) => {
            let lang = LANGS[*l];
            let cty = COUNTRIES[*k];
            let rs = rust.set_ascii(&lang, &cty, s);
            let cs = cstr(s);
            let rc = unsafe { cmsMLUsetASCII(c.0, lang.as_ptr() as _, cty.as_ptr() as _, cs.as_ptr() as _) };
            (rs, rc != 0)
        }
        Op::Utf8(l, k, s) => {
            let lang = LANGS[*l];
            let cty = COUNTRIES[*k];
            let rs = rust.set_utf8(&lang, &cty, s);
            let cs = cstr(s);
            let rc = unsafe { cmsMLUsetUTF8(c.0, lang.as_ptr() as _, cty.as_ptr() as _, cs.as_ptr() as _) };
            (rs, rc != 0)
        }
        Op::Wide(l, k, s) => {
            let lang = LANGS[*l];
            let cty = COUNTRIES[*k];
            // Rust takes the slice (NUL-terminated by wcslen rules); C needs a terminator.
            let mut ws = s.clone();
            ws.push(0);
            let rs = rust.set_wide(&lang, &cty, &ws);
            let rc = unsafe { cmsMLUsetWide(c.0, lang.as_ptr() as _, cty.as_ptr() as _, ws.as_ptr()) };
            (rs, rc != 0)
        }
    }
}

fn compare_state(rust: &Mlu, c: &CMlu) -> Result<(), TestCaseError> {
    let cn = unsafe { cmsMLUtranslationsCount(c.0) };
    prop_assert_eq!(rust.translations_count(), cn, "translation count");
    for idx in 0..=cn {
        let mut lang = [0 as c_char; 3];
        let mut country = [0 as c_char; 3];
        let ok = unsafe { cmsMLUtranslationsCodes(c.0, idx, lang.as_mut_ptr(), country.as_mut_ptr()) };
        let r = rust.translations_codes(idx);
        match r {
            None => prop_assert_eq!(ok, 0, "codes idx {} should fail", idx),
            Some((rl, rc)) => {
                prop_assert!(ok != 0, "codes idx {} should succeed", idx);
                let cl: [u8; 3] = [lang[0] as u8, lang[1] as u8, lang[2] as u8];
                let cc: [u8; 3] = [country[0] as u8, country[1] as u8, country[2] as u8];
                prop_assert_eq!(rl, cl, "language idx {}", idx);
                prop_assert_eq!(rc, cc, "country idx {}", idx);
            }
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 512, failure_persistence: None, ..ProptestConfig::default() })]

    /// Random sequences of set operations on one MLU; every return value, the translation count and
    /// the codes must match C after each step, and dup NULL-ness must match at the end.
    #[test]
    fn set_sequences_match_c(ops in prop::collection::vec(op_strategy(), 0..30)) {
        let mut rust = Mlu::alloc(0);
        let c = CMlu::new();
        for op in &ops {
            let (rs, rc) = apply(op, &mut rust, &c);
            prop_assert_eq!(rs, rc, "return value for {:?}", op);
            compare_state(&rust, &c)?;
        }
        let rd = rust.dup().is_some();
        let cd = unsafe { cmsMLUdup(c.0) };
        prop_assert_eq!(rd, !cd.is_null(), "dup NULL-ness");
        if !cd.is_null() {
            let cn = unsafe { cmsMLUtranslationsCount(cd) };
            prop_assert_eq!(rust.dup().unwrap().translations_count(), cn);
            unsafe { cmsMLUfree(cd) };
        }
    }
}

#[test]
fn empty_dup_is_null_in_both() {
    let c = CMlu::new();
    assert!(unsafe { cmsMLUdup(c.0) }.is_null());
    assert!(Mlu::alloc(0).dup().is_none());
}

#[test]
fn zero_length_block_is_refused_on_empty_pool_in_both() {
    // Four-byte lead with continuation bytes decodes to nothing: C's _cmsCalloc(0) is NULL, so both refuse.
    let bytes = [0xf7u8, 0xbf, 0xbf, 0xbf, 0];
    let c = CMlu::new();
    let rc = unsafe { cmsMLUsetUTF8(c.0, c"en".as_ptr(), c"US".as_ptr(), bytes.as_ptr() as _) };
    let mut rust = Mlu::alloc(0);
    let rs = rust.set_utf8(b"en", b"US", &bytes[..4]);
    assert_eq!(rs, rc != 0);
    assert!(!rs);
    assert_eq!(rust.translations_count(), 0);
}
