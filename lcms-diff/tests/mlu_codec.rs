//! Differential tests: lcms_core::named::codec vs the static helpers of cmsnamed.c (strTo16, strFrom16,
//! decodeUTF8, encodeUTF8) via c/shim_named.c. wchar_t is 4 bytes (checked).
use lcms_core::named::codec::*;
use lcms_diff as _; // links the C reference
use proptest::prelude::*;
use std::ffi::{c_char, CString};

extern "C" {
    fn ref_strTo16(s: *const c_char) -> u16;
    fn ref_strFrom16(s: *mut c_char, n: u16);
    fn ref_decodeUTF8(out: *mut i32, input: *const c_char) -> u32;
    fn ref_encodeUTF8(out: *mut c_char, input: *const i32, max_wchars: u32, max_chars: u32) -> u32;
    fn ref_wchar_size() -> u32;
}

fn c_decode(bytes: &[u8]) -> Vec<i32> {
    let cs = CString::new(bytes.iter().copied().take_while(|&b| b != 0).collect::<Vec<u8>>()).unwrap();
    let n = unsafe { ref_decodeUTF8(std::ptr::null_mut(), cs.as_ptr()) } as usize;
    let mut out = vec![0x5a5a5a5ai32; n + 1];
    let m = unsafe { ref_decodeUTF8(out.as_mut_ptr(), cs.as_ptr()) } as usize;
    assert_eq!(n, m, "C size query vs write disagree");
    out.truncate(n);
    out
}

#[test]
fn wchar_is_32_bit() {
    assert_eq!(unsafe { ref_wchar_size() }, 4);
}

#[test]
fn str_codes_exhaustive() {
    // every u16 through strFrom16, and every 2-char combination through strTo16
    for n in 0..=65535u16 {
        let mut c = [0 as c_char; 3];
        unsafe { ref_strFrom16(c.as_mut_ptr(), n) };
        let r = str_from_16(n);
        assert_eq!([c[0] as u8, c[1] as u8, c[2] as u8], r, "n={n}");
        let s = [r[0], r[1], 0u8];
        assert_eq!(str_to_16(Some(&s)), unsafe { ref_strTo16(s.as_ptr() as *const c_char) });
    }
    for a in 0..=255u8 {
        for b in 0..=255u8 {
            let s = [a, b, b'x'];
            assert_eq!(str_to_16(Some(&s)), unsafe { ref_strTo16(s.as_ptr() as *const c_char) }, "{a} {b}");
        }
    }
}

#[test]
fn decode_every_1_and_2_byte_input() {
    for a in 1..=255u8 {
        assert_eq!(decode_utf8(&[a]), c_decode(&[a]), "a={a:#x}");
        for b in 1..=255u8 {
            assert_eq!(decode_utf8(&[a, b]), c_decode(&[a, b]), "{a:#x} {b:#x}");
        }
    }
}

#[test]
fn decode_every_scalar_value_utf8() {
    for cp in 0x1..=0x10FFFFu32 {
        if let Some(ch) = char::from_u32(cp) {
            let mut b = [0u8; 4];
            let s = ch.encode_utf8(&mut b).as_bytes();
            assert_eq!(decode_utf8(s), c_decode(s), "cp={cp:#x}");
        }
    }
}

fn c_encode(
    w: &[i32],
    max_wchars: u32,
    max_chars: u32,
    out_len: usize,
    fill: u8,
    with_out: bool,
) -> (u32, Vec<u8>) {
    let mut out = vec![fill; out_len];
    let n = unsafe {
        ref_encodeUTF8(
            if with_out { out.as_mut_ptr() as *mut c_char } else { std::ptr::null_mut() },
            w.as_ptr(),
            max_wchars,
            max_chars,
        )
    };
    (n, out)
}

fn check_encode(w: &[i32], max_wchars: u32, max_chars: u32) -> Result<(), TestCaseError> {
    // the C function requires the input be NUL-terminated within max_wchars; give it a terminator
    let mut z = w.to_vec();
    z.push(0);
    let (cn, _) = c_encode(&z, max_wchars, max_chars, 0, 0, false);
    // C writes up to max_chars bytes (cap at 64 here, as in lcms callers sizing from the query)
    let mut buf_len = max_chars as usize;
    if buf_len > 4096 {
        buf_len = 4096;
    }
    let (cn2, cout) = c_encode(&z, max_wchars, max_chars, buf_len, 0xA5, true);
    prop_assert_eq!(cn, cn2, "size query vs write");
    let mut rout = vec![0xA5u8; buf_len];
    let rn = encode_utf8(Some(&mut rout), &z, max_wchars, max_chars);
    prop_assert_eq!(rn, cn, "size w={:x?} mw={} mc={}", w, max_wchars, max_chars);
    prop_assert_eq!(rout, cout, "bytes w={:x?} mw={} mc={}", w, max_wchars, max_chars);
    prop_assert_eq!(encode_utf8(None, &z, max_wchars, max_chars), cn);
    Ok(())
}

fn wchar() -> impl Strategy<Value = i32> {
    prop_oneof![
        1i32..0x80,
        0x80i32..0x800,
        0x800i32..0x10000,
        0xD800i32..0xE000,
        0x10000i32..0x110000,
        0x110000i32..0x7fffffff,
        i32::MIN..0,
        prop::sample::select(vec![
            0x7f,
            0x80,
            0x7ff,
            0x800,
            0xffff,
            0x10000,
            0x10ffff,
            0x110000,
            0xd800,
            0xdfff,
            -1,
            i32::MIN
        ])
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn p_decode_random_bytes(b in prop::collection::vec(prop_oneof![1u8..0x80, 0x80u8..0xc0, 0xc0u8..0xe0, 0xe0u8..0xf0, 0xf0u8..=255], 0..24)) {
        prop_assert_eq!(decode_utf8(&b), c_decode(&b), "{:x?}", b);
    }
    #[test]
    fn p_encode(w in prop::collection::vec(wchar(), 0..10), mw in 0u32..14, mc in 0u32..48) {
        check_encode(&w, mw, mc)?;
    }
    #[test]
    fn p_encode_fits(w in prop::collection::vec(wchar(), 0..10)) {
        // generous limits: full conversion
        let n = w.len() as u32 + 1;
        check_encode(&w, n, 4 * n + 4)?;
    }
    #[test]
    fn p_roundtrip_valid_text(s in "\\PC{0,20}") {
        let w = decode_utf8(s.as_bytes());
        prop_assert_eq!(&w, &c_decode(s.as_bytes()));
    }
}
