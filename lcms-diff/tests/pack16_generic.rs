//! Differential tests: generic packers of `lcms_core::pack::pack16_generic` vs cmspack.c
//! (`PackChunkyBytes`, `PackChunkyWords`, `PackPlanarBytes`, `PackPlanarWords`, via `c/shim_pack.c`).
//! Unit: pack16-generic. Bit-exact on both the return offset and the whole output buffer; the buffer is
//! pre-filled with random bytes so the alpha read-back for premultiply is exercised.
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::pack::pack16_generic::*;
use lcms_core::types::MAX_CHANNELS;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

type RustPack = fn(&TransformInfo, &[u16; MAX_CHANNELS], &mut [u8], usize, u32) -> usize;
type CPack = unsafe extern "C" fn(u32, *const u16, *mut u8, u32) -> u32;

extern "C" {
    fn ref_PackChunkyBytes(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_PackChunkyWords(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_PackPlanarBytes(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
    fn ref_PackPlanarWords(f: u32, w: *const u16, o: *mut u8, s: u32) -> u32;
}

const POS: usize = 3;
const BUF: usize = 256;

fn run(rs: RustPack, cf: CPack, fmt: u32, w: &[u16; MAX_CHANNELS], init: &[u8], stride: u32) {
    let ctx = Context::new();
    let pf = PixelFormat(fmt);
    let info = TransformInfo { in_fmt: pf, out_fmt: pf, ctx: &ctx, flags: 0 };
    let mut rb = init.to_vec();
    let rr = rs(&info, w, &mut rb, POS, stride);
    let mut cb = init.to_vec();
    let cr = unsafe { cf(fmt, w.as_ptr(), cb.as_mut_ptr().add(POS), stride) } as usize + POS;
    assert_eq!(rr, cr, "return offset, fmt {fmt:#x}");
    assert_bits_eq!(rb, cb);
}

fn fmt_word(
    nchan: u32,
    extra: u32,
    bytes: u32,
    planar: bool,
    doswap: bool,
    swapfirst: bool,
    flavor: bool,
    endian: bool,
    premul: bool,
) -> u32 {
    colorspace_sh(PT_RGB)
        | channels_sh(nchan)
        | extra_sh(extra)
        | bytes_sh(bytes)
        | planar_sh(planar as u32)
        | doswap_sh(doswap as u32)
        | swapfirst_sh(swapfirst as u32)
        | flavor_sh(flavor as u32)
        | endian16_sh(endian as u32)
        | premul_sh(premul as u32)
}

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}

fn inputs() -> impl Strategy<Value = (u32, u32, [bool; 5], bool, Vec<u16>, Vec<u8>, u32)> {
    (
        1u32..=8,
        0u32..=3,
        [any::<bool>(); 5],
        any::<bool>(),
        proptest::collection::vec(
            prop_oneof![any::<u16>(), Just(0u16), Just(0xffffu16), Just(0x8000u16)],
            MAX_CHANNELS,
        ),
        proptest::collection::vec(any::<u8>(), BUF),
        2u32..=12,
    )
}

macro_rules! prop {
    ($name:ident, $rs:expr, $cf:expr, $bytes:expr, $planar:expr) => {
        proptest! {
            #![proptest_config(cfg())]
            #[test]
            fn $name((n, e, fl, _x, wv, init, stride) in inputs()) {
                let mut w = [0u16; MAX_CHANNELS];
                w.copy_from_slice(&wv);
                let fmt = fmt_word(n, e, $bytes, $planar, fl[0], fl[1], fl[2], fl[3], fl[4]);
                run($rs, $cf, fmt, &w, &init, stride);
            }
        }
    };
}

prop!(chunky_bytes, pack_chunky_bytes, ref_PackChunkyBytes, 1, false);
prop!(chunky_words, pack_chunky_words, ref_PackChunkyWords, 2, false);
prop!(planar_bytes, pack_planar_bytes, ref_PackPlanarBytes, 1, true);
prop!(planar_words, pack_planar_words, ref_PackPlanarWords, 2, true);

/// Exhaustive over the flag combinations (nchan 1..=5, extra 0..=2) with fixed patterns.
#[test]
fn flag_matrix() {
    let mut w = [0u16; MAX_CHANNELS];
    for (i, x) in w.iter_mut().enumerate() {
        *x = (i as u16).wrapping_mul(0x1357).wrapping_add(0x0abc);
    }
    let init: Vec<u8> = (0..BUF).map(|i| (i * 37 + 11) as u8).collect();
    for n in 1..=5 {
        for e in 0..=2 {
            for bits in 0..32u32 {
                let b = |k: u32| (bits >> k) & 1 == 1;
                for stride in [2u32, 7] {
                    for (rs, cf, bytes, planar) in [
                        (pack_chunky_bytes as RustPack, ref_PackChunkyBytes as CPack, 1, false),
                        (pack_chunky_words, ref_PackChunkyWords, 2, false),
                        (pack_planar_bytes, ref_PackPlanarBytes, 1, true),
                        (pack_planar_words, ref_PackPlanarWords, 2, true),
                    ] {
                        run(
                            rs,
                            cf,
                            fmt_word(n, e, bytes, planar, b(0), b(1), b(2), b(3), b(4)),
                            &w,
                            &init,
                            stride,
                        );
                    }
                }
            }
        }
    }
}
