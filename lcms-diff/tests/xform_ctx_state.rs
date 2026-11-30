//! xform-ctx-state differential tests: `PixelSize` (src/cmsxform.c, via c/shim_xform.c), alarm codes and observer
//! adaptation state through the THR API (src/cmsxform.c), against `lcms_core::xform::state` and `Context`.
//!
//! The transform accessors (`cmsGetTransform*`) need a transform on both sides. The Rust side is `Transform::new`
//! (unit xform-create), so their differential test is added with that unit.
use lcms_core::format::PixelFormat;
use lcms_core::xform::state::pixel_size;
use lcms_core::Context;
use lcms_diff::ffi::*;
use proptest::prelude::*;

fn c_alarm(c: cmsContext) -> [u16; 16] {
    let mut a = [0u16; 16];
    unsafe { cmsGetAlarmCodesTHR(c, a.as_mut_ptr()) };
    a
}

#[test]
fn pixel_size_matches_c_exhaustive_low_bits() {
    // PixelSize depends only on T_BYTES (bits 0..2). Check all eight values with 4096 varied high-bit patterns.
    for k in 0..4096u32 {
        let hi = k.wrapping_mul(0x9E37_79B9) & !7;
        for b in 0..8u32 {
            let fmt = hi | b;
            assert_eq!(pixel_size(PixelFormat(fmt)), unsafe { ref_PixelSize(fmt) }, "fmt={fmt:#010x}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    #[test]
    fn pixel_size_matches_c_random(fmt in any::<u32>()) {
        prop_assert_eq!(pixel_size(PixelFormat(fmt)), unsafe { ref_PixelSize(fmt) });
    }
}

#[test]
fn defaults_match_c() {
    unsafe {
        let c = cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut());
        let r = Context::new();
        assert_eq!(c_alarm(c), r.alarm_codes());
        assert_eq!(c_alarm(c)[..4], [0x7F00, 0x7F00, 0x7F00, 0]);
        assert_eq!(cmsSetAdaptationStateTHR(c, -1.0).to_bits(), 1.0f64.to_bits());
        assert_eq!(r.set_adaptation_state(-1.0).to_bits(), 1.0f64.to_bits());
        cmsDeleteContext(c);
    }
}

#[test]
fn adaptation_state_edge_values_match_c() {
    // NaN and negatives are not stored (d >= 0.0 is false). -0.0 is stored. Each call returns the previous value.
    let edges = [
        0.0,
        -0.0,
        1.0,
        -1.0,
        0.5,
        f64::NAN,
        -f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MIN_POSITIVE,
        5e-324,
        -5e-324,
        2.5,
        -0.5,
    ];
    unsafe {
        let c = cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut());
        let r = Context::new();
        for d in edges {
            let cv = cmsSetAdaptationStateTHR(c, d);
            let rv = r.set_adaptation_state(d);
            assert_eq!(cv.to_bits(), rv.to_bits(), "d={d:?}");
        }
        let cq = cmsSetAdaptationStateTHR(c, -1.0);
        assert_eq!(cq.to_bits(), r.set_adaptation_state(-1.0).to_bits());
        cmsDeleteContext(c);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn alarm_codes_roundtrip_match_c(
        codes in prop::array::uniform16(any::<u16>()),
        other in prop::array::uniform16(any::<u16>()),
    ) {
        unsafe {
            let c = cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut());
            let r = Context::new();
            cmsSetAlarmCodesTHR(c, codes.as_ptr());
            r.set_alarm_codes(&codes);
            prop_assert_eq!(c_alarm(c), r.alarm_codes());
            prop_assert_eq!(c_alarm(c), codes);
            cmsSetAlarmCodesTHR(c, other.as_ptr());
            r.set_alarm_codes(&other);
            prop_assert_eq!(c_alarm(c), r.alarm_codes());
            cmsDeleteContext(c);
        }
    }

    #[test]
    fn adaptation_state_sequence_matches_c(bits in prop::collection::vec(any::<u64>(), 1..12)) {
        unsafe {
            let c = cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut());
            let r = Context::new();
            for b in bits {
                let d = f64::from_bits(b);
                let cv = cmsSetAdaptationStateTHR(c, d);
                let rv = r.set_adaptation_state(d);
                prop_assert_eq!(cv.to_bits(), rv.to_bits());
            }
            let cq = cmsSetAdaptationStateTHR(c, -1.0);
            prop_assert_eq!(cq.to_bits(), r.set_adaptation_state(-1.0).to_bits());
            cmsDeleteContext(c);
        }
    }
}
