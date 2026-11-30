//! Differential tests: lcms_core::fixed vs the C reference (lcms2_internal.h inline helpers via
//! c/shim_fixed.c, exported cmsplugin.c functions, cmslut.c / cmsintrp.c statics via shims).
//! Exhaustive on u16 domains, proptest (1e5 cases) otherwise.
use lcms_core::fixed::*;
use proptest::prelude::*;

extern "C" {
    fn ref_FIXED_TO_INT(x: i32) -> i32;
    fn ref_FIXED_REST_TO_INT(x: i32) -> i32;
    fn ref_ROUND_FIXED_TO_INT(x: i32) -> i32;
    fn ref_ToFixedDomain(a: i32) -> i32;
    fn ref_FromFixedDomain(a: i32) -> i32;
    fn ref_QuickFloor(v: f64) -> i32;
    fn ref_QuickFloorWord(v: f64) -> u16;
    fn ref_QuickSaturateWord(v: f64) -> u16;
    fn ref_FROM_8_TO_16(v: u8) -> u16;
    fn ref_FROM_16_TO_8(v: u16) -> u8;
    fn ref_ALIGNLONG(x: u32) -> u32;
    fn ref_AdjustEndianess64(q: u64) -> u64;
    fn ref_LinearInterp(a: i32, l: i32, h: i32) -> u16;
    fn ref_fclamp(v: f32) -> f32;
    fn ref_FromFloatTo16(i: *const f32, o: *mut u16, n: u32);
    fn ref_From16ToFloat(i: *const u16, o: *mut f32, n: u32);
    fn _cmsAdjustEndianess16(w: u16) -> u16;
    fn _cmsAdjustEndianess32(w: u32) -> u32;
    fn _cms8Fixed8toDouble(w: u16) -> f64;
    fn _cmsDoubleTo8Fixed8(v: f64) -> u16;
    fn _cms15Fixed16toDouble(v: i32) -> f64;
    fn _cmsDoubleTo15Fixed16(v: f64) -> i32;
    fn _cmsQuantizeVal(i: f64, max: u32) -> u16;
}

const CASES: u32 = 100_000;

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: CASES, failure_persistence: None, ..ProptestConfig::default() }
}

/// f64 strategy: random bit patterns (all finite/NaN/inf), plus a bounded uniform range, plus edge values.
fn any_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<u64>().prop_map(f64::from_bits),
        -70000.0f64..70000.0,
        -2.0f64..2.0,
        prop::sample::select(vec![
            0.0,
            -0.0,
            0.5,
            -0.5,
            1.0,
            65535.0,
            65535.5,
            65534.5,
            65535.4999999,
            -0.5000001,
            32767.5,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            1e300,
            -1e300
        ]),
    ]
}

#[test]
fn from_8_to_16_exhaustive() {
    for v in 0..=255u8 {
        assert_eq!(from_8_to_16(v), unsafe { ref_FROM_8_TO_16(v) }, "v={v}");
    }
}

#[test]
fn from_16_to_8_exhaustive() {
    for v in 0..=65535u16 {
        assert_eq!(from_16_to_8(v), unsafe { ref_FROM_16_TO_8(v) }, "v={v}");
    }
}

#[test]
fn quick_saturate_word_u16_domain_exhaustive() {
    // every u16 value, also at +-0.5 and fractional offsets (the floor/rounding boundary)
    for v in 0..=65535u32 {
        for off in [
            0.0,
            0.25,
            0.4999,
            0.5,
            0.5001,
            0.75,
            -0.25,
            -0.5,
            -0.5001,
            -0.4999,
            1.0 / 131072.0,
            -1.0 / 131072.0,
            1.0 - 1.0 / 131072.0,
            1.0 - 1.0 / 262144.0,
        ] {
            let d = v as f64 + off;
            assert_eq!(quick_saturate_word(d), unsafe { ref_QuickSaturateWord(d) }, "d={d}");
        }
    }
}

#[test]
fn quick_floor_word_u16_domain_exhaustive() {
    for v in 0..=65535u32 {
        for off in [0.0, 0.5, 0.99999, 1.0 - 1.0 / 131072.0, 1.0 - 1.0 / 262144.0, 1.0 / 131072.0] {
            let d = v as f64 + off;
            if d >= 65536.0 {
                continue;
            }
            assert_eq!(quick_floor_word(d), unsafe { ref_QuickFloorWord(d) }, "d={d}");
        }
    }
}

#[test]
fn quick_floor_sweep() {
    // -32768..32768 at 1/16 steps plus near-integer fractions
    for k in -(32768 * 16)..(32768 * 16) {
        let d = k as f64 / 16.0;
        assert_eq!(quick_floor(d), unsafe { ref_QuickFloor(d) }, "d={d}");
        for e in [1.0 / 131072.0, -1.0 / 131072.0, 1.0 / 262144.0, -1.0 / 262144.0] {
            let d = d + e;
            assert_eq!(quick_floor(d), unsafe { ref_QuickFloor(d) }, "d={d}");
        }
    }
}

#[test]
fn fixed_domain_u16_exhaustive() {
    for a in 0..=65535i32 {
        assert_eq!(to_fixed_domain(a), unsafe { ref_ToFixedDomain(a) }, "a={a}");
    }
    // from_fixed_domain: all values 0..=0x10000 (1.0 in 15.16) and a wider range
    for a in -70000..=70000i32 {
        assert_eq!(from_fixed_domain(a), unsafe { ref_FromFixedDomain(a) }, "a={a}");
    }
}

#[test]
fn quantize_val_exhaustive_small() {
    for max in 2..=300u32 {
        for i in 0..max {
            assert_eq!(
                quantize_val(i as f64, max),
                unsafe { _cmsQuantizeVal(i as f64, max) },
                "i={i} max={max}"
            );
        }
    }
    // max_samples 0 and 1 (division by zero -> inf/NaN path)
    for max in [0u32, 1] {
        for i in [0.0, 1.0, -1.0] {
            assert_eq!(quantize_val(i, max), unsafe { _cmsQuantizeVal(i, max) }, "i={i} max={max}");
        }
    }
}

#[test]
fn u8f8_exhaustive() {
    for w in 0..=65535u16 {
        assert_eq!(u8f8_to_double(w).to_bits(), unsafe { _cms8Fixed8toDouble(w) }.to_bits(), "w={w}");
        assert_eq!(adjust_endianess16(w), unsafe { _cmsAdjustEndianess16(w) });
    }
}

#[test]
fn double_to_u8f8_sweep() {
    // all 8.8 codes and their neighbours (decision boundaries at half steps)
    for w in 0..=65535u32 {
        for off in [0.0, 1.0 / 512.0, -1.0 / 512.0, 1.0 / 1024.0, -1.0 / 1024.0, 1.0 / 2048.0, -1.0 / 2048.0]
        {
            let v = w as f64 / 256.0 + off;
            assert_eq!(double_to_u8f8(v), unsafe { _cmsDoubleTo8Fixed8(v) }, "v={v}");
        }
    }
}

#[test]
fn fixed_int_macros_exhaustive_u16_and_edges() {
    for x in (-70000..=70000i32).chain([i32::MIN, i32::MAX - 0x8000, i32::MIN + 1, 0x7fff_0000, -0x7fff_0000])
    {
        unsafe {
            assert_eq!(fixed_to_int(x), ref_FIXED_TO_INT(x));
            assert_eq!(fixed_rest_to_int(x), ref_FIXED_REST_TO_INT(x));
            if x <= i32::MAX - 0x8000 {
                assert_eq!(round_fixed_to_int(x), ref_ROUND_FIXED_TO_INT(x), "x={x}");
            }
        }
    }
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn p_quick_floor(d in any_f64()) {
        prop_assert_eq!(quick_floor(d), unsafe { ref_QuickFloor(d) }, "d={:?}", d);
    }
    #[test]
    fn p_quick_floor_word(d in any_f64()) {
        // C contract is 0..65535.0; outside it both sides are still deterministic integer ops
        prop_assert_eq!(quick_floor_word(d), unsafe { ref_QuickFloorWord(d) }, "d={:?}", d);
    }
    #[test]
    fn p_quick_saturate_word(d in any_f64()) {
        prop_assert_eq!(quick_saturate_word(d), unsafe { ref_QuickSaturateWord(d) }, "d={:?}", d);
    }
    #[test]
    fn p_to_fixed_domain(a in -(1i32 << 30)..(1i32 << 30)) {
        prop_assert_eq!(to_fixed_domain(a), unsafe { ref_ToFixedDomain(a) });
    }
    #[test]
    fn p_from_fixed_domain(a in -(1i32 << 30)..(1i32 << 30)) {
        prop_assert_eq!(from_fixed_domain(a), unsafe { ref_FromFixedDomain(a) });
    }
    #[test]
    fn p_fixed_macros(x in (i32::MIN..=i32::MAX - 0x8000)) {
        unsafe {
            prop_assert_eq!(fixed_to_int(x), ref_FIXED_TO_INT(x));
            prop_assert_eq!(fixed_rest_to_int(x), ref_FIXED_REST_TO_INT(x));
            prop_assert_eq!(round_fixed_to_int(x), ref_ROUND_FIXED_TO_INT(x));
        }
    }
    #[test]
    fn p_align_long(x in 0u32..=u32::MAX - 3) {
        prop_assert_eq!(align_long(x as usize) as u32, unsafe { ref_ALIGNLONG(x) });
    }
    #[test]
    fn p_endian(w in any::<u32>(), q in any::<u64>()) {
        unsafe {
            prop_assert_eq!(adjust_endianess32(w), _cmsAdjustEndianess32(w));
            prop_assert_eq!(adjust_endianess64(q), ref_AdjustEndianess64(q));
        }
    }
    #[test]
    fn p_s15f16(fix in any::<i32>(), v in -32768.0f64..32767.0, b in any::<u64>()) {
        unsafe {
            prop_assert_eq!(s15f16_to_double(fix).to_bits(), _cms15Fixed16toDouble(fix).to_bits());
            prop_assert_eq!(double_to_s15f16(v), _cmsDoubleTo15Fixed16(v), "v={:?}", v);
            // in-range random bit patterns (|x| < 32768)
            let w = f64::from_bits(b);
            if w.abs() < 32767.0 {
                prop_assert_eq!(double_to_s15f16(w), _cmsDoubleTo15Fixed16(w), "w={:?}", w);
            }
            // exact half-way and neighbours
            let h = (fix as f64) / 65536.0 + 1.0 / 131072.0;
            if h.abs() < 32767.0 {
                prop_assert_eq!(double_to_s15f16(h), _cmsDoubleTo15Fixed16(h), "h={:?}", h);
            }
            prop_assert_eq!(double_to_u8f8(v.clamp(-127.0, 127.0)), _cmsDoubleTo8Fixed8(v.clamp(-127.0, 127.0)));
        }
    }
    #[test]
    fn p_quantize(i in 0.0f64..70000.0, max in 2u32..100_000) {
        prop_assert_eq!(quantize_val(i, max), unsafe { _cmsQuantizeVal(i, max) });
    }
    #[test]
    fn p_lerp(a in 0i32..=65536, l in 0i32..=65535, h in 0i32..=65535) {
        prop_assert_eq!(lerp_u16(a, l, h), unsafe { ref_LinearInterp(a, l, h) });
    }
    #[test]
    fn p_fclamp(b in any::<u32>(), x in -2.0f32..2.0) {
        for v in [f32::from_bits(b), x, 1.0e-9, 0.0, 1.0, f32::NAN] {
            prop_assert_eq!(fclamp(v).to_bits(), unsafe { ref_fclamp(v) }.to_bits(), "v={:?}", v);
        }
    }
    #[test]
    fn p_float_to_16(v in prop::collection::vec(prop_oneof![any::<u32>().prop_map(f32::from_bits), -0.5f32..1.5], 1..16)) {
        let n = v.len();
        let mut r = vec![0u16; n];
        let mut c = vec![0u16; n];
        from_float_to_16(&v, &mut r, n);
        unsafe { ref_FromFloatTo16(v.as_ptr(), c.as_mut_ptr(), n as u32) };
        prop_assert_eq!(r, c);
    }
}

#[test]
fn from_16_to_float_exhaustive() {
    let all: Vec<u16> = (0..=65535u16).collect();
    let mut r = vec![0f32; 65536];
    let mut c = vec![0f32; 65536];
    from_16_to_float(&all, &mut r, 65536);
    unsafe { ref_From16ToFloat(all.as_ptr(), c.as_mut_ptr(), 65536) };
    lcms_diff::assert_bits_eq!(r, c);
}

#[test]
fn from_float_to_16_all_u16_codes() {
    // every code /65535 and the half-way points around it, as the optimizers feed them
    let mut v = Vec::new();
    for k in 0..=65535u32 {
        let f = k as f32 / 65535.0;
        v.push(f);
        v.push(f32::from_bits(f.to_bits().wrapping_add(1)));
        v.push(f32::from_bits(f.to_bits().wrapping_sub(1)));
        v.push((k as f32 + 0.5) / 65535.0);
    }
    let mut r = vec![0u16; v.len()];
    let mut c = vec![0u16; v.len()];
    from_float_to_16(&v, &mut r, v.len());
    unsafe { ref_FromFloatTo16(v.as_ptr(), c.as_mut_ptr(), v.len() as u32) };
    lcms_diff::assert_bits_eq!(r, c);
}
