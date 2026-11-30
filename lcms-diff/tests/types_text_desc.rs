//! Differential tests for the types-text-desc unit: `text` and `textDescription` tag types of
//! `lcms_core::tagtypes::text` against `Type_Text_*` / `Type_Text_Description_*` in src/cmstypes.c,
//! reached through the shim TU `c/shim_cmstypes.c`.
#![allow(non_snake_case)]
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::named::codec::WChar;
use lcms_core::named::Mlu;
use lcms_core::tagtypes::text::*;
use lcms_core::tagtypes::TagValue;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_td_read(
        kind: i32,
        buf: *const u8,
        size: u32,
        size_of_tag: u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
        pos_after: *mut u32,
        n_items: *mut u32,
        w0: *mut i32,
        w0_bytes: *mut u32,
        w1: *mut i32,
        w1_bytes: *mut u32,
        wcap: u32,
        ntrans: *mut u32,
    ) -> i32;
    fn ref_td_build_write(
        kind: i32,
        ascii: *const u8,
        wnone: *const i32,
        nnone: u32,
        wuni: *const i32,
        nuni: u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
    fn ref_td_decide(kind: i32, v: f64) -> i32;
}

const NO: &[u8] = &[0, 0];
const UNI: &[u8] = &[0xff, 0xff];
const WCAP: usize = 4096;

fn rust_read(kind: i32, bytes: &[u8], sot: u32) -> Option<(Mlu, u32)> {
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = if kind == 0 { type_text_read(&mut io, sot) } else { type_text_description_read(&mut io, sot) };
    r.ok().map(|m| (m, io.tell()))
}

fn rust_write(kind: i32, m: &Mlu) -> (bool, Vec<u8>) {
    let mut io = MemIo::open_write(1 << 16).unwrap();
    let ok =
        if kind == 0 { type_text_write(&mut io, m) } else { type_text_description_write(&mut io, m) }.is_ok();
    let n = io.tell() as usize;
    (ok, io.data()[..n].to_vec())
}

fn wide(m: &Mlu, l: &[u8]) -> (u32, Vec<WChar>) {
    let mut b = vec![0x5555 as WChar; WCAP];
    let n = m.get_wide(l, l, Some(&mut b));
    (n, b)
}

fn check_read(kind: i32, bytes: &[u8], sot: u32) {
    if bytes.is_empty() {
        return;
    }
    let mut out = vec![0u8; 1 << 16];
    let (mut out_len, mut pos, mut items, mut w0b, mut w1b, mut nt) = (0u32, 0u32, 0u32, 0u32, 0u32, 0u32);
    let mut w0 = vec![0x5555i32; WCAP];
    let mut w1 = vec![0x5555i32; WCAP];
    let c = unsafe {
        ref_td_read(
            kind,
            bytes.as_ptr(),
            bytes.len() as u32,
            sot,
            out.as_mut_ptr(),
            out.len() as u32,
            &mut out_len,
            &mut pos,
            &mut items,
            w0.as_mut_ptr(),
            &mut w0b,
            w1.as_mut_ptr(),
            &mut w1b,
            WCAP as u32,
            &mut nt,
        )
    };
    let r = rust_read(kind, bytes, sot);
    assert_eq!(r.is_some(), c > 0, "read ok mismatch kind={kind} sot={sot} bytes={bytes:?}");
    let Some((m, pos_r)) = r else { return };
    assert_eq!(items, 1);
    assert_eq!(pos_r, pos, "position kind={kind} bytes={bytes:?}");
    let (n0, b0) = wide(&m, NO);
    let (n1, b1) = wide(&m, UNI);
    assert_eq!((n0, &b0), (w0b, &w0), "wide(no lang) bytes={bytes:?}");
    assert_eq!((n1, &b1), (w1b, &w1), "wide(v2 unicode) bytes={bytes:?}");
    assert_eq!(m.translations_count(), nt);
    let (ok, wr) = rust_write(kind, &m);
    assert_eq!(ok, c == 1, "rewrite ok mismatch bytes={bytes:?}");
    assert_eq!(wr, out[..out_len as usize], "rewrite bytes mismatch kind={kind} bytes={bytes:?}");
}

fn check_build(kind: i32, ascii: Option<&[u8]>, wnone: Option<&[i32]>, wuni: Option<&[i32]>) {
    let mut m = Mlu::alloc(2);
    let mut cascii: Vec<u8> = Vec::new();
    if let Some(a) = ascii {
        cascii = a.iter().copied().filter(|&b| b != 0).collect();
        cascii.push(0);
        m.set_ascii(NO, NO, &cascii);
    }
    if let Some(w) = wnone {
        let mut v = w.to_vec();
        v.push(0);
        m.set_wide(NO, NO, &v);
    }
    if let Some(w) = wuni {
        let mut v = w.to_vec();
        v.push(0);
        m.set_wide(UNI, UNI, &v);
    }
    let mut out = vec![0u8; 1 << 16];
    let mut out_len = 0u32;
    let c = unsafe {
        ref_td_build_write(
            kind,
            if ascii.is_some() { cascii.as_ptr() } else { std::ptr::null() },
            wnone.map_or(std::ptr::null(), |w| w.as_ptr()),
            wnone.map_or(0, |w| w.len() as u32),
            wuni.map_or(std::ptr::null(), |w| w.as_ptr()),
            wuni.map_or(0, |w| w.len() as u32),
            out.as_mut_ptr(),
            out.len() as u32,
            &mut out_len,
        )
    };
    if m.dup().is_none() {
        // empty MLU: C `cmsMLUgetASCII` finds nothing (size 0); behaviour must agree, whatever it is
    }
    let (ok, wr) = rust_write(kind, &m);
    assert_eq!(ok, c != 0, "write ok mismatch kind={kind} {ascii:?} {wnone:?} {wuni:?}");
    assert_eq!(wr, out[..out_len as usize], "write bytes mismatch kind={kind} {ascii:?} {wnone:?} {wuni:?}");
}

#[test]
fn decide_matches_c() {
    for v in [0.0, 2.0, 2.1, 3.99, 3.9999999, 4.0, 4.2, 5.0, -1.0, f64::NAN, f64::INFINITY] {
        for kind in 0..2 {
            let c = unsafe { ref_td_decide(kind, v) } as u32;
            let r = if kind == 0 {
                decide_text_type(v, &TagValue::U8Array(vec![]))
            } else {
                decide_text_desc_type(v, &TagValue::U8Array(vec![]))
            };
            assert_eq!(r.0, c, "kind={kind} v={v}");
        }
    }
}

fn desc_bytes(ascii: &[u8], uni: &[u16], script: bool) -> Vec<u8> {
    let mut d = (ascii.len() as u32).to_be_bytes().to_vec();
    d.extend_from_slice(ascii);
    d.extend_from_slice(&0u32.to_be_bytes());
    d.extend_from_slice(&(uni.len() as u32).to_be_bytes());
    for u in uni {
        d.extend_from_slice(&u.to_be_bytes());
    }
    if script {
        d.extend_from_slice(&[0u8; 70]);
    }
    d
}

#[test]
fn text_read_cases() {
    for t in [
        &b""[..],
        b"\0",
        b"A",
        b"Hello\0",
        b"Hi\0there",
        b"\xff\x80abc\0",
        b"no terminator",
        &[0x7fu8; 300][..],
    ] {
        check_read(0, t, t.len() as u32);
        // SizeOfTag longer / shorter than the stream
        check_read(0, t, t.len() as u32 + 1);
        if !t.is_empty() {
            check_read(0, t, t.len() as u32 - 1);
        }
    }
    check_read(0, b"abc", u32::MAX);
}

#[test]
fn desc_read_cases() {
    let uni = [0x48u16, 0x69, 0xd83d, 0xde00, 0x41];
    for ascii in [&b""[..], b"\0", b"ABC\0", b"A\0B\0", b"\xe9t\xe9\0"] {
        for u in [&[][..], &uni[..], &[0x41, 0, 0x42][..], &[0xd83d][..], &[0xdc00, 0x41][..]] {
            for script in [false, true] {
                let d = desc_bytes(ascii, u, script);
                check_read(1, &d, d.len() as u32);
                check_read(1, &d, d.len() as u32 + 3);
                // truncations of the stream with the SizeOfTag claiming the full length
                for cut in 0..d.len() {
                    check_read(1, &d[..cut], d.len() as u32);
                    check_read(1, &d[..cut], cut as u32);
                }
            }
        }
    }
    // script part truncated by 1..70 bytes with full SizeOfTag
    let d = desc_bytes(b"AB\0", &[0x41, 0x42], true);
    for cut in 1..=70 {
        check_read(1, &d[..d.len() - cut], d.len() as u32);
    }
    // oversize counts
    check_read(1, &[0, 8, 0, 0, 1, 2, 3], 7);
    check_read(1, &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0x08, 0, 0], 12);
    check_read(1, &desc_bytes(b"", &[], false), 3);
}

#[test]
fn write_cases() {
    let strs: [&[u8]; 6] = [b"", b"A", b"ABC", b"ABCD", b"ABCDE", b"sRGB IEC61966-2.1"];
    let wides: [&[i32]; 7] = [
        &[],
        &[0x41],
        &[0x41, 0x42, 0x43],
        &[0x1f600, 0x41],
        &[0xd800, 0x41],
        &[-1, 0x100, 0xff, 0xfe],
        &[0x41, 0, 0x42],
    ];
    for kind in 0..2 {
        for a in strs {
            check_build(kind, Some(a), None, None);
            for w in wides {
                check_build(kind, Some(a), None, Some(w));
                check_build(kind, Some(a), Some(w), None);
                check_build(kind, Some(a), Some(w), Some(w));
            }
        }
        for w in wides {
            check_build(kind, None, Some(w), None);
            check_build(kind, None, None, Some(w));
            check_build(kind, None, Some(w), Some(w));
        }
        check_build(kind, None, None, None);
    }
    for len in 0..12usize {
        let s = vec![b'x'; len];
        check_build(1, Some(&s), None, None);
    }
}

#[test]
fn dup_clones() {
    let mut m = Mlu::alloc(1);
    m.set_ascii(NO, NO, b"abc");
    let v = TagValue::Mlu(m);
    let d = TextHandler.dup(&v, 1).unwrap();
    let TagValue::Mlu(d) = d else { panic!() };
    assert_eq!(d.get_ascii(NO, NO, None), 4);
    use lcms_core::tagtypes::TagTypeHandler;
    assert!(TextDescriptionHandler.dup(&TagValue::U8Array(vec![]), 1).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn text_read_random(bytes in proptest::collection::vec(any::<u8>(), 1..80), extra in 0u32..4) {
        check_read(0, &bytes, (bytes.len() as u32).saturating_sub(1) + extra);
    }

    #[test]
    fn desc_read_random(
        ascii in proptest::collection::vec(any::<u8>(), 0..20),
        uni in proptest::collection::vec(prop_oneof![any::<u16>(), 0x20u16..0x7f, 0xd800u16..0xe000], 0..20),
        script in any::<bool>(), cut in 0usize..200, sot_delta in -3i32..4,
    ) {
        let d = desc_bytes(&ascii, &uni, script);
        let cut = cut.min(d.len());
        if cut == 0 { return Ok(()); }
        let sot = (d.len() as i32 + sot_delta).max(0) as u32;
        check_read(1, &d[..cut], sot);
    }

    #[test]
    fn desc_read_raw(bytes in proptest::collection::vec(any::<u8>(), 1..120), sot in 0u32..130) {
        check_read(1, &bytes, sot);
    }

    #[test]
    fn write_random(
        ascii in proptest::option::of(proptest::collection::vec(1u8..=255, 0..20)),
        wuni in proptest::option::of(proptest::collection::vec(prop_oneof![any::<i32>(), 0x20i32..0x7f, 0xd800i32..0xe000, 0x100i32..0x20000], 0..20)),
        kind in 0i32..2,
    ) {
        check_build(kind, ascii.as_deref(), None, wuni.as_deref());
    }
}
