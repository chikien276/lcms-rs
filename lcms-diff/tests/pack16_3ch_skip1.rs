//! Differential tests: 3-channel padded packers of `lcms_core::pack::pack16_3ch_skip1` vs cmspack.c
//! (`Pack3BytesAndSkip1*`, `Pack3WordsAndSkip1*`, via `c/shim_pack.c`). Unit: pack16-3ch-skip1.
//! Bit-exact on the return offset and on the whole output buffer, which is pre-filled with bytes so that the
//! untouched padding bytes are checked too.
//!
//! Exhaustive: each function over all 65536 values of one channel (the others are bijections of that value).
//! Random: proptest, 100k cases per function, over all 16 channel slots, with edge values and random stride.
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::pack::pack16_3ch_skip1::*;
use lcms_core::types::MAX_CHANNELS;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

type RustPack = fn(&TransformInfo, &[u16; MAX_CHANNELS], &mut [u8], usize, u32) -> usize;
type CPack = unsafe extern "C" fn(u32, *const u16, *mut u8, u32) -> u32;

extern "C" {
    fn ref_Pack3BytesAndSkip1(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3BytesAndSkip1Optimized(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3BytesAndSkip1SwapFirst(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3BytesAndSkip1SwapFirstOptimized(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3BytesAndSkip1Swap(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3BytesAndSkip1SwapOptimized(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3BytesAndSkip1SwapSwapFirst(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3BytesAndSkip1SwapSwapFirstOptimized(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3WordsAndSkip1(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3WordsAndSkip1Swap(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3WordsAndSkip1SwapFirst(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_Pack3WordsAndSkip1SwapSwapFirst(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
}

const POS: usize = 3;
const BUF: usize = 64;

/// Runs one Rust packer and its C twin on the same input and compares the offset and the whole buffer.
fn run(rs: RustPack, cf: CPack, w: &[u16; MAX_CHANNELS], init: &[u8], stride: u32) {
    let ctx = Context::new();
    let fmt = TYPE_RGBA_8;
    let info = TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx: &ctx, flags: 0 };
    let mut rb = init.to_vec();
    let rr = rs(&info, w, &mut rb, POS, stride);
    let mut cb = init.to_vec();
    let cr = unsafe { cf(fmt.0, w.as_ptr(), cb.as_mut_ptr().add(POS), stride) } as usize + POS;
    assert_eq!(rr, cr, "return offset");
    assert_bits_eq!(rb, cb);
}

fn fill_pattern() -> Vec<u8> {
    (0..BUF).map(|i| (i * 37 + 11) as u8).collect()
}

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}

fn edge_or_any() -> impl Strategy<Value = u16> {
    prop_oneof![
        any::<u16>(),
        Just(0u16),
        Just(0xffffu16),
        Just(0x8000u16),
        Just(0x8080u16),
        Just(0x0101u16),
        Just(0x7f7fu16),
        Just(0x00ffu16),
        Just(0xff00u16),
    ]
}

/// Generates the exhaustive and the random test for one (Rust, C) pair.
macro_rules! case {
    ($exh:ident, $prop:ident, $rs:ident, $cf:ident) => {
        /// Exhaustive over channel 0. Channels 1 and 2 are bijections of the same value, so every value of each
        /// channel is seen.
        #[test]
        fn $exh() {
            let init = fill_pattern();
            for v in 0..=0xffffu16 {
                let mut w = [0u16; MAX_CHANNELS];
                w[0] = v;
                w[1] = v.rotate_left(5) ^ 0x5a5a;
                w[2] = !v;
                for stride in [2u32, 7] {
                    run($rs as RustPack, $cf as CPack, &w, &init, stride);
                }
            }
        }

        proptest! {
            #![proptest_config(cfg())]
            #[test]
            fn $prop(
                wv in proptest::collection::vec(edge_or_any(), MAX_CHANNELS),
                init in proptest::collection::vec(any::<u8>(), BUF),
                stride in 0u32..=12,
            ) {
                let mut w = [0u16; MAX_CHANNELS];
                w.copy_from_slice(&wv);
                run($rs as RustPack, $cf as CPack, &w, &init, stride);
            }
        }
    };
}

case!(
    pack3_bytes_and_skip1_exhaustive,
    pack3_bytes_and_skip1_prop,
    pack3_bytes_and_skip1,
    ref_Pack3BytesAndSkip1
);
case!(
    pack3_bytes_and_skip1_optimized_exhaustive,
    pack3_bytes_and_skip1_optimized_prop,
    pack3_bytes_and_skip1_optimized,
    ref_Pack3BytesAndSkip1Optimized
);
case!(
    pack3_bytes_and_skip1_swap_first_exhaustive,
    pack3_bytes_and_skip1_swap_first_prop,
    pack3_bytes_and_skip1_swap_first,
    ref_Pack3BytesAndSkip1SwapFirst
);
case!(
    pack3_bytes_and_skip1_swap_first_optimized_exhaustive,
    pack3_bytes_and_skip1_swap_first_optimized_prop,
    pack3_bytes_and_skip1_swap_first_optimized,
    ref_Pack3BytesAndSkip1SwapFirstOptimized
);
case!(
    pack3_bytes_and_skip1_swap_exhaustive,
    pack3_bytes_and_skip1_swap_prop,
    pack3_bytes_and_skip1_swap,
    ref_Pack3BytesAndSkip1Swap
);
case!(
    pack3_bytes_and_skip1_swap_optimized_exhaustive,
    pack3_bytes_and_skip1_swap_optimized_prop,
    pack3_bytes_and_skip1_swap_optimized,
    ref_Pack3BytesAndSkip1SwapOptimized
);
case!(
    pack3_bytes_and_skip1_swap_swap_first_exhaustive,
    pack3_bytes_and_skip1_swap_swap_first_prop,
    pack3_bytes_and_skip1_swap_swap_first,
    ref_Pack3BytesAndSkip1SwapSwapFirst
);
case!(
    pack3_bytes_and_skip1_swap_swap_first_optimized_exhaustive,
    pack3_bytes_and_skip1_swap_swap_first_optimized_prop,
    pack3_bytes_and_skip1_swap_swap_first_optimized,
    ref_Pack3BytesAndSkip1SwapSwapFirstOptimized
);
case!(
    pack3_words_and_skip1_exhaustive,
    pack3_words_and_skip1_prop,
    pack3_words_and_skip1,
    ref_Pack3WordsAndSkip1
);
case!(
    pack3_words_and_skip1_swap_exhaustive,
    pack3_words_and_skip1_swap_prop,
    pack3_words_and_skip1_swap,
    ref_Pack3WordsAndSkip1Swap
);
case!(
    pack3_words_and_skip1_swap_first_exhaustive,
    pack3_words_and_skip1_swap_first_prop,
    pack3_words_and_skip1_swap_first,
    ref_Pack3WordsAndSkip1SwapFirst
);
case!(
    pack3_words_and_skip1_swap_swap_first_exhaustive,
    pack3_words_and_skip1_swap_swap_first_prop,
    pack3_words_and_skip1_swap_swap_first,
    ref_Pack3WordsAndSkip1SwapSwapFirst
);
