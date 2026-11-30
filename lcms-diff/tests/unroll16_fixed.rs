//! Differential tests: `lcms_core::pack::unroll16` (fixed-layout 8/16-bit unrollers of cmspack.c) vs the C
//! reference. The static C functions are reached through `c/shim_pack.c` (`ref_Unroll*`), which takes a byte
//! position and returns the new byte position. Unit: unroll16-fixed.
//!
//! Every case compares the 16 working values (with a non-zero sentinel, so stray writes show up) and the
//! returned position. Domains of at most 2^16 (two-byte or one-word inputs) are exhaustive; the rest use
//! proptest with 10^5 cases over random pixels at random positions.
use lcms_core::context::Context;
use lcms_core::format::{PixelFormat, TransformInfo, Unroll16};
use lcms_core::pack::unroll16::*;
use lcms_diff::cmp::bits_eq;
use proptest::prelude::*;

type RefFn = unsafe extern "C" fn(*const u8, u32, *mut u16, u32) -> u32;

extern "C" {
    fn ref_Unroll4Bytes(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll4BytesReverse(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll4BytesSwapFirst(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll4BytesSwap(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll4BytesSwapSwapFirst(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll3Bytes(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll3BytesSkip1Swap(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll3BytesSkip1SwapSwapFirst(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll3BytesSkip1SwapFirst(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll3BytesSwap(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_UnrollLabV2_8(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_UnrollALabV2_8(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_UnrollLabV2_16(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll2Bytes(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll1Byte(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll1ByteSkip1(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll1ByteSkip2(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll1ByteReversed(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll4Words(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll4WordsReverse(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll4WordsSwapFirst(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll4WordsSwap(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll4WordsSwapSwapFirst(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll3Words(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll3WordsSwap(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll3WordsSkip1Swap(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll3WordsSkip1SwapFirst(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll1Word(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll1WordReversed(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll1WordSkip3(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
    fn ref_Unroll2Words(buf: *const u8, pos: u32, w: *mut u16, stride: u32) -> u32;
}

const CASES: u32 = 100_000;

/// Largest pixel consumed by any fixed unroller (`Unroll1WordSkip3`, 8 bytes).
const MAX_PIXEL: usize = 8;

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: CASES, failure_persistence: None, ..ProptestConfig::default() }
}

/// Every function of the unit, with its C reference.
fn cases() -> Vec<(&'static str, Unroll16, RefFn)> {
    vec![
        ("unroll4_bytes", unroll4_bytes, ref_Unroll4Bytes),
        ("unroll4_bytes_reverse", unroll4_bytes_reverse, ref_Unroll4BytesReverse),
        ("unroll4_bytes_swap_first", unroll4_bytes_swap_first, ref_Unroll4BytesSwapFirst),
        ("unroll4_bytes_swap", unroll4_bytes_swap, ref_Unroll4BytesSwap),
        ("unroll4_bytes_swap_swap_first", unroll4_bytes_swap_swap_first, ref_Unroll4BytesSwapSwapFirst),
        ("unroll3_bytes", unroll3_bytes, ref_Unroll3Bytes),
        ("unroll3_bytes_skip1_swap", unroll3_bytes_skip1_swap, ref_Unroll3BytesSkip1Swap),
        (
            "unroll3_bytes_skip1_swap_swap_first",
            unroll3_bytes_skip1_swap_swap_first,
            ref_Unroll3BytesSkip1SwapSwapFirst,
        ),
        ("unroll3_bytes_skip1_swap_first", unroll3_bytes_skip1_swap_first, ref_Unroll3BytesSkip1SwapFirst),
        ("unroll3_bytes_swap", unroll3_bytes_swap, ref_Unroll3BytesSwap),
        ("unroll_lab_v2_8", unroll_lab_v2_8, ref_UnrollLabV2_8),
        ("unroll_alab_v2_8", unroll_alab_v2_8, ref_UnrollALabV2_8),
        ("unroll_lab_v2_16", unroll_lab_v2_16, ref_UnrollLabV2_16),
        ("unroll2_bytes", unroll2_bytes, ref_Unroll2Bytes),
        ("unroll1_byte", unroll1_byte, ref_Unroll1Byte),
        ("unroll1_byte_skip1", unroll1_byte_skip1, ref_Unroll1ByteSkip1),
        ("unroll1_byte_skip2", unroll1_byte_skip2, ref_Unroll1ByteSkip2),
        ("unroll1_byte_reversed", unroll1_byte_reversed, ref_Unroll1ByteReversed),
        ("unroll4_words", unroll4_words, ref_Unroll4Words),
        ("unroll4_words_reverse", unroll4_words_reverse, ref_Unroll4WordsReverse),
        ("unroll4_words_swap_first", unroll4_words_swap_first, ref_Unroll4WordsSwapFirst),
        ("unroll4_words_swap", unroll4_words_swap, ref_Unroll4WordsSwap),
        ("unroll4_words_swap_swap_first", unroll4_words_swap_swap_first, ref_Unroll4WordsSwapSwapFirst),
        ("unroll3_words", unroll3_words, ref_Unroll3Words),
        ("unroll3_words_swap", unroll3_words_swap, ref_Unroll3WordsSwap),
        ("unroll3_words_skip1_swap", unroll3_words_skip1_swap, ref_Unroll3WordsSkip1Swap),
        ("unroll3_words_skip1_swap_first", unroll3_words_skip1_swap_first, ref_Unroll3WordsSkip1SwapFirst),
        ("unroll1_word", unroll1_word, ref_Unroll1Word),
        ("unroll1_word_reversed", unroll1_word_reversed, ref_Unroll1WordReversed),
        ("unroll1_word_skip3", unroll1_word_skip3, ref_Unroll1WordSkip3),
        ("unroll2_words", unroll2_words, ref_Unroll2Words),
    ]
}

/// Working values before the call: a non-zero sentinel, so that writes past the pixel are visible.
fn sentinel() -> [u16; 16] {
    core::array::from_fn(|i| 0x1000 + i as u16)
}

fn rust_run(ctx: &Context, f: Unroll16, buf: &[u8], pos: usize) -> ([u16; 16], u32) {
    let info = TransformInfo { in_fmt: PixelFormat(0), out_fmt: PixelFormat(0), ctx, flags: 0 };
    let mut w = sentinel();
    let p = f(&info, &mut w, buf, pos, 0);
    (w, p as u32)
}

fn c_run(f: RefFn, buf: &[u8], pos: usize) -> ([u16; 16], u32) {
    // The C code reads only the pixel, which is at most MAX_PIXEL bytes past `pos`.
    assert!(buf.len() >= pos + MAX_PIXEL, "test buffer too short for the C reference");
    let mut w = sentinel();
    // SAFETY: `buf` covers `pos + MAX_PIXEL` bytes (asserted above), which bounds every C read; `w` has 16 entries.
    let p = unsafe { f(buf.as_ptr(), pos as u32, w.as_mut_ptr(), 0) };
    (w, p)
}

/// Compares one call of the Rust function and the C reference. Returns the mismatch report.
fn diff_one(
    ctx: &Context,
    name: &str,
    rf: Unroll16,
    cf: RefFn,
    buf: &[u8],
    pos: usize,
) -> Result<(), String> {
    let (rw, rp) = rust_run(ctx, rf, buf, pos);
    let (cw, cp) = c_run(cf, buf, pos);
    if rp != cp {
        return Err(format!("{name}: position rust={rp} c={cp} (buf {buf:02x?}, pos {pos})"));
    }
    bits_eq(&rw[..], &cw[..]).map_err(|e| format!("{name} (buf {buf:02x?}, pos {pos}): {e}"))
}

/// Exhaustive over the 16-bit domain: the two bytes (or the one word) at the start of the buffer.
#[test]
fn two_byte_functions_exhaustive() {
    let two_byte = [
        "unroll2_bytes",
        "unroll1_byte",
        "unroll1_byte_skip1",
        "unroll1_byte_skip2",
        "unroll1_byte_reversed",
    ];
    let one_word = ["unroll1_word", "unroll1_word_reversed", "unroll1_word_skip3"];
    let ctx = Context::new();
    for (name, rf, cf) in cases() {
        if !two_byte.contains(&name) && !one_word.contains(&name) {
            continue;
        }
        for v in 0..=u16::MAX {
            let mut buf = [0xA5u8; MAX_PIXEL + 1];
            buf[0..2].copy_from_slice(&v.to_le_bytes());
            // Native order matters for the word variants, so also exercise the bytes swapped.
            let mut buf_swapped = buf;
            buf_swapped[0..2].copy_from_slice(&v.to_be_bytes());
            diff_one(&ctx, name, rf, cf, &buf, 0).unwrap();
            diff_one(&ctx, name, rf, cf, &buf_swapped, 0).unwrap();
        }
    }
}

/// Exhaustive over the single byte at the start of a 1-byte gray pixel, at every position in a small buffer.
#[test]
fn gray_byte_functions_exhaustive() {
    let ctx = Context::new();
    for (name, rf, cf) in cases() {
        if !name.starts_with("unroll1_byte") && name != "unroll2_bytes" {
            continue;
        }
        for v in 0..=u8::MAX {
            for pos in 0..3usize {
                let mut buf = [0x5Cu8; MAX_PIXEL + 3];
                buf[pos] = v;
                diff_one(&ctx, name, rf, cf, &buf, pos).unwrap();
            }
        }
    }
}

proptest! {
    #![proptest_config(cfg())]

    /// Random pixels at random byte positions, for every function.
    #[test]
    fn fixed_unrollers_match_c(pos in 0usize..=5, data in proptest::collection::vec(any::<u8>(), MAX_PIXEL + 5)) {
        let buf = &data[..pos + MAX_PIXEL];
        let ctx = Context::new();
        for (name, rf, cf) in cases() {
            if let Err(e) = diff_one(&ctx, name, rf, cf, buf, pos) {
                return Err(TestCaseError::fail(e));
            }
        }
    }
}

/// Edge values for bytes and words, at position 0 and at position 3 of a padded buffer.
#[test]
fn edge_values_match_c() {
    let edges: [u8; 8] = [0x00, 0x01, 0x7f, 0x80, 0xfe, 0xff, 0x40, 0xc0];
    let ctx = Context::new();
    for (name, rf, cf) in cases() {
        for &a in &edges {
            for &b in &edges {
                for &c in &edges {
                    for &d in &edges {
                        let buf = [a, b, c, d, a ^ 0xff, b ^ 0xff, c ^ 0xff, d ^ 0xff];
                        diff_one(&ctx, name, rf, cf, &buf, 0).unwrap();
                        let mut padded = vec![0x33u8; 3];
                        padded.extend_from_slice(&buf);
                        diff_one(&ctx, name, rf, cf, &padded, 3).unwrap();
                    }
                }
            }
        }
    }
}
