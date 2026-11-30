//! Differential tests: `lcms_core::pack::unroll_f2_16` vs the C unrollers (shim_pack.c). Unit: unroll-float-to16.
extern crate lcms_diff;
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::pack::unroll_f2_16::*;
use lcms_core::types::MAX_CHANNELS;
use proptest::prelude::*;

extern "C" {
    fn ref_run_unroll_f2_16(which: i32, fmt: u32, w: *mut u16, accum: *mut u8, stride: u32) -> i64;
}

type F = fn(&TransformInfo, &mut [u16; MAX_CHANNELS], &[u8], usize, u32) -> usize;
const FNS: [F; 7] = [
    unroll_lab_double_to_16,
    unroll_lab_float_to_16,
    unroll_xyz_double_to_16,
    unroll_xyz_float_to_16,
    unroll_double_to_16,
    unroll_float_to_16,
    unroll_double_1chan,
];

fn cfg() -> ProptestConfig {
    ProptestConfig {
        cases: std::env::var("PT_CASES").ok().and_then(|s| s.parse().ok()).unwrap_or(5_000),
        failure_persistence: None,
        ..ProptestConfig::default()
    }
}

fn edge64() -> impl Strategy<Value = f64> {
    prop_oneof![
        -2.0f64..3.0,
        -300.0f64..300.0,
        -1e6f64..1e6,
        Just(0.0),
        Just(1.0),
        Just(100.0),
        Just(f64::NAN),
        Just(f64::INFINITY),
        Just(f64::NEG_INFINITY),
        Just(1.0 / 65535.0),
        Just(0.5 / 65535.0),
        any::<f64>(),
    ]
}

/// Compare Rust and C on one buffer; `buf` must be large enough for both.
fn check(which: usize, fmt: PixelFormat, buf: &[u8], stride: u32) {
    thread_local!(static CTX: Context = Context::new());
    let ctx = CTX.with(|c| c.clone());
    let info = TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx: &ctx, flags: 0 };
    let mut wr = [0xABCDu16; MAX_CHANNELS];
    let mut wc = [0xABCDu16; MAX_CHANNELS];
    let nr = FNS[which](&info, &mut wr, buf, 0, stride);
    let mut cb = buf.to_vec();
    let nc = unsafe { ref_run_unroll_f2_16(which as i32, fmt.0, wc.as_mut_ptr(), cb.as_mut_ptr(), stride) };
    assert_eq!(nr as i64, nc, "advance fn={which} fmt={:#x}", fmt.0);
    assert_eq!(wr, wc, "w fn={which} fmt={:#x} stride={stride}", fmt.0);
}

fn bytes64(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}
fn bytes32(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

/// Generic formats: nchan 1..=15, extra 0..=7, bytes 0 (double) or 4 (float), all flag bits.
fn generic_fmt(bytes: u32) -> impl Strategy<Value = PixelFormat> {
    (0u32..32, 1u32..16, 0u32..8, any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>())
        .prop_map(move |(cs, ch, ex, planar, swap, sf, fl, fm)| {
            let _ = fm;
            PixelFormat(
                (1 << 22) // float
                    | (cs << 16)
                    | (ex << 7)
                    | (ch << 3)
                    | bytes
                    | ((planar as u32) << 12)
                    | ((swap as u32) << 10)
                    | ((sf as u32) << 14)
                    | ((fl as u32) << 13),
            )
        })
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn double_to_16(fmt in generic_fmt(0), vals in prop::collection::vec(edge64(), 128), stride_el in 0u32..6) {
        let buf = bytes64(&vals);
        // Stride in bytes, a multiple of the sample size; max reach 21*5+1 elements < 128.
        let stride = stride_el * 8;
        check(4, fmt, &buf, stride);
    }

    #[test]
    fn float_to_16(fmt in generic_fmt(4), vals in prop::collection::vec(edge64(), 128), stride_el in 0u32..6) {
        let v32: Vec<f32> = vals.iter().map(|&x| x as f32).collect();
        let buf = bytes32(&v32);
        let stride = stride_el * 4;
        check(5, fmt, &buf, stride);
    }

    #[test]
    fn lab_xyz(vals in prop::collection::vec(edge64(), 40), extra in 0u32..8, planar in any::<bool>(), cs in prop_oneof![Just(PT_Lab), Just(PT_XYZ)]) {
        let stride_el = 10usize;
        for (which, is32) in [(0usize, false), (1, true), (2, false), (3, true)] {
            if (which < 2) != (cs == PT_Lab) { continue; }
            let esz = if is32 { 4u32 } else { 0 };
            let fmt = PixelFormat((1 << 22) | (cs << 16) | (extra << 7) | (3 << 3) | esz | ((planar as u32) << 12));
            let buf = if is32 {
                bytes32(&vals.iter().map(|&x| x as f32).collect::<Vec<_>>())
            } else { bytes64(&vals) };
            let sz = if is32 { 4 } else { 8 };
            check(which, fmt, &buf, (stride_el * sz) as u32);
        }
    }

    #[test]
    fn double_1chan(v in edge64()) {
        let fmt = TYPE_GRAY_DBL;
        check(6, fmt, &bytes64(&[v]), 0);
    }
}

#[test]
fn generic_known_formats() {
    let vals =
        [0.0f64, 0.25, 0.5, 0.75, 1.0, -1.0, 2.0, 0.123456789, 100.0, 50.0, 12.5, 7.0, 3.0, 99.9, 1.0, 0.5];
    let b64 = bytes64(&vals);
    let b32 = bytes32(&vals.iter().map(|&x| x as f32).collect::<Vec<_>>());
    for fmt in [TYPE_RGB_DBL, TYPE_CMYK_DBL, TYPE_GRAY_DBL, TYPE_BGR_DBL] {
        check(4, fmt, &b64, 8);
    }
    for fmt in [TYPE_RGB_FLT, TYPE_CMYK_FLT, TYPE_GRAY_FLT, TYPE_RGBA_FLT, TYPE_ARGB_FLT] {
        check(5, fmt, &b32, 4);
    }
    check(0, TYPE_Lab_DBL, &b64, 8);
    check(1, TYPE_Lab_FLT, &b32, 4);
    check(2, TYPE_XYZ_DBL, &b64, 8);
    check(3, TYPE_XYZ_FLT, &b32, 4);
}
