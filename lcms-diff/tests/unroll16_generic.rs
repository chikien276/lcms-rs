//! Differential tests: `lcms_core::pack::unroll16_generic` vs the C unrollers of cmspack.c (via
//! `ref_unroll16_generic` in c/shim_pack.c). Unit: unroll16-generic. Proptest (1e5 cases per function) over
//! format words and random buffers. Word premul with Extra == 0 is excluded: C reads out of the pixel there
//! (DIVERGENCE(unroll16-generic)).
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::pack::unroll16_generic::*;
use lcms_core::types::MAX_CHANNELS;
use lcms_diff as _;
use proptest::prelude::*;

extern "C" {
    fn ref_unroll16_generic(which: u32, fmt: u32, w: *mut u16, accum: *mut u8, stride: u32) -> i64;
}

type F = fn(&TransformInfo, &mut [u16; MAX_CHANNELS], &[u8], usize, u32) -> usize;

fn fmt_word(bytes: u32, n: u32, extra: u32, flags: u32) -> u32 {
    // flags bits: 0 planar(ignored), 1 doswap, 2 swapfirst, 3 flavor, 4 endian16, 5 premul
    bytes_sh(bytes)
        | channels_sh(n)
        | extra_sh(extra)
        | doswap_sh((flags >> 1) & 1)
        | swapfirst_sh((flags >> 2) & 1)
        | flavor_sh((flags >> 3) & 1)
        | endian16_sh((flags >> 4) & 1)
        | premul_sh((flags >> 5) & 1)
        | colorspace_sh(PT_ANY)
}

fn check(which: u32, f: F, bytes: u32, n: u32, extra: u32, flags: u32, stride: u32, data: Vec<u8>) {
    let fmt = fmt_word(bytes, n, extra, flags);
    let mut buf = data;
    let ctx = Context::new();
    let info = TransformInfo { in_fmt: PixelFormat(fmt), out_fmt: PixelFormat(fmt), ctx: &ctx, flags: 0 };
    let mut wr = [0x5a5au16; MAX_CHANNELS];
    let mut wc = [0x5a5au16; MAX_CHANNELS];
    let rr = f(&info, &mut wr, &buf, 0, stride);
    let rc = unsafe { ref_unroll16_generic(which, fmt, wc.as_mut_ptr(), buf.as_mut_ptr(), stride) };
    assert_eq!(rr as i64, rc, "advance, fmt {fmt:#x} stride {stride}");
    assert_eq!(wr, wc, "values, fmt {fmt:#x} stride {stride}");
}

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}

macro_rules! diff_test {
    ($name:ident, $which:expr, $f:expr, $bytes:expr, $planar:expr, $words_premul:expr) => {
        proptest! {
            #![proptest_config(cfg())]
            #[test]
            fn $name(n in 1u32..=15, extra in 0u32..=7, flags in 0u32..64,
                     stride in 1u32..40, data in proptest::collection::vec(any::<u8>(), 1500)) {
                let stride = if $bytes == 2 { stride & !1 | 2 } else { stride };
                let _ = $planar;
                if $words_premul && extra == 0 && (((flags >> 1) ^ (flags >> 2)) & 1) == 0 { return Ok(()); }
                check($which, $f, $bytes, n, extra, flags, stride, data);
            }
        }
    };
}

diff_test!(chunky_bytes, 0, unroll_chunky_bytes, 1, false, false);
diff_test!(planar_bytes, 1, unroll_planar_bytes, 1, true, false);
diff_test!(any_words, 2, unroll_any_words, 2, false, false);
diff_test!(any_words_premul, 3, unroll_any_words_premul, 2, false, true);
diff_test!(planar_words, 4, unroll_planar_words, 2, true, false);
diff_test!(planar_words_premul, 5, unroll_planar_words_premul, 2, true, true);
