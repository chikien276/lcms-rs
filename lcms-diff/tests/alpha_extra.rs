//! Differential tests for unit alpha-quantize-extra: the float/half/double to 8/16-bit quantizers,
//! `_cmsQuickSaturateByte`, the extra-channel layout functions and `_cmsHandleExtraChannels`, against
//! `src/cmsalpha.c` through `c/shim_alpha.c`.
use lcms_core::alpha::convert::get_formatter_alpha;
use lcms_core::alpha::layout::{compute_component_increments, true_bytes_size};
use lcms_core::alpha::{handle_extra_channels, quick_saturate_byte};
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::sig::FLAGS_COPY_ALPHA;
use lcms_diff as _; // links the C reference

extern "C" {
    fn ref_alpha_convert(inf: u32, outf: u32, dst: *mut u8, src: *const u8) -> i32;
    fn ref_quick_saturate_byte(d: f64) -> u8;
    fn ref_true_bytes_size(fmt: u32) -> u32;
    fn ref_compute_increments(fmt: u32, plane: u32, start: *mut u32, inc: *mut u32) -> i32;
    fn ref_handle_extra(
        flags: u32,
        infmt: u32,
        outfmt: u32,
        inp: *const u8,
        out: *mut u8,
        ppl: u32,
        lines: u32,
        bli: u32,
        blo: u32,
        bpi: u32,
        bpo: u32,
    );
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn fmt(bytes: u32, float: u32, endian16: u32) -> PixelFormat {
    PixelFormat(
        colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(bytes) | float_sh(float) | endian16_sh(endian16),
    )
}
const HLF: (u32, u32, u32) = (2, 1, 0);
const FLT: (u32, u32, u32) = (4, 1, 0);
const DBL: (u32, u32, u32) = (0, 1, 0);

fn f(t: (u32, u32, u32)) -> PixelFormat {
    fmt(t.0, t.1, t.2)
}

/// Compares Rust and C for one source (up to 8 bytes) through one quantizer pair, whole 8-byte dst.
fn check(ctx: &Context, i: (u32, u32, u32), o: (u32, u32, u32), src: [u8; 8]) {
    let (inf, outf) = (f(i), f(o));
    let conv = get_formatter_alpha(ctx, inf, outf).unwrap();
    let mut r = [0xAAu8; 8];
    let mut c = [0xAAu8; 8];
    conv(&mut r, &src);
    assert_eq!(unsafe { ref_alpha_convert(inf.0, outf.0, c.as_mut_ptr(), src.as_ptr()) }, 1);
    assert_eq!(r, c, "in={i:?} out={o:?} src={src:02x?}");
}

const OUTS: [(u32, u32, u32); 3] = [(1, 0, 0), (2, 0, 0), (2, 0, 1)];

fn pad(b: &[u8]) -> [u8; 8] {
    let mut s = [0u8; 8];
    s[..b.len()].copy_from_slice(b);
    s
}

#[test]
fn half_to_int_all_65536() {
    let ctx = Context::new();
    for h in 0..=65535u16 {
        for o in OUTS {
            check(&ctx, HLF, o, pad(&h.to_ne_bytes()));
        }
    }
}

fn float_edges() -> Vec<f32> {
    let mut v = vec![
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.5,
        f32::MAX,
        f32::MIN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
        f32::from_bits(0x7F80_0001),
        f32::from_bits(0xFFC0_0001),
        f32::MIN_POSITIVE,
        f32::from_bits(1),
        1e-30,
        2.0,
        1e10,
        -1e10,
    ];
    // k/255 and k/65535 and the rounding boundaries, with neighbours.
    for k in 0..=255u32 {
        for d in [k as f32 / 255.0, (k as f32 + 0.5) / 255.0] {
            for dd in -2i32..=2 {
                v.push(f32::from_bits((d.to_bits() as i32 + dd) as u32));
            }
        }
    }
    for k in (0..=65535u32).step_by(7) {
        for d in [k as f32 / 65535.0, (k as f32 + 0.5) / 65535.0] {
            for dd in -2i32..=2 {
                v.push(f32::from_bits((d.to_bits() as i32 + dd) as u32));
            }
        }
    }
    v
}

#[test]
fn float_to_int_edges_and_random() {
    let ctx = Context::new();
    for x in float_edges() {
        for o in OUTS {
            check(&ctx, FLT, o, pad(&x.to_ne_bytes()));
        }
    }
    let mut r = Rng(0x1234_5678_9abc_def1);
    for _ in 0..1_000_000 {
        let bits = r.next() as u32;
        for o in OUTS {
            check(&ctx, FLT, o, pad(&bits.to_ne_bytes()));
        }
    }
    // Dense sweep of the useful range.
    for _ in 0..300_000 {
        let x = (r.next() >> 11) as f32 / (1u64 << 53) as f32 * 1.2 - 0.1;
        for o in OUTS {
            check(&ctx, FLT, o, pad(&x.to_ne_bytes()));
        }
    }
}

#[test]
fn double_to_int_edges_and_random() {
    let ctx = Context::new();
    let mut vals: Vec<f64> = vec![
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.5,
        f64::MAX,
        f64::MIN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NAN,
        f64::from_bits(0x7FF0_0000_0000_0001),
        f64::MIN_POSITIVE,
        f64::from_bits(1),
    ];
    for k in 0..=255u32 {
        for d in [k as f64 / 255.0, (k as f64 + 0.5) / 255.0] {
            for dd in -2i64..=2 {
                vals.push(f64::from_bits((d.to_bits() as i64 + dd) as u64));
            }
        }
    }
    for k in 0..=65535u32 {
        for d in [k as f64 / 65535.0, (k as f64 + 0.5) / 65535.0] {
            for dd in -2i64..=2 {
                vals.push(f64::from_bits((d.to_bits() as i64 + dd) as u64));
            }
        }
    }
    // Just below integers, to exercise the 2^-16 fast floor.
    for k in 1..=300u32 {
        for e in [1e-3, 1e-5, 1e-6, 1e-7, 1e-9, 1e-12] {
            vals.push((k as f64 - e) / 255.0);
            vals.push((k as f64 - e) / 65535.0);
        }
    }
    for x in vals {
        for o in OUTS {
            check(&ctx, DBL, o, x.to_ne_bytes());
        }
    }
    let mut r = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..1_000_000 {
        let bits = r.next();
        for o in OUTS {
            check(&ctx, DBL, o, bits.to_ne_bytes());
        }
    }
    for _ in 0..300_000 {
        let x = (r.next() >> 11) as f64 / (1u64 << 53) as f64 * 1.2 - 0.1;
        for o in OUTS {
            check(&ctx, DBL, o, x.to_ne_bytes());
        }
    }
}

#[test]
fn quick_saturate_byte_matches_c() {
    let mut r = Rng(42);
    let mut vals = vec![
        0.0,
        -0.0,
        254.5,
        254.4999999,
        255.0,
        255.5,
        -0.5,
        -0.4999,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ];
    for k in 0..=300 {
        for e in [0.0, 1e-3, 1e-5, 1e-6, 1e-8, 1e-12] {
            vals.push(k as f64 - e);
            vals.push(k as f64 + 0.5 - e);
            vals.push(k as f64 + 0.5 + e);
        }
    }
    for _ in 0..1_000_000 {
        vals.push(f64::from_bits(r.next()));
        vals.push((r.next() >> 11) as f64 / (1u64 << 53) as f64 * 300.0 - 20.0);
    }
    for x in vals {
        assert_eq!(
            quick_saturate_byte(x),
            unsafe { ref_quick_saturate_byte(x) },
            "x={x:?} bits={:#x}",
            x.to_bits()
        );
    }
}

#[test]
fn layout_exhaustive() {
    for bytes in 0..8u32 {
        assert_eq!(true_bytes_size(PixelFormat(bytes)), unsafe { ref_true_bytes_size(bytes) });
    }
    for planar in 0..2u32 {
        for doswap in 0..2u32 {
            for swapfirst in 0..2u32 {
                for bytes in [1u32, 2, 4, 0] {
                    for nch in 0..16u32 {
                        for extra in 0..8u32 {
                            let fm = PixelFormat(
                                channels_sh(nch)
                                    | extra_sh(extra)
                                    | bytes_sh(bytes)
                                    | planar_sh(planar)
                                    | doswap_sh(doswap)
                                    | swapfirst_sh(swapfirst),
                            );
                            for plane in [0u32, 1, 37, 4096] {
                                let (mut rs, mut ri) = ([0u32; 16], [0u32; 16]);
                                let (mut cs, mut ci) = ([0u32; 16], [0u32; 16]);
                                let rok = compute_component_increments(fm, plane, &mut rs, &mut ri);
                                let cok = unsafe {
                                    ref_compute_increments(fm.0, plane, cs.as_mut_ptr(), ci.as_mut_ptr())
                                } != 0;
                                assert_eq!(rok, cok, "fmt={:#x}", fm.0);
                                if rok {
                                    assert_eq!((rs, ri), (cs, ci), "fmt={:#x} plane={plane}", fm.0);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

const BUF: usize = 16384;

/// Runs both sides on the same random buffers and compares the full output (sentinel 0xAA).
fn run_both(
    flags: u32,
    inf: PixelFormat,
    outf: PixelFormat,
    ppl: u32,
    lines: u32,
    st: &Stride,
    rng: &mut Rng,
) {
    let mut input = vec![0u8; BUF];
    for b in input.iter_mut() {
        *b = rng.next() as u8;
    }
    let mut rout = vec![0xAAu8; BUF];
    let mut cout = vec![0xAAu8; BUF];
    let ctx = Context::new();
    let _ = handle_extra_channels(&ctx, flags, inf, outf, &input, &mut rout, ppl, lines, st, false);
    unsafe {
        ref_handle_extra(
            flags,
            inf.0,
            outf.0,
            input.as_ptr(),
            cout.as_mut_ptr(),
            ppl,
            lines,
            st.bytes_per_line_in,
            st.bytes_per_line_out,
            st.bytes_per_plane_in,
            st.bytes_per_plane_out,
        );
    }
    assert!(rout == cout, "in={:#x} out={:#x} ppl={ppl} lines={lines} st={st:?}", inf.0, outf.0);
}

fn rand_fmt(r: &mut Rng, nch: u32, extra: u32, kind: u32) -> PixelFormat {
    // kind: 0 8-bit, 1 16, 2 16SE, 3 half, 4 float, 5 double, 6 unknown (3 bytes), 7 float with 1 byte
    let (b, fl, e) = match kind {
        0 => (1, 0, 0),
        1 => (2, 0, 0),
        2 => (2, 0, 1),
        3 => (2, 1, 0),
        4 => (4, 1, 0),
        5 => (0, 1, 0),
        6 => (3, 0, 0),
        _ => (1, 1, 0),
    };
    PixelFormat(
        channels_sh(nch)
            | extra_sh(extra)
            | bytes_sh(b)
            | float_sh(fl)
            | endian16_sh(e)
            | doswap_sh((r.next() & 1) as u32)
            | swapfirst_sh((r.next() & 1) as u32)
            | planar_sh((r.next() & 1) as u32),
    )
}

#[test]
fn handle_extra_channels_random() {
    let mut r = Rng(0xdead_beef_cafe_f00d);
    for case in 0..60_000u32 {
        let nch = (r.next() % 6) as u32 + if case % 50 == 0 { 8 } else { 0 };
        let extra = (r.next() % 5) as u32 + if case % 97 == 0 { 3 } else { 0 };
        let kin = (r.next() % 8) as u32;
        let kout = if case % 3 == 0 { kin } else { (r.next() % 8) as u32 };
        let inf = rand_fmt(&mut r, nch, extra, kin);
        let onch = (r.next() % 6) as u32;
        let mut outf = rand_fmt(&mut r, onch, extra, kout);
        if case % 41 == 0 {
            outf = PixelFormat(outf.0 & !(7 << 7) | extra_sh((extra + 1) & 7));
        }
        let ppl = (r.next() % 5) as u32;
        let lines = (r.next() % 4) as u32;
        let flags = if case % 29 == 0 { 0 } else { FLAGS_COPY_ALPHA };
        let sz = |f: PixelFormat| true_bytes_size(f);
        let tot = |f: PixelFormat| f.channels() + f.extra();
        let plane_in = ppl * sz(inf) + (r.next() % 9) as u32;
        let plane_out = ppl * sz(outf) + (r.next() % 9) as u32;
        let line_in =
            if inf.planar() { plane_in * tot(inf) } else { ppl * sz(inf) * tot(inf) } + (r.next() % 9) as u32;
        let line_out = if outf.planar() { plane_out * tot(outf) } else { ppl * sz(outf) * tot(outf) }
            + (r.next() % 9) as u32;
        let st = Stride {
            bytes_per_line_in: line_in,
            bytes_per_line_out: line_out,
            bytes_per_plane_in: plane_in,
            bytes_per_plane_out: plane_out,
        };
        run_both(flags, inf, outf, ppl, lines, &st, &mut r);
    }
}

#[test]
fn handle_extra_channels_named_cases() {
    let mut r = Rng(7);
    // RGBA8 -> BGRA16, 1 extra, padded lines.
    let rgba8 = PixelFormat(channels_sh(3) | extra_sh(1) | bytes_sh(1));
    let bgra16 = PixelFormat(channels_sh(3) | extra_sh(1) | bytes_sh(2) | doswap_sh(1));
    let st = Stride {
        bytes_per_line_in: 20,
        bytes_per_line_out: 30,
        bytes_per_plane_in: 0,
        bytes_per_plane_out: 0,
    };
    run_both(FLAGS_COPY_ALPHA, rgba8, bgra16, 4, 3, &st, &mut r);
    // CMYK + 2 extra, float -> 8.
    let cmyk2f = PixelFormat(channels_sh(4) | extra_sh(2) | bytes_sh(4) | float_sh(1));
    let cmyk2_8 = PixelFormat(channels_sh(4) | extra_sh(2) | bytes_sh(1));
    let st = Stride {
        bytes_per_line_in: 100,
        bytes_per_line_out: 40,
        bytes_per_plane_in: 0,
        bytes_per_plane_out: 0,
    };
    run_both(FLAGS_COPY_ALPHA, cmyk2f, cmyk2_8, 3, 2, &st, &mut r);
    // zero pixels or lines.
    run_both(FLAGS_COPY_ALPHA, rgba8, bgra16, 0, 3, &st, &mut r);
    run_both(FLAGS_COPY_ALPHA, rgba8, bgra16, 4, 0, &st, &mut r);

    // In place with identical formats is a no-op in Rust; C sees in == out.
    let ctx = Context::new();
    let mut buf = vec![0x55u8; 64];
    let copy = buf.clone();
    let input = buf.clone();
    handle_extra_channels(&ctx, FLAGS_COPY_ALPHA, rgba8, rgba8, &input, &mut buf, 4, 1, &st, true).unwrap();
    assert_eq!(buf, copy);

    // Unknown width: error, output unchanged.
    let bad = PixelFormat(channels_sh(3) | extra_sh(1) | bytes_sh(3));
    let mut out = vec![0xAAu8; 64];
    assert!(handle_extra_channels(&ctx, FLAGS_COPY_ALPHA, bad, rgba8, &input, &mut out, 4, 1, &st, false)
        .is_err());
    assert!(out.iter().all(|&b| b == 0xAA));

    // Out of range buffers return Err instead of panicking.
    let mut tiny = vec![0u8; 4];
    assert!(handle_extra_channels(&ctx, FLAGS_COPY_ALPHA, rgba8, rgba8, &input, &mut tiny, 4, 1, &st, false)
        .is_err());
}
