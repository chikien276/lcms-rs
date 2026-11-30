//! Differential tests: `lcms_core::pack::unroll_float` vs the C `Unroll*ToFloat` (cmspack.c, via c/shim_pack.c).
//! Unit: unroll-to-float. Bit-exact (f32 bit patterns and consumed byte counts).
use lcms_core::context::Context;
use lcms_core::format::{PixelFormat, TransformInfo, UnrollF};
use lcms_core::pack::unroll_float::*;
use lcms_core::types::MAX_CHANNELS;
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

type CFn = unsafe extern "C" fn(u32, *mut f32, *mut u8, u32) -> i32;

extern "C" {
    fn ref_Unroll8ToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_Unroll16ToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_UnrollFloatsToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_UnrollDoublesToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_UnrollLabDoubleToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_UnrollLabFloatToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_UnrollXYZDoubleToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_UnrollXYZFloatToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_UnrollLabV2_8ToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_UnrollALabV2_8ToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_UnrollLabV2_16ToFloat(f: u32, w: *mut f32, a: *mut u8, s: u32) -> i32;
    fn ref_lab4toFloat(w: *mut f32, lab4: *mut u16);
}

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}

/// Format word from fields (bit layout of lcms2.h).
#[allow(clippy::too_many_arguments)]
fn fmt_word(
    cs: u32,
    nchan: u32,
    extra: u32,
    bytes: u32,
    planar: bool,
    swap: bool,
    swapfirst: bool,
    flavor: bool,
    premul: bool,
    float: bool,
) -> u32 {
    (float as u32) << 22
        | (premul as u32) << 23
        | cs << 16
        | (swapfirst as u32) << 14
        | (flavor as u32) << 13
        | (planar as u32) << 12
        | (swap as u32) << 10
        | extra << 7
        | nchan << 3
        | bytes
}

/// Compare Rust and C for one call. The destination is pre-filled with a sentinel so untouched slots compare too.
fn check(rust: UnrollF, c: CFn, fmt: u32, buf: &[u8], stride: u32) -> Result<(), TestCaseError> {
    let ctx = Context::new();
    let info = TransformInfo { in_fmt: PixelFormat(fmt), out_fmt: PixelFormat(fmt), ctx: &ctx, flags: 0 };
    let mut wr = [f32::from_bits(0x7fc0_dead); MAX_CHANNELS];
    let mut wc = wr;
    let nr = rust(&info, &mut wr, buf, 0, stride);
    let mut cb = buf.to_vec();
    let nc = unsafe { c(fmt, wc.as_mut_ptr(), cb.as_mut_ptr(), stride) };
    prop_assert_eq!(nr as i32, nc, "consumed bytes, fmt {:#x}", fmt);
    for i in 0..MAX_CHANNELS {
        prop_assert_eq!(
            wr[i].to_bits(),
            wc[i].to_bits(),
            "ch {} rust {:?} c {:?} fmt {:#x}",
            i,
            wr[i],
            wc[i],
            fmt
        );
    }
    Ok(())
}

fn bytes_strategy(n: usize) -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), n)
}

/// f32 values: finite, with edge values (0, -0, +-1, 100, inf) mixed in. No NaN (payload propagation is not compared).
fn f32_val() -> impl Strategy<Value = f32> {
    prop_oneof![
        8 => -300.0f32..300.0f32,
        1 => prop::sample::select(vec![0.0f32, -0.0, 1.0, -1.0, 100.0, 0.5, f32::INFINITY, f32::NEG_INFINITY, 1e-40, 65535.0]),
        1 => any::<u32>().prop_map(f32::from_bits).prop_filter("finite", |v| !v.is_nan()),
    ]
}
fn f64_val() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => -300.0f64..300.0f64,
        1 => prop::sample::select(vec![0.0f64, -0.0, 1.0, -1.0, 100.0, 0.5, f64::INFINITY, 1e-310, 65535.0, 1.9999999]),
        1 => any::<u64>().prop_map(f64::from_bits).prop_filter("finite", |v| !v.is_nan()),
    ]
}

fn to_bytes_f32(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}
fn to_bytes_f64(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

/// (cs, nchan, extra, planar, swap, swapfirst, flavor, premul, plane elements)
fn layout() -> impl Strategy<Value = (u32, u32, u32, bool, bool, bool, bool, bool, u32)> {
    (
        prop::sample::select(vec![
            3u32, 4, 5, 6, 7, 1, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27,
            28, 29, 30, 31,
        ]),
        0u32..16,
        0u32..8,
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        1u32..5,
    )
        // nChan == 0 with Extra == 0 and SwapFirst is UB in C (memmove of (nChan-1) bytes): DIVERGENCE(unroll-to-float), unit-tested only.
        .prop_filter("skip C UB", |t| !(t.1 == 0 && t.2 == 0 && t.5))
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn unroll8(l in layout(), b in bytes_strategy(16 * 5 + 16)) {
        let (cs, n, e, pl, sw, sf, fl, _pm, p) = l;
        let fmt = fmt_word(cs, n, e, 1, pl, sw, sf, fl, false, false);
        check(unroll8_to_float, ref_Unroll8ToFloat, fmt, &b, p)?;
    }

    #[test]
    fn unroll16(l in layout(), b in bytes_strategy(2 * (16 * 5 + 16))) {
        let (cs, n, e, pl, sw, sf, fl, _pm, p) = l;
        let fmt = fmt_word(cs, n, e, 2, pl, sw, sf, fl, false, false);
        check(unroll16_to_float, ref_Unroll16ToFloat, fmt, &b, p * 2)?;
    }

    #[test]
    fn unroll_floats(l in layout(), v in prop::collection::vec(f32_val(), 16 * 5 + 16)) {
        let (cs, n, e, pl, sw, sf, fl, pm, p) = l;
        let fmt = fmt_word(cs, n, e, 4, pl, sw, sf, fl, pm, true);
        check(unroll_floats_to_float, ref_UnrollFloatsToFloat, fmt, &to_bytes_f32(&v), p * 4)?;
    }

    #[test]
    fn unroll_doubles(l in layout(), v in prop::collection::vec(f64_val(), 16 * 5 + 16)) {
        let (cs, n, e, pl, sw, sf, fl, pm, p) = l;
        let fmt = fmt_word(cs, n, e, 0, pl, sw, sf, fl, pm, true);
        check(unroll_doubles_to_float, ref_UnrollDoublesToFloat, fmt, &to_bytes_f64(&v), p * 8)?;
    }

    #[test]
    fn unroll_lab_double(e in 0u32..8, pl in any::<bool>(), p in 1u32..5, v in prop::collection::vec(f64_val(), 40)) {
        let fmt = fmt_word(10, 3, e, 0, pl, false, false, false, false, true);
        check(unroll_lab_double_to_float, ref_UnrollLabDoubleToFloat, fmt, &to_bytes_f64(&v), p * 8)?;
    }

    #[test]
    fn unroll_lab_float(e in 0u32..8, pl in any::<bool>(), p in 1u32..5, v in prop::collection::vec(f32_val(), 40)) {
        let fmt = fmt_word(10, 3, e, 4, pl, false, false, false, false, true);
        check(unroll_lab_float_to_float, ref_UnrollLabFloatToFloat, fmt, &to_bytes_f32(&v), p * 4)?;
    }

    #[test]
    fn unroll_xyz_double(e in 0u32..8, pl in any::<bool>(), p in 1u32..5, v in prop::collection::vec(f64_val(), 40)) {
        let fmt = fmt_word(9, 3, e, 0, pl, false, false, false, false, true);
        check(unroll_xyz_double_to_float, ref_UnrollXYZDoubleToFloat, fmt, &to_bytes_f64(&v), p * 8)?;
    }

    #[test]
    fn unroll_xyz_float(e in 0u32..8, pl in any::<bool>(), p in 1u32..5, v in prop::collection::vec(f32_val(), 40)) {
        let fmt = fmt_word(9, 3, e, 4, pl, false, false, false, false, true);
        check(unroll_xyz_float_to_float, ref_UnrollXYZFloatToFloat, fmt, &to_bytes_f32(&v), p * 4)?;
    }

    #[test]
    fn unroll_lab_v2_8(b in bytes_strategy(4)) {
        check(unroll_lab_v2_8_to_float, ref_UnrollLabV2_8ToFloat, 0, &b, 0)?;
    }

    #[test]
    fn unroll_alab_v2_8(b in bytes_strategy(4)) {
        check(unroll_alab_v2_8_to_float, ref_UnrollALabV2_8ToFloat, 0, &b, 0)?;
    }

    #[test]
    fn unroll_lab_v2_16(b in bytes_strategy(6)) {
        check(unroll_lab_v2_16_to_float, ref_UnrollLabV2_16ToFloat, 0, &b, 0)?;
    }

    #[test]
    fn lab4_to_float_all(a in any::<u16>(), b in any::<u16>(), c in any::<u16>()) {
        let mut wr = [0f32; MAX_CHANNELS];
        let mut wc = [0f32; MAX_CHANNELS];
        lab4_to_float(&mut wr, [a, b, c]);
        let mut l = [a, b, c];
        unsafe { ref_lab4toFloat(wc.as_mut_ptr(), l.as_mut_ptr()) };
        for i in 0..3 { prop_assert_eq!(wr[i].to_bits(), wc[i].to_bits()); }
    }
}

/// Exhaustive on each Lab V2 word position (2^16), the other two words fixed.
#[test]
fn lab_v2_16_exhaustive() {
    for pos in 0..3 {
        for x in 0..=u16::MAX {
            let mut words = [0x1234u16, 0xabcd, 0x8000];
            words[pos] = x;
            let b: Vec<u8> = words.iter().flat_map(|w| w.to_ne_bytes()).collect();
            check(unroll_lab_v2_16_to_float, ref_UnrollLabV2_16ToFloat, 0, &b, 0).unwrap();
        }
    }
}

/// Exhaustive on each Lab V2 byte position (2^8), others fixed.
#[test]
fn lab_v2_8_exhaustive() {
    for pos in 0..3 {
        for x in 0..=255u8 {
            let mut b = [0x12u8, 0xab, 0x80, 0x55];
            b[pos] = x;
            check(unroll_lab_v2_8_to_float, ref_UnrollLabV2_8ToFloat, 0, &b, 0).unwrap();
            check(unroll_alab_v2_8_to_float, ref_UnrollALabV2_8ToFloat, 0, &b, 0).unwrap();
        }
    }
}
