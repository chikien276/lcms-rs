//! Differential tests: lcms_core::alpha::convert vs `FormatterPos` and `_cmsGetFormatterAlpha` (src/cmsalpha.c),
//! reached through `c/shim_alpha.c`. Unit alpha-convert.
//!
//! Quantizer pairs (float, half or double to 8/16 bits) belong to unit alpha-quantize-extra and are skipped here.
use lcms_core::alpha::convert::{formatter_pos, get_formatter_alpha};
use lcms_core::context::Context;
use lcms_core::format::{bytes_sh, channels_sh, colorspace_sh, endian16_sh, float_sh, PixelFormat, PT_RGB};
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

extern "C" {
    fn ref_formatter_pos(frm: u32) -> i32;
    fn ref_alpha_convert(inf: u32, outf: u32, dst: *mut u8, src: *const u8) -> i32;
}

/// RGB sample format with the given width, float and endian flags. Only these fields matter to alpha.
fn fmt(bytes: u32, float: u32, endian16: u32) -> PixelFormat {
    PixelFormat(
        colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(bytes) | float_sh(float) | endian16_sh(endian16),
    )
}

/// Table order: 8, 16, 16SE, HLF, FLT, DBL, with the sample width in bytes.
fn sample_fmts() -> [(PixelFormat, usize); 6] {
    [
        (fmt(1, 0, 0), 1),
        (fmt(2, 0, 0), 2),
        (fmt(2, 0, 1), 2),
        (fmt(2, 1, 0), 2),
        (fmt(4, 1, 0), 4),
        (fmt(0, 1, 0), 8),
    ]
}

/// True when the pair goes through a quantizer (row HLF/FLT/DBL, column 8/16/16SE).
fn is_quantizer(i: usize, o: usize) -> bool {
    i >= 3 && o <= 2
}

/// Every source sample as an 8-byte buffer (zero padded past the sample width).
fn pad(bytes: &[u8]) -> [u8; 8] {
    let mut s = [0u8; 8];
    s[..bytes.len()].copy_from_slice(bytes);
    s
}

/// Runs the Rust converter and the C one on every sample. Both write into a buffer pre-filled with 0xAA,
/// and the whole 8-byte buffer is compared, so stray writes past the output width are caught too.
fn check_pair(ctx: &Context, inf: PixelFormat, outf: PixelFormat, samples: &[[u8; 8]]) {
    let f = get_formatter_alpha(ctx, inf, outf).expect("table pair must exist");
    for src in samples {
        let mut r = [0xAAu8; 8];
        let mut c = [0xAAu8; 8];
        f(&mut r, src);
        let ok = unsafe { ref_alpha_convert(inf.0, outf.0, c.as_mut_ptr(), src.as_ptr()) };
        assert_eq!(ok, 1, "C lookup failed for in={:#x} out={:#x}", inf.0, outf.0);
        if r != c {
            panic!("in={:#x} out={:#x} src={:02x?} rust={:02x?} c={:02x?}", inf.0, outf.0, src, r, c);
        }
    }
}

fn float_edges() -> Vec<u32> {
    let mut v = vec![
        0,
        0x8000_0000,
        0x3F80_0000,
        0xBF80_0000,
        0x3F00_0000,
        0x3F80_0001,
        0x3F7F_FFFF,
        0x7F7F_FFFF,
        0xFF7F_FFFF,
        0x7F80_0000,
        0xFF80_0000,
        0x7FC0_0000,
        0xFFC0_0001,
        0x7F80_0001,
        0x0000_0001,
        0x0080_0000,
        0x0000_0040,
        0x3D80_0000,
        0x4000_0000,
        0x4300_0000,
        0x477F_FF00,
        0x5F00_0000,
    ];
    // Low-bit mantissa variations around the half rounding boundaries.
    for lo in [0x0000u32, 0x0FFF, 0x1000, 0x1001, 0x1FFF, 0x2000] {
        v.push(0x3C00_0000 | lo);
        v.push(0x3F80_0000 | lo);
        v.push(0x477F_E000 | lo);
    }
    v
}

fn double_edges() -> Vec<u64> {
    vec![
        0,
        1u64 << 63,
        0x3FF0_0000_0000_0000, // 1.0
        0xBFF0_0000_0000_0000, // -1.0
        0x3FE0_0000_0000_0000, // 0.5
        0x3FD9_9999_9999_999A, // 0.4
        0x7FEF_FFFF_FFFF_FFFF, // f64::MAX
        0x7FF0_0000_0000_0000, // +inf
        0xFFF0_0000_0000_0000, // -inf
        0x7FF8_0000_0000_0000, // quiet NaN
        0x7FF0_0000_0000_0001, // signalling NaN
        0x0000_0000_0000_0001, // smallest subnormal
        0x0010_0000_0000_0000, // smallest normal
        0x3F70_0000_0000_0000, // ~ 2^-8
        0x3FF0_0000_0000_0001, // 1.0 + 1 ulp
        0x3FEF_FFFF_FFFF_FFFF, // 1.0 - 1 ulp
        0x3DDF_FFFF_E000_0000, // f32 rounding boundary, just below
        0x3DE0_0000_1000_0000, // f32 rounding boundary, just above
        0x4000_0000_0000_0000, // 2.0
        0x47EF_FFFF_E000_0000, // near the half overflow boundary
    ]
}

#[test]
fn formatter_pos_matches_c_on_bytes_float_endian_space() {
    // Only bytes (3 bits), bit 22 (float) and bit 11 (endian16) affect FormatterPos.
    for bytes in 0..8u32 {
        for float in [0u32, 1] {
            for endian in [0u32, 1] {
                let frm = bytes | (float << 22) | (endian << 11);
                let rust = formatter_pos(PixelFormat(frm)).map_or(-1, |p| p as i32);
                let c = unsafe { ref_formatter_pos(frm) };
                assert_eq!(rust, c, "frm={frm:#010x}");
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn p_formatter_pos_any_word(frm in any::<u32>()) {
        let rust = formatter_pos(PixelFormat(frm)).map_or(-1, |p| p as i32);
        let c = unsafe { ref_formatter_pos(frm) };
        prop_assert_eq!(rust, c, "frm={:#010x}", frm);
    }
}

#[test]
fn table_lookup_success_matches_c_for_every_width_combination() {
    let ctx = Context::new();
    for bytes_in in 0..8u32 {
        for float_in in [0u32, 1] {
            for endian_in in [0u32, 1] {
                for bytes_out in 0..8u32 {
                    for float_out in [0u32, 1] {
                        for endian_out in [0u32, 1] {
                            let inf = fmt(bytes_in, float_in, endian_in);
                            let outf = fmt(bytes_out, float_out, endian_out);
                            let rust_ok = get_formatter_alpha(&ctx, inf, outf).is_ok();
                            let mut d = [0u8; 8];
                            let s = [0u8; 8];
                            let c_ok =
                                unsafe { ref_alpha_convert(inf.0, outf.0, d.as_mut_ptr(), s.as_ptr()) } == 1;
                            assert_eq!(rust_ok, c_ok, "in={:#x} out={:#x}", inf.0, outf.0);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn eight_bit_sources_all_256_values() {
    let ctx = Context::new();
    let fmts = sample_fmts();
    let samples: Vec<[u8; 8]> = (0..=255u8).map(|v| pad(&[v])).collect();
    for o in 0..6 {
        check_pair(&ctx, fmts[0].0, fmts[o].0, &samples);
    }
}

#[test]
fn sixteen_bit_sources_all_65536_values() {
    let ctx = Context::new();
    let fmts = sample_fmts();
    let samples: Vec<[u8; 8]> = (0..=65535u16).map(|v| pad(&v.to_ne_bytes())).collect();
    for i in [1usize, 2] {
        for o in 0..6 {
            if is_quantizer(i, o) {
                continue;
            }
            check_pair(&ctx, fmts[i].0, fmts[o].0, &samples);
        }
    }
}

#[test]
fn half_sources_all_65536_bit_patterns() {
    let ctx = Context::new();
    let fmts = sample_fmts();
    let samples: Vec<[u8; 8]> = (0..=65535u16).map(|v| pad(&v.to_ne_bytes())).collect();
    for o in 0..6 {
        if is_quantizer(3, o) {
            continue;
        }
        check_pair(&ctx, fmts[3].0, fmts[o].0, &samples);
    }
}

#[test]
fn float_sources_edges_and_samples() {
    let ctx = Context::new();
    let fmts = sample_fmts();
    let samples: Vec<[u8; 8]> = float_edges().into_iter().map(|b| pad(&b.to_ne_bytes())).collect();
    for o in 0..6 {
        if is_quantizer(4, o) {
            continue;
        }
        check_pair(&ctx, fmts[4].0, fmts[o].0, &samples);
    }
}

#[test]
fn double_sources_edges_and_samples() {
    let ctx = Context::new();
    let fmts = sample_fmts();
    let samples: Vec<[u8; 8]> = double_edges().into_iter().map(|b| pad(&b.to_ne_bytes())).collect();
    for o in 0..6 {
        if is_quantizer(5, o) {
            continue;
        }
        check_pair(&ctx, fmts[5].0, fmts[o].0, &samples);
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() })]

    /// Arbitrary f32 bit patterns through every non-quantizer float source pair.
    #[test]
    fn p_float_sources(bits in any::<u32>()) {
        let ctx = Context::new();
        let fmts = sample_fmts();
        let src = pad(&bits.to_ne_bytes());
        for o in 0..6 {
            if is_quantizer(4, o) { continue; }
            let f = get_formatter_alpha(&ctx, fmts[4].0, fmts[o].0).unwrap();
            let mut r = [0xAAu8; 8];
            let mut c = [0xAAu8; 8];
            f(&mut r, &src);
            let ok = unsafe { ref_alpha_convert(fmts[4].0 .0, fmts[o].0 .0, c.as_mut_ptr(), src.as_ptr()) };
            prop_assert_eq!(ok, 1);
            prop_assert_eq!(r, c, "float bits={:#010x} out col {}", bits, o);
        }
    }

    /// Arbitrary f64 bit patterns through every non-quantizer double source pair.
    #[test]
    fn p_double_sources(bits in any::<u64>()) {
        let ctx = Context::new();
        let fmts = sample_fmts();
        let src = pad(&bits.to_ne_bytes());
        for o in 0..6 {
            if is_quantizer(5, o) { continue; }
            let f = get_formatter_alpha(&ctx, fmts[5].0, fmts[o].0).unwrap();
            let mut r = [0xAAu8; 8];
            let mut c = [0xAAu8; 8];
            f(&mut r, &src);
            let ok = unsafe { ref_alpha_convert(fmts[5].0 .0, fmts[o].0 .0, c.as_mut_ptr(), src.as_ptr()) };
            prop_assert_eq!(ok, 1);
            prop_assert_eq!(r, c, "double bits={:#018x} out col {}", bits, o);
        }
    }
}
