//! Differential tests: `lcms_core::error` against the C reference `src/cmserr.c`. Unit: core-error-log.
//!
//! The extern block is local to this file on purpose: `ffi.rs` belongs to the diff-harness unit.
use core::ffi::{c_char, c_void, CStr};
// Pulls in the crate so the C reference archive (liblcms2ref.a) is passed to the linker.
use lcms_core::error::{
    get_encoded_cmm_version, signal_error, strcasecmp, tag_signature_to_string, truncate_message, ErrorCode,
};
use lcms_core::sig::TagSig;
use lcms_diff as _;
use proptest::prelude::*;
use std::ffi::CString;
use std::sync::Mutex;

extern "C" {
    fn cmsGetEncodedCMMversion() -> i32;
    fn cmsstrcasecmp(s1: *const c_char, s2: *const c_char) -> i32;
    fn _cmsTagSignature2String(string: *mut c_char, sig: u32);
    fn cmsSetLogErrorHandler(f: Option<unsafe extern "C" fn(*mut c_void, u32, *const c_char)>);
    // Variadic, so the test drives it with a real format string as C callers do.
    fn cmsSignalError(ctx: *mut c_void, code: u32, text: *const c_char, ...);
}

/// Copies `bytes` and appends the NUL terminator C expects.
fn c_str(bytes: &[u8]) -> Vec<u8> {
    let mut v = bytes.to_vec();
    v.push(0);
    v
}

fn c_strcasecmp(a: &[u8], b: &[u8]) -> i32 {
    let (a, b) = (c_str(a), c_str(b));
    // SAFETY: both buffers are NUL-terminated and live across the call.
    unsafe { cmsstrcasecmp(a.as_ptr().cast(), b.as_ptr().cast()) }
}

#[test]
fn version_matches_c() {
    // SAFETY: pure function with no arguments.
    let c = unsafe { cmsGetEncodedCMMversion() };
    assert_eq!(c, 2200);
    assert_eq!(get_encoded_cmm_version() as i32, c);
}

#[test]
fn strcasecmp_exhaustive_single_bytes_match_c() {
    for a in 0u16..=255 {
        for b in 0u16..=255 {
            let (a, b) = (a as u8, b as u8);
            assert_eq!(strcasecmp(&[a], &[b]), c_strcasecmp(&[a], &[b]), "a={a:#x} b={b:#x}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100_000))]

    #[test]
    fn strcasecmp_random_bytes_match_c(
        a in prop::collection::vec(any::<u8>(), 0..24),
        b in prop::collection::vec(any::<u8>(), 0..24),
    ) {
        prop_assert_eq!(strcasecmp(&a, &b), c_strcasecmp(&a, &b));
    }

    #[test]
    fn strcasecmp_case_variants_match_c(
        a in prop::collection::vec(prop_oneof![b'a'..=b'z', b'A'..=b'Z', b'0'..=b'9', Just(b' ')], 0..24),
        flips in prop::collection::vec(any::<bool>(), 24),
        tail in prop::collection::vec(any::<u8>(), 0..3),
    ) {
        // b is a with random case toggles, sometimes with a different tail.
        let mut b: Vec<u8> = a
            .iter()
            .zip(flips.iter().cycle())
            .map(|(&c, &f)| if f { c ^ 0x20 } else { c })
            .collect();
        b.extend_from_slice(&tail);
        prop_assert_eq!(strcasecmp(&a, &b), c_strcasecmp(&a, &b));
        prop_assert_eq!(strcasecmp(&b, &a), c_strcasecmp(&b, &a));
    }

    #[test]
    fn tag_signature_random_matches_c(sig in any::<u32>()) {
        let mut buf = [0 as c_char; 5];
        // SAFETY: buf holds 5 bytes, the size _cmsTagSignature2String writes.
        unsafe { _cmsTagSignature2String(buf.as_mut_ptr(), sig) };
        let rust = tag_signature_to_string(TagSig(sig));
        let c: [u8; 5] = buf.map(|c| c as u8);
        prop_assert_eq!(rust, c);
    }
}

#[test]
fn tag_signature_printable_and_edge_match_c() {
    let fixed: Vec<u32> = [0u32, 0xFFFF_FFFF, 0x0102_0304, 0x7F7F_7F7F, 0x8080_8080]
        .into_iter()
        .chain((0x20u8..0x7F).flat_map(|c| {
            // every printable byte in every position, and repeated
            let c = c as u32;
            [
                c << 24 | 0x41_42_43,
                0x41 << 24 | c << 16 | 0x42_43,
                0x41_42 << 16 | c << 8 | 0x43,
                0x41_42_43 << 8 | c,
                c * 0x0101_0101,
            ]
        }))
        .collect();
    for sig in fixed {
        let mut buf = [0 as c_char; 5];
        // SAFETY: buf holds 5 bytes, the size _cmsTagSignature2String writes.
        unsafe { _cmsTagSignature2String(buf.as_mut_ptr(), sig) };
        let c: [u8; 5] = buf.map(|c| c as u8);
        assert_eq!(tag_signature_to_string(TagSig(sig)), c, "sig={sig:#010x}");
    }
}

/// Message captured by the C log handler: (code, text bytes).
static LAST: Mutex<Option<(u32, Vec<u8>)>> = Mutex::new(None);

unsafe extern "C" fn capture(_ctx: *mut c_void, code: u32, text: *const c_char) {
    // SAFETY: cmsSignalError passes a NUL-terminated buffer of the formatted message.
    let bytes = unsafe { CStr::from_ptr(text) }.to_bytes().to_vec();
    *LAST.lock().unwrap() = Some((code, bytes));
}

#[test]
fn signal_error_text_and_truncation_match_c() {
    // SAFETY: installs a plain C-ABI callback on the global (NULL) context.
    unsafe { cmsSetLogErrorHandler(Some(capture)) };
    for n in [0usize, 1, 1021, 1022, 1023, 1024, 5000] {
        let msg = "x".repeat(n);
        let c_msg = CString::new(msg.clone()).unwrap();
        *LAST.lock().unwrap() = None;
        // SAFETY: "%s" consumes one NUL-terminated string argument.
        unsafe { cmsSignalError(core::ptr::null_mut(), 2, c"%s".as_ptr(), c_msg.as_ptr()) };
        let (code, text) = LAST.lock().unwrap().clone().expect("C handler was not called");
        assert_eq!(code, 2, "n={n}");
        assert_eq!(text, truncate_message(&msg).as_bytes(), "n={n}");
        assert_eq!(text.len(), n.min(1022), "n={n}");
    }

    // A real format with %d and %s, as C call sites use.
    *LAST.lock().unwrap() = None;
    // SAFETY: the variadic arguments match the format (one int, the 3 as c_int).
    unsafe {
        cmsSignalError(
            core::ptr::null_mut(),
            ErrorCode::Range as u32,
            c"Couldn't link '%d' profiles (%s)".as_ptr(),
            3i32,
            c"ok".as_ptr(),
        )
    };
    let (code, text) = LAST.lock().unwrap().clone().expect("C handler was not called");
    assert_eq!(code, ErrorCode::Range as u32);
    assert_eq!(text, b"Couldn't link '3' profiles (ok)");

    // The Rust side reproduces the same text and code from the same message.
    let e = signal_error(&lcms_core::Context::new(), ErrorCode::Range, "Couldn't link '3' profiles (ok)");
    assert_eq!(e.code as u32, code);
    assert_eq!(e.msg.as_bytes(), text.as_slice());

    // Back to the default (silent) handler.
    // SAFETY: NULL restores the built-in no-op handler.
    unsafe { cmsSetLogErrorHandler(None) };
}
