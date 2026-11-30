//! Differential tests: fixed 4-channel, 6-channel and Lab V2 packers of `lcms_core::pack::pack16_fixed` vs
//! cmspack.c (`Pack6*`, `Pack4*`, `PackLabV2_8`, `PackALabV2_8`, `PackLabV2_16`), reached through
//! `c/shim_pack.c` (`ref_Pack*`). Unit: pack16-4ch-6ch-lab.
//!
//! Every case compares the return offset and the whole output buffer, byte for byte. The buffer is pre-filled
//! with random bytes, so untouched bytes (the skipped alpha byte of `PackALabV2_8`) and stray writes show up.
//! Each function is also checked exhaustively: every one of the 65536 values of every lane goes through once.
use lcms_core::context::Context;
use lcms_core::format::{PixelFormat, TransformInfo};
use lcms_core::pack::pack16_fixed::*;
use lcms_core::types::MAX_CHANNELS;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

type RustPack = fn(&TransformInfo, &[u16; MAX_CHANNELS], &mut [u8], usize, u32) -> usize;
type CPack = unsafe extern "C" fn(u32, *const u16, *mut u8, u32) -> u32;

extern "C" {
    fn ref_Pack6Bytes(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack6BytesSwap(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack6Words(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack6WordsSwap(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack4Bytes(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack4BytesReverse(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack4BytesSwapFirst(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack4BytesSwap(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack4BytesSwapSwapFirst(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack4Words(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack4WordsReverse(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack4WordsSwap(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack4WordsBigEndian(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_PackLabV2_8(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_PackALabV2_8(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_PackLabV2_16(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
}

/// Buffer length: the largest store is 12 bytes, and the position is 3 (so the C reference never writes
/// outside `init`).
const BUF: usize = 64;
const POS: usize = 3;

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}

/// Runs the Rust packer and the C packer on the same input and prefilled buffer, then compares the return
/// offset and the whole buffer.
fn run(rs: RustPack, cf: CPack, w: &[u16; MAX_CHANNELS], init: &[u8]) {
    let ctx = Context::new();
    let pf = PixelFormat(0);
    let info = TransformInfo { in_fmt: pf, out_fmt: pf, ctx: &ctx, flags: 0 };

    let mut rb = init.to_vec();
    let rr = rs(&info, w, &mut rb, POS, 0);

    let mut cb = init.to_vec();
    // SAFETY: `cb` has BUF bytes and POS + 12 <= BUF, which bounds every store the C packer makes; `w` is a
    // 16-entry array, which is what the shim copies.
    let cr = unsafe { cf(0, w.as_ptr(), cb.as_mut_ptr().add(POS), 0) } as usize + POS;

    assert_eq!(rr, cr, "return offset");
    assert_bits_eq!(rb, cb);
}

/// 16-bit values that stress the rounding in FROM_16_TO_8 and FomLabV4ToLabV2: the boundaries, multiples of
/// 257 and their neighbours, and arbitrary values.
fn word() -> impl Strategy<Value = u16> {
    prop_oneof![
        any::<u16>(),
        Just(0u16),
        Just(0xffffu16),
        Just(0x8000u16),
        Just(0x7f7fu16),
        Just(0xff00u16),
        (0u16..=255, 0u16..3).prop_map(|(k, d)| (k * 257).wrapping_add(d).wrapping_sub(1)),
    ]
}

fn words() -> impl Strategy<Value = [u16; MAX_CHANNELS]> {
    proptest::array::uniform16(word())
}

fn init_bytes() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(any::<u8>(), BUF)
}

macro_rules! prop {
    ($name:ident, $rs:expr, $cf:expr) => {
        proptest! {
            #![proptest_config(cfg())]
            #[test]
            fn $name(w in words(), init in init_bytes()) {
                run($rs, $cf, &w, &init);
            }
        }
    };
}

prop!(prop_pack6_bytes, pack6_bytes, ref_Pack6Bytes);
prop!(prop_pack6_bytes_swap, pack6_bytes_swap, ref_Pack6BytesSwap);
prop!(prop_pack6_words, pack6_words, ref_Pack6Words);
prop!(prop_pack6_words_swap, pack6_words_swap, ref_Pack6WordsSwap);
prop!(prop_pack4_bytes, pack4_bytes, ref_Pack4Bytes);
prop!(prop_pack4_bytes_reverse, pack4_bytes_reverse, ref_Pack4BytesReverse);
prop!(prop_pack4_bytes_swap_first, pack4_bytes_swap_first, ref_Pack4BytesSwapFirst);
prop!(prop_pack4_bytes_swap, pack4_bytes_swap, ref_Pack4BytesSwap);
prop!(prop_pack4_bytes_swap_swap_first, pack4_bytes_swap_swap_first, ref_Pack4BytesSwapSwapFirst);
prop!(prop_pack4_words, pack4_words, ref_Pack4Words);
prop!(prop_pack4_words_reverse, pack4_words_reverse, ref_Pack4WordsReverse);
prop!(prop_pack4_words_swap, pack4_words_swap, ref_Pack4WordsSwap);
prop!(prop_pack4_words_big_endian, pack4_words_big_endian, ref_Pack4WordsBigEndian);
prop!(prop_pack_lab_v2_8, pack_lab_v2_8, ref_PackLabV2_8);
prop!(prop_pack_alab_v2_8, pack_alab_v2_8, ref_PackALabV2_8);
prop!(prop_pack_lab_v2_16, pack_lab_v2_16, ref_PackLabV2_16);

/// Exhaustive over the 16-bit domain of every lane, for all sixteen functions in one table. For every value
/// `v` of 0..=65535, lane `k` gets `v * (2k + 1)` (mod 2^16). Each odd multiplier is a bijection on u16, so
/// every lane takes every value exactly once. Rust and C outputs are collected and compared as one stream.
#[test]
fn exhaustive_every_lane_every_value() {
    let table: [(&str, RustPack, CPack); 16] = [
        ("pack6_bytes", pack6_bytes, ref_Pack6Bytes),
        ("pack6_bytes_swap", pack6_bytes_swap, ref_Pack6BytesSwap),
        ("pack6_words", pack6_words, ref_Pack6Words),
        ("pack6_words_swap", pack6_words_swap, ref_Pack6WordsSwap),
        ("pack4_bytes", pack4_bytes, ref_Pack4Bytes),
        ("pack4_bytes_reverse", pack4_bytes_reverse, ref_Pack4BytesReverse),
        ("pack4_bytes_swap_first", pack4_bytes_swap_first, ref_Pack4BytesSwapFirst),
        ("pack4_bytes_swap", pack4_bytes_swap, ref_Pack4BytesSwap),
        ("pack4_bytes_swap_swap_first", pack4_bytes_swap_swap_first, ref_Pack4BytesSwapSwapFirst),
        ("pack4_words", pack4_words, ref_Pack4Words),
        ("pack4_words_reverse", pack4_words_reverse, ref_Pack4WordsReverse),
        ("pack4_words_swap", pack4_words_swap, ref_Pack4WordsSwap),
        ("pack4_words_big_endian", pack4_words_big_endian, ref_Pack4WordsBigEndian),
        ("pack_lab_v2_8", pack_lab_v2_8, ref_PackLabV2_8),
        ("pack_alab_v2_8", pack_alab_v2_8, ref_PackALabV2_8),
        ("pack_lab_v2_16", pack_lab_v2_16, ref_PackLabV2_16),
    ];
    let ctx = Context::new();
    let info = TransformInfo { in_fmt: PixelFormat(0), out_fmt: PixelFormat(0), ctx: &ctx, flags: 0 };
    let init = [0xa5u8; 16];
    for (name, rs, cf) in table {
        let mut rust_out: Vec<u8> = Vec::with_capacity(65536 * 12);
        let mut c_out: Vec<u8> = Vec::with_capacity(65536 * 12);
        let mut rust_pos: Vec<usize> = Vec::with_capacity(65536);
        let mut c_pos: Vec<usize> = Vec::with_capacity(65536);
        for v in 0..=u16::MAX {
            let w: [u16; MAX_CHANNELS] = core::array::from_fn(|k| v.wrapping_mul((2 * k + 1) as u16));
            let mut rb = init;
            rust_pos.push(rs(&info, &w, &mut rb, 0, 0));
            rust_out.extend_from_slice(&rb);
            let mut cb = init;
            // SAFETY: `cb` has 16 bytes and every store of these packers is at most 12 bytes at position 0.
            c_pos.push(unsafe { cf(0, w.as_ptr(), cb.as_mut_ptr(), 0) } as usize);
            c_out.extend_from_slice(&cb);
        }
        assert_eq!(rust_pos, c_pos, "{name}: return offsets");
        assert_bits_eq!(rust_out, c_out);
    }
}

/// `pack_alab_v2_8` must leave the leading (alpha) byte at `pos` untouched, as C does. Checked on a sweep of
/// 16-bit values with a non-zero sentinel. The C side is compared by the proptest above.
#[test]
fn alab_leaves_leading_byte_untouched() {
    let ctx = Context::new();
    let info = TransformInfo { in_fmt: PixelFormat(0), out_fmt: PixelFormat(0), ctx: &ctx, flags: 0 };
    for v in (0..=u16::MAX).step_by(257) {
        let w = [v, v, v, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut buf = [0x5au8; 8];
        let end = pack_alab_v2_8(&info, &w, &mut buf, 1, 0);
        assert_eq!(end, 5);
        assert_eq!(buf[1], 0x5a);
    }
}
