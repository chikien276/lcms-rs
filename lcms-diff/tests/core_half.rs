//! Differential tests: lcms_core::half vs `_cmsHalf2Float` / `_cmsFloat2Half` (src/cmshalf.c).
use lcms_core::half::{float_to_half, half_to_float};
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

extern "C" {
    fn _cmsHalf2Float(h: u16) -> f32;
    fn _cmsFloat2Half(f: f32) -> u16;
}

#[test]
fn half_to_float_all_65536() {
    for h in 0..=65535u16 {
        let (r, c) = (half_to_float(h), unsafe { _cmsHalf2Float(h) });
        assert_eq!(r.to_bits(), c.to_bits(), "h={h:#06x}");
    }
}

#[test]
fn float_to_half_every_exponent_and_top_mantissa() {
    // all sign/exponent combos (512) x all 2^13 high mantissa bits x a few low-bit patterns:
    // 512 * 8192 * 4 = 16.7M cases, covering every table row and every shifted-mantissa value
    for se in 0..512u32 {
        for hi in 0..8192u32 {
            for lo in [0u32, 0x1fff, 0x1000, 0x0001] {
                let bits = (se << 23) | (hi << 10) | (lo & 0x3ff);
                let f = f32::from_bits(bits);
                assert_eq!(float_to_half(f), unsafe { _cmsFloat2Half(f) }, "bits={bits:#010x}");
            }
        }
    }
}

#[test]
fn float_to_half_roundtrip_of_all_halves() {
    for h in 0..=65535u16 {
        let f = unsafe { _cmsHalf2Float(h) };
        assert_eq!(float_to_half(f), unsafe { _cmsFloat2Half(f) }, "h={h:#06x}");
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn p_float_to_half_any_bits(b in any::<u32>()) {
        let f = f32::from_bits(b);
        prop_assert_eq!(float_to_half(f), unsafe { _cmsFloat2Half(f) }, "bits={:#010x}", b);
    }
    #[test]
    fn p_float_to_half_unit_range(f in -2.0f32..2.0) {
        prop_assert_eq!(float_to_half(f), unsafe { _cmsFloat2Half(f) });
    }
}
