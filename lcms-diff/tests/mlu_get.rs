//! Differential tests for the mlu-get unit: `lcms_core::named::mlu_get` against the C
//! `cmsMLUget*` API (src/cmsnamed.c, unmodified). Buffers are sentinel-filled on both sides and
//! compared in full.
#![allow(non_snake_case)]
use core::ffi::{c_char, c_void};

use lcms_core::named::Mlu;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn cmsMLUalloc(ctx: *mut c_void, n_items: u32) -> *mut c_void;
    fn cmsMLUfree(mlu: *mut c_void);
    fn cmsMLUsetASCII(mlu: *mut c_void, l: *const c_char, c: *const c_char, s: *const c_char) -> i32;
    fn cmsMLUsetUTF8(mlu: *mut c_void, l: *const c_char, c: *const c_char, s: *const c_char) -> i32;
    fn cmsMLUsetWide(mlu: *mut c_void, l: *const c_char, c: *const c_char, s: *const i32) -> i32;
    fn cmsMLUgetASCII(mlu: *const c_void, l: *const c_char, c: *const c_char, b: *mut c_char, n: u32) -> u32;
    fn cmsMLUgetUTF8(mlu: *const c_void, l: *const c_char, c: *const c_char, b: *mut c_char, n: u32) -> u32;
    fn cmsMLUgetWide(mlu: *const c_void, l: *const c_char, c: *const c_char, b: *mut i32, n: u32) -> u32;
    fn cmsMLUgetTranslation(
        mlu: *const c_void,
        l: *const c_char,
        c: *const c_char,
        ol: *mut c_char,
        oc: *mut c_char,
    ) -> i32;
}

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

const LANGS: [[u8; 3]; 4] = [*b"en\0", *b"fr\0", *b"de\0", [0, 0, 0]];
const COUNTRIES: [[u8; 3]; 3] = [*b"US\0", *b"GB\0", [0, 0, 0]];

#[derive(Debug, Clone)]
enum Op {
    Ascii(usize, usize, Vec<u8>),
    Utf8(usize, usize, Vec<u8>),
    Wide(usize, usize, Vec<i32>),
}

fn utf8_bytes() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        3 => prop::collection::vec(1u8..=255, 0..16),
        1 => Just("a\u{e9}\u{20ac}\u{1f600}z".as_bytes().to_vec()),
        1 => Just(vec![0xed, 0xa0, 0x80, b'a']),
        1 => prop::collection::vec(prop_oneof![Just(0x41u8), Just(0xc3), Just(0xa9), Just(0xe2), Just(0x82), Just(0xac)], 0..12),
    ]
}

fn wide_chars() -> impl Strategy<Value = Vec<i32>> {
    let elem = prop_oneof![
        Just(-2i32),
        Just(-1i32),
        Just(0x7fi32),
        Just(0xffi32),
        Just(0xfei32),
        Just(0x100i32),
        Just(0xd800i32),
        Just(0xdc00i32),
        Just(0x10000i32),
        1i32..0x12000,
    ];
    prop::collection::vec(elem, 0..14)
}

fn op_strategy() -> impl Strategy<Value = Op> {
    let li = 0..LANGS.len();
    let ci = 0..COUNTRIES.len();
    prop_oneof![
        (li.clone(), ci.clone(), prop::collection::vec(1u8..=255, 0..14))
            .prop_map(|(l, c, s)| Op::Ascii(l, c, s)),
        (li.clone(), ci.clone(), utf8_bytes()).prop_map(|(l, c, s)| Op::Utf8(l, c, s)),
        (li, ci, wide_chars()).prop_map(|(l, c, s)| Op::Wide(l, c, s)),
    ]
}

fn cstr(b: &[u8]) -> Vec<u8> {
    let mut v = b.to_vec();
    v.push(0);
    v
}

fn apply(op: &Op, r: &mut Mlu, c: &CMlu) {
    match op {
        Op::Ascii(l, k, s) => {
            let (l, k) = (LANGS[*l], COUNTRIES[*k]);
            let a = r.set_ascii(&l, &k, s);
            let cs = cstr(s);
            let b = unsafe { cmsMLUsetASCII(c.0, l.as_ptr() as _, k.as_ptr() as _, cs.as_ptr() as _) };
            assert_eq!(a, b != 0);
        }
        Op::Utf8(l, k, s) => {
            let (l, k) = (LANGS[*l], COUNTRIES[*k]);
            let a = r.set_utf8(&l, &k, s);
            let cs = cstr(s);
            let b = unsafe { cmsMLUsetUTF8(c.0, l.as_ptr() as _, k.as_ptr() as _, cs.as_ptr() as _) };
            assert_eq!(a, b != 0);
        }
        Op::Wide(l, k, s) => {
            let (l, k) = (LANGS[*l], COUNTRIES[*k]);
            let mut w = s.clone();
            w.push(0);
            let a = r.set_wide(&l, &k, &w);
            let b = unsafe { cmsMLUsetWide(c.0, l.as_ptr() as _, k.as_ptr() as _, w.as_ptr()) };
            assert_eq!(a, b != 0);
        }
    }
}

fn check_queries(r: &Mlu, c: &CMlu, l: [u8; 3], k: [u8; 3]) -> Result<(), TestCaseError> {
    let (lp, kp) = (l.as_ptr() as *const c_char, k.as_ptr() as *const c_char);
    // translation
    let (mut ol, mut oc) = ([0 as c_char; 3], [0 as c_char; 3]);
    let ok = unsafe { cmsMLUgetTranslation(c.0, lp, kp, ol.as_mut_ptr(), oc.as_mut_ptr()) };
    match r.get_translation(&l, &k) {
        None => prop_assert_eq!(ok, 0),
        Some((rl, rc)) => {
            prop_assert!(ok != 0);
            prop_assert_eq!(rl, [ol[0] as u8, ol[1] as u8, ol[2] as u8]);
            prop_assert_eq!(rc, [oc[0] as u8, oc[1] as u8, oc[2] as u8]);
        }
    }
    // size queries
    prop_assert_eq!(r.get_ascii(&l, &k, None), unsafe {
        cmsMLUgetASCII(c.0, lp, kp, core::ptr::null_mut(), 0)
    });
    prop_assert_eq!(r.get_utf8(&l, &k, None), unsafe {
        cmsMLUgetUTF8(c.0, lp, kp, core::ptr::null_mut(), 0)
    });
    let wsize = unsafe { cmsMLUgetWide(c.0, lp, kp, core::ptr::null_mut(), 0) };
    prop_assert_eq!(r.get_wide(&l, &k, None), wsize);

    let ascii_full = r.get_ascii(&l, &k, None) as usize;
    for n in 0..=ascii_full + 2 {
        let mut rb = vec![0xaau8; n];
        let mut cb = vec![0xaau8; n];
        let rr = r.get_ascii(&l, &k, Some(&mut rb));
        let cr = unsafe { cmsMLUgetASCII(c.0, lp, kp, cb.as_mut_ptr() as _, n as u32) };
        prop_assert_eq!(rr, cr, "ascii ret n={}", n);
        prop_assert_eq!(rb, cb, "ascii buf n={}", n);
    }
    let utf8_full = r.get_utf8(&l, &k, None) as usize;
    for n in 0..=utf8_full + 2 {
        // Pad C so any unconditional C write past n stays visible only within the compared prefix.
        let mut rb = vec![0xaau8; n];
        let mut cb = vec![0xaau8; n];
        let rr = r.get_utf8(&l, &k, Some(&mut rb));
        let cr = unsafe { cmsMLUgetUTF8(c.0, lp, kp, cb.as_mut_ptr() as _, n as u32) };
        prop_assert_eq!(rr, cr, "utf8 ret n={}", n);
        prop_assert_eq!(rb, cb, "utf8 buf n={}", n);
    }
    // wide: every byte size, including non-multiples of 4. C buffers get slack for its terminator write.
    for bytes in 0..=wsize + 8 {
        let words = (bytes as usize + 3) / 4 + 1;
        let mut rb = vec![0x5555i32; words];
        let mut cb = vec![0x5555i32; words];
        let rr = r.get_wide_bytes(&l, &k, Some(&mut rb), bytes);
        let cr = unsafe { cmsMLUgetWide(c.0, lp, kp, cb.as_mut_ptr(), bytes) };
        prop_assert_eq!(rr, cr, "wide ret bytes={}", bytes);
        prop_assert_eq!(rb, cb, "wide buf bytes={}", bytes);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn getters_match_c(ops in prop::collection::vec(op_strategy(), 0..6)) {
        let mut r = Mlu::alloc(0);
        let c = CMlu::new();
        for op in &ops {
            apply(op, &mut r, &c);
        }
        for l in LANGS {
            for k in COUNTRIES {
                check_queries(&r, &c, l, k)?;
            }
        }
        // missing language pointer (code 0) is covered by LANGS[3] / COUNTRIES[2]
    }
}

#[test]
fn empty_mlu_returns_zero_in_both() {
    let c = CMlu::new();
    let r = Mlu::alloc(0);
    check_queries(&r, &c, *b"en\0", *b"US\0").unwrap();
}
