//! Differential tests: `lcms_core::pack::half` vs cmspack.c `UnrollHalfTo16`, `UnrollHalfToFloat`,
//! `PackHalfFrom16`, `PackHalfFromFloat` (via c/shim_pack.c). Unit: pack-half. Bit-exact.
use lcms_core::context::Context;
use lcms_core::format::{PixelFormat, TransformInfo};
use lcms_core::pack::half::*;
use lcms_core::types::MAX_CHANNELS;
use lcms_diff as _;
use proptest::prelude::*;

extern "C" {
    fn ref_UnrollHalfTo16(f: u32, w: *mut u16, a: *mut u8, s: u32) -> i32;
    fn ref_UnrollHalfToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_PackHalfFrom16(f: u32, w: *mut u16, o: *mut u8, s: u32) -> i32;
    fn ref_PackHalfFromFloat(f: u32, w: *mut f32, o: *mut u8, s: u32) -> i32;
}

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}

#[allow(clippy::too_many_arguments)]
fn fmt_word(cs: u32, nchan: u32, extra: u32, planar: bool, swap: bool, swapfirst: bool, flavor: bool) -> u32 {
    1 << 22
        | cs << 16
        | (swapfirst as u32) << 14
        | (flavor as u32) << 13
        | (planar as u32) << 12
        | (swap as u32) << 10
        | extra << 7
        | nchan << 3
        | 2
}

fn mk(fmt: u32) -> (Context, PixelFormat) {
    (Context::new(), PixelFormat(fmt))
}

fn chk_unroll16(fmt: u32, buf: &[u8], stride: u32) {
    let (ctx, pf) = mk(fmt);
    let info = TransformInfo { in_fmt: pf, out_fmt: pf, ctx: &ctx, flags: 0 };
    let mut wr = [0xBEEFu16; MAX_CHANNELS];
    let mut wc = wr;
    let nr = unroll_half_to16(&info, &mut wr, buf, 0, stride);
    let mut cb = buf.to_vec();
    let nc = unsafe { ref_UnrollHalfTo16(fmt, wc.as_mut_ptr(), cb.as_mut_ptr(), stride) };
    assert_eq!(nr as i32, nc, "pos fmt {fmt:#x}");
    assert_eq!(wr, wc, "fmt {fmt:#x}");
}

fn chk_unroll_f(fmt: u32, buf: &[u8], stride: u32) {
    let (ctx, pf) = mk(fmt);
    let info = TransformInfo { in_fmt: pf, out_fmt: pf, ctx: &ctx, flags: 0 };
    let mut wr = [f32::from_bits(0x7fc0_dead); MAX_CHANNELS];
    let mut wc = wr;
    let nr = unroll_half_to_float(&info, &mut wr, buf, 0, stride);
    let mut cb = buf.to_vec();
    let nc = unsafe { ref_UnrollHalfToFloat(fmt, wc.as_mut_ptr(), cb.as_mut_ptr(), stride) };
    assert_eq!(nr as i32, nc, "pos fmt {fmt:#x}");
    for i in 0..MAX_CHANNELS {
        assert_eq!(wr[i].to_bits(), wc[i].to_bits(), "ch {i} fmt {fmt:#x}");
    }
}

fn chk_pack16(fmt: u32, w: &[u16; MAX_CHANNELS], init: &[u8], stride: u32) {
    let (ctx, pf) = mk(fmt);
    let info = TransformInfo { in_fmt: pf, out_fmt: pf, ctx: &ctx, flags: 0 };
    let mut rb = init.to_vec();
    let nr = pack_half_from16(&info, w, &mut rb, 0, stride);
    let mut cb = init.to_vec();
    let mut wc = *w;
    let nc = unsafe { ref_PackHalfFrom16(fmt, wc.as_mut_ptr(), cb.as_mut_ptr(), stride) };
    assert_eq!(nr as i32, nc, "pos fmt {fmt:#x}");
    assert_eq!(rb, cb, "fmt {fmt:#x}");
}

fn chk_packf(fmt: u32, w: &[f32; MAX_CHANNELS], init: &[u8], stride: u32) {
    let (ctx, pf) = mk(fmt);
    let info = TransformInfo { in_fmt: pf, out_fmt: pf, ctx: &ctx, flags: 0 };
    let mut rb = init.to_vec();
    let nr = pack_half_from_float(&info, w, &mut rb, 0, stride);
    let mut cb = init.to_vec();
    let mut wc = *w;
    let nc = unsafe { ref_PackHalfFromFloat(fmt, wc.as_mut_ptr(), cb.as_mut_ptr(), stride) };
    assert_eq!(nr as i32, nc, "pos fmt {fmt:#x}");
    assert_eq!(rb, cb, "fmt {fmt:#x}");
}

const CSS: [u32; 4] = [3 /*RGB*/, 6 /*CMYK->4 ink*/, 1 /*gray*/, 0 /*any*/];

/// Exhaustive over all 65536 half patterns, 1 channel, all flag combinations, ink and non-ink.
#[test]
fn exhaustive_unroll_single_channel() {
    for flags in 0u32..16 {
        let (pl, sw, sf, fl) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0, flags & 8 != 0);
        for cs in [1u32, 6] {
            let fmt = fmt_word(cs, 1, 0, pl, sw, sf, fl);
            for h in 0..=0xFFFFu32 {
                let b = (h as u16).to_ne_bytes();
                let mut buf = [0u8; 8];
                buf[..2].copy_from_slice(&b);
                chk_unroll16(fmt, &buf, 2);
                chk_unroll_f(fmt, &buf, 2);
            }
        }
    }
}

/// Exhaustive over all 65536 u16 values through PackHalfFrom16.
#[test]
fn exhaustive_pack16_single_channel() {
    let init = [0x5Au8; 16];
    for flags in 0u32..16 {
        let (pl, sw, sf, fl) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0, flags & 8 != 0);
        for cs in [1u32, 6] {
            let fmt = fmt_word(cs, 1, 0, pl, sw, sf, fl);
            for x in 0..=0xFFFFu32 {
                let mut w = [0u16; MAX_CHANNELS];
                w[0] = x as u16;
                chk_pack16(fmt, &w, &init, 2);
            }
        }
    }
}

/// Every f32 bit pattern class: strided sweep over the whole 2^32 space (every 99991st) plus edge values.
#[test]
fn sweep_packf_single_channel() {
    let init = [0x5Au8; 16];
    let mut edges: Vec<f32> = vec![
        0.0,
        -0.0,
        1.0,
        65504.0,
        65519.0,
        65520.0,
        65536.0,
        1e-8,
        6.1e-5,
        5.96e-8,
        100.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        0.01 * 65535.0,
    ];
    let mut x: u32 = 0;
    while x < u32::MAX - 99_991 {
        edges.push(f32::from_bits(x));
        x += 99_991;
    }
    for flags in [0u32, 2, 4, 8, 15] {
        let (pl, sw, sf, fl) = (flags & 1 != 0, flags & 2 != 0, flags & 4 != 0, flags & 8 != 0);
        for cs in [1u32, 6] {
            let fmt = fmt_word(cs, 1, 0, pl, sw, sf, fl);
            for &e in &edges {
                if e.is_nan() {
                    continue;
                }
                let mut w = [0f32; MAX_CHANNELS];
                w[0] = e;
                chk_packf(fmt, &w, &init, 2);
            }
        }
    }
}

fn f32_val() -> impl Strategy<Value = f32> {
    prop_oneof![
        6 => -2.0f32..2.0f32,
        2 => -300.0f32..300.0f32,
        1 => prop::sample::select(vec![0.0f32, -0.0, 1.0, 100.0, 65504.0, 65520.0, f32::INFINITY, 1e-8]),
        1 => any::<u32>().prop_map(f32::from_bits).prop_filter("not nan", |v| !v.is_nan()),
    ]
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn unrolls(cs in prop::sample::select(CSS.to_vec()), n in 1u32..=15, e in 0u32..4, fl in any::<[bool;4]>(),
               buf in prop::collection::vec(any::<u8>(), 4096), stride in 0u32..64) {
        let fmt = fmt_word(cs, n, e, fl[0], fl[1], fl[2], fl[3]);
        chk_unroll16(fmt, &buf, stride);
        chk_unroll_f(fmt, &buf, stride);
    }

    #[test]
    fn packs(cs in prop::sample::select(CSS.to_vec()), n in 1u32..=15, e in 0u32..4, fl in any::<[bool;4]>(),
             w in prop::collection::vec(any::<u16>(), MAX_CHANNELS),
             f in prop::collection::vec(f32_val(), MAX_CHANNELS),
             init in prop::collection::vec(any::<u8>(), 4096), stride in 0u32..64) {
        let fmt = fmt_word(cs, n, e, fl[0], fl[1], fl[2], fl[3]);
        let mut wa = [0u16; MAX_CHANNELS]; wa.copy_from_slice(&w);
        let mut fa = [0f32; MAX_CHANNELS]; fa.copy_from_slice(&f);
        chk_pack16(fmt, &wa, &init, stride);
        chk_packf(fmt, &fa, &init, stride);
    }
}
