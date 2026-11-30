//! Testbed port, fixed-point part (unit `test-fixedpoint`).
//!
//! C: `testbed/testcms2.c` lines 891-994 (`TestSingleFixed15_16`, `CheckFixedPoint15_16`,
//! `TestSingleFixed8_8`, `CheckFixedPoint8_8`, `CheckD50Roundtrip`) and lines 792-825
//! (`CheckQuickFloor`, `CheckQuickFloorWord`). Spec: `port/analysis/testcms2-a.md` sections 2, 4.1, 4.2.
//!
//! The C `Die()` calls in the quick-floor checks become `Err` (the check fails with the same text).
//! Bit-exact comparison against the C functions lives in `lcms-diff/tests/testbed_fixedpoint.rs`.
mod common;

use common::*;
use lcms_core::fixed::{
    double_to_s15f16, double_to_u8f8, quick_floor, quick_floor_word, s15f16_to_double, u8f8_to_double,
};
use lcms_core::math;
use lcms_core::types::{D50X, D50Y, D50Z};

// ---------------------------------------------------------------------------------------------
// 15.16 and 8.8 representation

/// C: `TestSingleFixed15_16`. Returns the C boolean `Error <= FIXED_PRECISION_15_16`, so a NaN
/// error fails here (unlike `IsGoodVal`, which lets NaN pass).
fn test_single_fixed15_16(d: f64) -> TestResult {
    let f = double_to_s15f16(d);
    let round_trip = s15f16_to_double(f);
    let error = math::fabs(d - round_trip);
    if error <= FIXED_PRECISION_15_16 {
        Ok(())
    } else {
        Err(format!("15.16 round trip of {d:?}: error {error:e} > {FIXED_PRECISION_15_16:e}"))
    }
}

/// C: `CheckFixedPoint15_16`
#[test]
fn fixed_point_15_16() {
    check("Fixed point 15.16 representation", |_h| {
        for d in [
            1.0,
            2.0,
            1.23456,
            0.99999,
            0.1234567890123456789099999,
            -1.0,
            -2.0,
            -1.23456,
            -1.1234567890123456789099999,
            32767.1234567890123456789099999,
            -32767.1234567890123456789099999,
        ] {
            test_single_fixed15_16(d)?;
        }
        Ok(())
    });
}

/// C: `TestSingleFixed8_8`. Same `<=` semantics as [`test_single_fixed15_16`].
fn test_single_fixed8_8(d: f64) -> TestResult {
    let f = double_to_u8f8(d);
    let round_trip = u8f8_to_double(f);
    let error = math::fabs(d - round_trip);
    if error <= FIXED_PRECISION_8_8 {
        Ok(())
    } else {
        Err(format!("8.8 round trip of {d:?}: error {error:e} > {FIXED_PRECISION_8_8:e}"))
    }
}

/// C: `CheckFixedPoint8_8`
#[test]
fn fixed_point_8_8() {
    check("Fixed point 8.8 representation", |_h| {
        for d in [1.0, 2.0, 1.23456, 0.99999, 0.1234567890123456789099999, 255.1234567890123456789099999] {
            test_single_fixed8_8(d)?;
        }
        Ok(())
    });
}

// ---------------------------------------------------------------------------------------------
// D50 constant

/// C: `CheckD50Roundtrip`. The Euclidean error of the 15.16 round trip must be at most 1e-5, for the
/// library constants and for the rounded literals.
#[test]
fn d50_roundtrip() {
    fn euclid_error(xyz: [f64; 3], round_trip: [f64; 3]) -> f64 {
        let dx = math::fabs(xyz[0] - round_trip[0]);
        let dy = math::fabs(xyz[1] - round_trip[1]);
        let dz = math::fabs(xyz[2] - round_trip[2]);
        math::sqrt(dx * dx + dy * dy + dz * dz)
    }
    fn round_trip15_16(xyz: [f64; 3]) -> [f64; 3] {
        xyz.map(|v| s15f16_to_double(double_to_s15f16(v)))
    }

    check("D50 roundtrip", |_h| {
        let d50 = [D50X, D50Y, D50Z];
        let euc = euclid_error(d50, round_trip15_16(d50));
        if euc > 1E-5 {
            return Err(format!("D50 roundtrip |err| > ({euc:.6}) "));
        }

        let d50_2 = [0.96420288, 1.0, 0.82490540];
        let euc = euclid_error(d50_2, round_trip15_16(d50_2));
        if euc > 1E-5 {
            return Err(format!("D50 roundtrip |err| > ({euc:.6}) "));
        }
        Ok(())
    });
}

// ---------------------------------------------------------------------------------------------
// Quick floor (the 2^36 * 1.5 magic number floor, `lcms_core::fixed::quick_floor`)

/// C: `CheckQuickFloor`
#[test]
fn quick_floor_basic() {
    check("quick floor", |_h| {
        if quick_floor(1.234) != 1
            || quick_floor(32767.234) != 32767
            || quick_floor(-1.234) != -2
            || quick_floor(-32767.1) != -32768
        {
            return Err("_cmsQuickFloor() does not work as expected".into());
        }
        Ok(())
    });
}

/// C: `CheckQuickFloorWord`. Every word `i` in `0..65535` must survive `i + 0.1234`.
#[test]
fn quick_floor_word_all_words() {
    check("quick floor word", |_h| {
        for i in 0..65535u32 {
            let got = quick_floor_word(i as f64 + 0.1234) as u32;
            if got != i {
                return Err(format!("_cmsQuickFloorWord({i} + 0.1234) = {got}, expected {i}"));
            }
        }
        Ok(())
    });
}
