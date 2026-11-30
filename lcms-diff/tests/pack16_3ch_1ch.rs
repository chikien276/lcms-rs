//! Differential tests: 3-channel and 1-channel fixed packers of `lcms_core::pack::pack16_3ch_1ch` vs cmspack.c
//! (`Pack3Bytes*`, `Pack3Words*`, `Pack1*`, reached through `c/shim_pack.c`). Unit: pack16-3ch-1ch.
//!
//! Each case compares the whole output buffer, pre-filled with random bytes so that skipped padding bytes and
//! stray writes show up, and the returned position, bit for bit. The one-channel packers depend only on `w[0]`,
//! so they are exhaustive over all 65536 values. The three-channel packers use proptest with 10^5 cases over
//! random 16-channel working values, with edge values mixed in.
use lcms_core::context::Context;
use lcms_core::format::{PixelFormat, TransformInfo};
use lcms_core::pack::pack16_3ch_1ch::*;
use lcms_core::types::MAX_CHANNELS;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

type RustPack = fn(&TransformInfo, &[u16; MAX_CHANNELS], &mut [u8], usize, u32) -> usize;
type CPack = unsafe extern "C" fn(u32, *const u16, *mut u8, u32) -> u32;

extern "C" {
    fn ref_Pack3Bytes(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3BytesOptimized(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3BytesSwap(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3BytesSwapOptimized(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3Words(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3WordsSwap(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3WordsBigEndian(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack1Byte(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack1ByteReversed(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack1ByteSkip1(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack1ByteSkip1SwapFirst(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack1Word(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack1WordReversed(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack1WordBigEndian(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack1WordSkip1(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack1WordSkip1SwapFirst(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
}

/// Pre-filled buffer length. The largest C write is 6 bytes at `pos + 2` (Pack3Words family), and `pos` is at
/// most `MAX_POS`, so every C store stays inside the buffer.
const BUF: usize = 32;
const MAX_POS: usize = 8;
const CASES: u32 = 100_000;

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: CASES, failure_persistence: None, ..ProptestConfig::default() }
}

/// Runs one Rust packer and its C reference on the same inputs, then compares the returned position and the whole
/// buffer.
fn run(
    info: &TransformInfo,
    rs: RustPack,
    cf: CPack,
    w: &[u16; MAX_CHANNELS],
    init: &[u8],
    pos: usize,
    stride: u32,
) {
    let mut rb = init.to_vec();
    let rr = rs(info, w, &mut rb, pos, stride);
    let mut cb = init.to_vec();
    // SAFETY: `cb` has BUF bytes and `pos <= MAX_POS`, and the C packer writes at most 6 bytes from `pos`.
    // `w` holds MAX_CHANNELS entries, as the REF_PACK wrapper copies them. C ignores the format and stride.
    let cr = unsafe { cf(0, w.as_ptr(), cb.as_mut_ptr().add(pos), stride) } as usize + pos;
    assert_eq!(rr, cr, "return position, pos {pos}");
    assert_bits_eq!(rb, cb);
}

/// Sixteen working values, biased toward the edge values that matter for rounding and byte swapping.
fn channels() -> impl Strategy<Value = [u16; MAX_CHANNELS]> {
    proptest::collection::vec(
        prop_oneof![
            any::<u16>(),
            Just(0u16),
            Just(0xffffu16),
            Just(0x8000u16),
            Just(0x00ffu16),
            Just(0x0101u16),
            Just(0x7f7fu16),
            Just(0x80ffu16),
        ],
        MAX_CHANNELS,
    )
    .prop_map(|v| {
        let mut w = [0u16; MAX_CHANNELS];
        w.copy_from_slice(&v);
        w
    })
}

fn init_bytes() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(any::<u8>(), BUF)
}

/// Fixed background used by the exhaustive loops, so that any byte the packer does not write is visible.
fn background() -> Vec<u8> {
    (0..BUF).map(|i| (i * 37 + 11) as u8).collect()
}

/// Every one-channel packer with its C reference.
fn one_channel_cases() -> [(&'static str, RustPack, CPack); 8] {
    [
        ("Pack1Byte", pack1_byte, ref_Pack1Byte),
        ("Pack1ByteReversed", pack1_byte_reversed, ref_Pack1ByteReversed),
        ("Pack1ByteSkip1", pack1_byte_skip1, ref_Pack1ByteSkip1),
        ("Pack1ByteSkip1SwapFirst", pack1_byte_skip1_swap_first, ref_Pack1ByteSkip1SwapFirst),
        ("Pack1Word", pack1_word, ref_Pack1Word),
        ("Pack1WordReversed", pack1_word_reversed, ref_Pack1WordReversed),
        ("Pack1WordBigEndian", pack1_word_big_endian, ref_Pack1WordBigEndian),
        ("Pack1WordSkip1", pack1_word_skip1, ref_Pack1WordSkip1),
    ]
}

#[test]
fn one_channel_exhaustive() {
    let ctx = Context::new();
    let info = TransformInfo { in_fmt: PixelFormat(0), out_fmt: PixelFormat(0), ctx: &ctx, flags: 0 };
    let bg = background();
    // Only w[0] is read by the one-channel packers. The other channels are set to a non-trivial pattern.
    for (name, rs, cf) in one_channel_cases() {
        for v in 0..=u16::MAX {
            let mut w = [0u16; MAX_CHANNELS];
            for (i, x) in w.iter_mut().enumerate() {
                *x = (i as u16).wrapping_mul(0x1357).wrapping_add(0x0abc);
            }
            w[0] = v;
            for pos in [0usize, MAX_POS] {
                // A mismatch panics from `assert_bits_eq!`. `name` is printed by the test harness on failure.
                let _ = name;
                run(&info, rs, cf, &w, &bg, pos, 3);
            }
        }
    }
}

macro_rules! prop_fn {
    ($name:ident, $rs:expr, $cf:expr) => {
        proptest! {
            #![proptest_config(cfg())]
            #[test]
            fn $name(w in channels(), init in init_bytes(), pos in 0usize..=MAX_POS, stride in any::<u32>()) {
                let ctx = Context::new();
                let info = TransformInfo { in_fmt: PixelFormat(0), out_fmt: PixelFormat(0), ctx: &ctx, flags: 0 };
                run(&info, $rs, $cf, &w, &init, pos, stride);
            }
        }
    };
}

prop_fn!(prop_pack3_bytes, pack3_bytes, ref_Pack3Bytes);
prop_fn!(prop_pack3_bytes_optimized, pack3_bytes_optimized, ref_Pack3BytesOptimized);
prop_fn!(prop_pack3_bytes_swap, pack3_bytes_swap, ref_Pack3BytesSwap);
prop_fn!(prop_pack3_bytes_swap_optimized, pack3_bytes_swap_optimized, ref_Pack3BytesSwapOptimized);
prop_fn!(prop_pack3_words, pack3_words, ref_Pack3Words);
prop_fn!(prop_pack3_words_swap, pack3_words_swap, ref_Pack3WordsSwap);
prop_fn!(prop_pack3_words_big_endian, pack3_words_big_endian, ref_Pack3WordsBigEndian);
prop_fn!(prop_pack1_byte, pack1_byte, ref_Pack1Byte);
prop_fn!(prop_pack1_byte_reversed, pack1_byte_reversed, ref_Pack1ByteReversed);
prop_fn!(prop_pack1_byte_skip1, pack1_byte_skip1, ref_Pack1ByteSkip1);
prop_fn!(prop_pack1_byte_skip1_swap_first, pack1_byte_skip1_swap_first, ref_Pack1ByteSkip1SwapFirst);
prop_fn!(prop_pack1_word, pack1_word, ref_Pack1Word);
prop_fn!(prop_pack1_word_reversed, pack1_word_reversed, ref_Pack1WordReversed);
prop_fn!(prop_pack1_word_big_endian, pack1_word_big_endian, ref_Pack1WordBigEndian);
prop_fn!(prop_pack1_word_skip1, pack1_word_skip1, ref_Pack1WordSkip1);
prop_fn!(prop_pack1_word_skip1_swap_first, pack1_word_skip1_swap_first, ref_Pack1WordSkip1SwapFirst);
