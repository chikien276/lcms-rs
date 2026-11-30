//! Differential tests: `lcms_core::pack::from_float` vs cmspack.c `Pack{Bytes,Words,Floats,Doubles}FromFloat`
//! (via c/shim_pack.c). Unit: pack-from-float-generic. Bit-exact on return offset and whole buffer.
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::pack::from_float::*;
use lcms_core::types::MAX_CHANNELS;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

type RustPack = fn(&TransformInfo, &[f32; MAX_CHANNELS], &mut [u8], usize, u32) -> usize;
type CPack = unsafe extern "C" fn(u32, *const f32, *mut u8, u32) -> u32;

extern "C" {
    fn ref_PackBytesFromFloat(f: u32, w: *const f32, o: *mut u8, s: u32) -> u32;
    fn ref_PackWordsFromFloat(f: u32, w: *const f32, o: *mut u8, s: u32) -> u32;
    fn ref_PackFloatsFromFloat(f: u32, w: *const f32, o: *mut u8, s: u32) -> u32;
    fn ref_PackDoublesFromFloat(f: u32, w: *const f32, o: *mut u8, s: u32) -> u32;
}

const POS: usize = 3;
const BUF: usize = 2048;

fn run(rs: RustPack, cf: CPack, fmt: u32, w: &[f32; MAX_CHANNELS], init: &[u8], stride: u32) {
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

#[allow(clippy::too_many_arguments)]
fn fmt_word(
    cs: u32,
    nchan: u32,
    extra: u32,
    bytes: u32,
    planar: bool,
    doswap: bool,
    swapfirst: bool,
    flavor: bool,
) -> u32 {
    colorspace_sh(cs)
        | channels_sh(nchan)
        | extra_sh(extra)
        | bytes_sh(bytes)
        | planar_sh(planar as u32)
        | doswap_sh(doswap as u32)
        | swapfirst_sh(swapfirst as u32)
        | flavor_sh(flavor as u32)
}

fn f32_val() -> impl Strategy<Value = f32> {
    let e = 65535.0f32.recip();
    prop_oneof![
        8 => -0.5f32..1.5f32,
        2 => any::<f32>().prop_filter("finite", |x| x.is_finite()),
        1 => prop::sample::select(vec![
            0.0f32, -0.0, 1.0, 0.5, 100.0, 1e30, -1e30, f32::INFINITY, f32::NEG_INFINITY, e, f32::from_bits(e.to_bits() + 1),
            f32::from_bits(e.to_bits() - 1), 0.5 * e, 1.5 * e, 2.5 * e, 0.5 + e,
        ]),
    ]
}

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}

macro_rules! prop {
    ($name:ident, $rs:expr, $cf:expr, $bytes:expr, $planar:expr) => {
        proptest! {
            #![proptest_config(cfg())]
            #[test]
            fn $name(
                n in 1u32..=8, e in 0u32..=3, fl in [any::<bool>(); 3], ink in any::<bool>(),
                wv in proptest::collection::vec(f32_val(), MAX_CHANNELS),
                init in proptest::collection::vec(any::<u8>(), BUF),
                stride in 0u32..=64,
            ) {
                let mut w = [0f32; MAX_CHANNELS];
                w.copy_from_slice(&wv);
                let cs = if ink { PT_CMYK } else { PT_RGB };
                let fmt = fmt_word(cs, n, e, $bytes, $planar, fl[0], fl[1], fl[2]);
                run($rs, $cf, fmt, &w, &init, stride);
            }
        }
    };
}

prop!(bytes_chunky, pack_bytes_from_float, ref_PackBytesFromFloat, 1, false);
prop!(bytes_planar, pack_bytes_from_float, ref_PackBytesFromFloat, 1, true);
prop!(words_chunky, pack_words_from_float, ref_PackWordsFromFloat, 2, false);
prop!(words_planar, pack_words_from_float, ref_PackWordsFromFloat, 2, true);
prop!(floats_chunky, pack_floats_from_float, ref_PackFloatsFromFloat, 4, false);
prop!(floats_planar, pack_floats_from_float, ref_PackFloatsFromFloat, 4, true);
prop!(doubles_chunky, pack_doubles_from_float, ref_PackDoublesFromFloat, 0, false);
prop!(doubles_planar, pack_doubles_from_float, ref_PackDoublesFromFloat, 0, true);

/// Exhaustive saturation check: every f32 k/65535 neighbourhood for 16-bit output, single channel.
#[test]
fn words_sweep() {
    let fmt = fmt_word(PT_GRAY, 1, 0, 2, false, false, false, false);
    let init = vec![0u8; 16];
    for k in 0..=65535u32 {
        let base = k as f32 / 65535.0;
        for d in [-1i32, 0, 1] {
            let mut w = [0f32; MAX_CHANNELS];
            w[0] = f32::from_bits((base.to_bits() as i32 + d) as u32);
            run(pack_words_from_float, ref_PackWordsFromFloat, fmt, &w, &init, 0);
            run(pack_bytes_from_float, ref_PackBytesFromFloat, fmt & !7 | 1, &w, &init, 0);
        }
    }
}
