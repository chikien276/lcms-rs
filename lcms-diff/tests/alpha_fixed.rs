//! Differential tests for unit test-alpha-fixed: the premultiplied-alpha conversions of `testbed/alpha_test.c`
//! (`lcms_core::alpha_ref`, imported as `rs`) against the unmodified C functions, compiled through
//! `c/shim_alpha_test.c`. Also `_cmsToFixedDomain` / `_cmsFromFixedDomain` (`lcms_core::fixed`) against the C
//! inlines through `c/shim_fixed.c`.
//!
//! Bit-exact everywhere. 8-bit domains are exhaustive (2^16 pairs). The 16-bit domain is exhaustive for the
//! alpha values the C `main()` scans (every 255th value plus edge values, all 65536 colour codes each). The full
//! 2^32 sweep is `#[ignore]` (nightly). proptest adds 10^5 random pairs.
use lcms_core::alpha_ref as rs;
use lcms_core::fixed::{from_fixed_domain, to_fixed_domain};
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

extern "C" {
    // testbed/alpha_test.c, compiled through c/shim_alpha_test.c
    fn to_premul8_float(rgb8: u8, a8: u8) -> u8;
    fn from_premul8_float(rgb8: u8, a8: u8) -> u8;
    fn to_premul16_float(rgb16: u16, a16: u16) -> u16;
    fn from_premul16_float(rgb16: u16, a16: u16) -> u16;
    fn to_premul16(rgb16: u16, a16: u16) -> u16;
    fn from_premul16(rgb16: u16, a16: u16) -> u16;
    fn to_premul8(rgb8: u8, a8: u8) -> u8;
    fn from_premul8(rgb8: u8, a8: u8) -> u8;
    // c/shim_fixed.c wrappers of the lcms2_internal.h inlines
    fn ref_ToFixedDomain(a: i32) -> i32;
    fn ref_FromFixedDomain(a: i32) -> i32;
}

/// The 16-bit alpha values the C `main()` scans (`a += 255`), plus edge values around the fixed-point
/// boundaries (0/1, 2, 254/256, 32767/32768/32769, 65534/65535).
fn alpha16_values() -> Vec<u16> {
    let mut v: Vec<u16> = (0..65536u32).step_by(255).map(|x| x as u16).collect();
    v.extend([1u16, 2, 254, 256, 32767, 32768, 32769, 65534]);
    v
}

/// Every colour code 0..=65535 for one alpha value, Rust (`rust`) against C (`c`), both bit for bit.
fn sweep16(a: u16, rust: fn(u16, u16) -> u16, c: unsafe extern "C" fn(u16, u16) -> u16) {
    let r: Vec<u16> = (0..65536u32).map(|g| rust(g as u16, a)).collect();
    let cc: Vec<u16> = (0..65536u32).map(|g| unsafe { c(g as u16, a) }).collect();
    assert_bits_eq!(r, cc);
}

/// Four 16-bit functions over every colour code, for one alpha value.
fn sweep16_all(a: u16) {
    sweep16(a, rs::to_premul16, to_premul16);
    sweep16(a, rs::from_premul16, from_premul16);
    sweep16(a, rs::to_premul16_float, to_premul16_float);
    sweep16(a, rs::from_premul16_float, from_premul16_float);
}

/// C: `dif8to`, `dif8from` and the `*_float` 8-bit functions: all 256 x 256 pairs, all four functions.
#[test]
fn premul8_exhaustive_bit_exact() {
    let mut r = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    let mut c = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for a in 0..256u32 {
        for g in 0..256u32 {
            let (g, a) = (g as u8, a as u8);
            r[0].push(rs::to_premul8(g, a));
            c[0].push(unsafe { to_premul8(g, a) });
            r[1].push(rs::from_premul8(g, a));
            c[1].push(unsafe { from_premul8(g, a) });
            r[2].push(rs::to_premul8_float(g, a));
            c[2].push(unsafe { to_premul8_float(g, a) });
            r[3].push(rs::from_premul8_float(g, a));
            c[3].push(unsafe { from_premul8_float(g, a) });
        }
    }
    for k in 0..4 {
        assert_bits_eq!(r[k], c[k]);
    }
}

/// C: `dif16to` and `dif16from` domain (alpha = 0, 255, 510, ..., 65535, plus edges), every colour code.
#[test]
fn premul16_scan_domain_bit_exact() {
    for a in alpha16_values() {
        sweep16_all(a);
    }
}

/// Full 2^32 sweep of the four 16-bit functions. Heavy: nightly only.
#[test]
#[ignore = "exhaustive 2^32 16-bit sweep, nightly"]
fn premul16_exhaustive_bit_exact() {
    for a in 0..=65535u16 {
        sweep16_all(a);
    }
}

/// C: `toFixedDomain` (every 16-bit value) and `fromFixedDomain` (0..=65536), bit-exact.
#[test]
fn fixed_domain_bit_exact() {
    let to_r: Vec<i32> = (0..65536i32).map(to_fixed_domain).collect();
    let to_c: Vec<i32> = (0..65536i32).map(|g| unsafe { ref_ToFixedDomain(g) }).collect();
    assert_bits_eq!(to_r, to_c);

    let from_r: Vec<i32> = (0..=65536i32).map(from_fixed_domain).collect();
    let from_c: Vec<i32> = (0..=65536i32).map(|g| unsafe { ref_FromFixedDomain(g) }).collect();
    assert_bits_eq!(from_r, from_c);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100_000))]

    /// Random 16-bit pairs through all four 16-bit functions.
    #[test]
    fn premul16_random_bit_exact(g in any::<u16>(), a in any::<u16>()) {
        prop_assert_eq!(rs::to_premul16(g, a), unsafe { to_premul16(g, a) });
        prop_assert_eq!(rs::from_premul16(g, a), unsafe { from_premul16(g, a) });
        prop_assert_eq!(rs::to_premul16_float(g, a), unsafe { to_premul16_float(g, a) });
        prop_assert_eq!(rs::from_premul16_float(g, a), unsafe { from_premul16_float(g, a) });
    }
}
