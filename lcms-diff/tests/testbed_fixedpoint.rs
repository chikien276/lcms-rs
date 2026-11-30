//! Differential tests for the testbed fixed-point checks (unit `test-fixedpoint`).
//!
//! Drives `lcms_core::fixed` and the C reference with the exact inputs of `testbed/testcms2.c`
//! (`CheckFixedPoint15_16`, `CheckFixedPoint8_8`, `CheckD50Roundtrip`, `CheckQuickFloor`,
//! `CheckQuickFloorWord`) and with sweeps over their domains. Comparisons are bit for bit.
use lcms_core::fixed::*;
use lcms_core::types::{D50X, D50Y, D50Z};
use lcms_diff::assert_bits_eq;

extern "C" {
    // cmsplugin.c (exported, non-static)
    fn _cmsDoubleTo15Fixed16(v: f64) -> i32;
    fn _cms15Fixed16toDouble(v: i32) -> f64;
    fn _cmsDoubleTo8Fixed8(v: f64) -> u16;
    fn _cms8Fixed8toDouble(w: u16) -> f64;
    // lcms-diff/c/shim_fixed.c wrappers of lcms2_internal.h inline helpers
    fn ref_QuickFloor(v: f64) -> i32;
    fn ref_QuickFloorWord(v: f64) -> u16;
}

fn c_d15_16(v: f64) -> i32 {
    unsafe { _cmsDoubleTo15Fixed16(v) }
}
fn c_15_16_to_d(v: i32) -> f64 {
    unsafe { _cms15Fixed16toDouble(v) }
}
fn c_d8_8(v: f64) -> u16 {
    unsafe { _cmsDoubleTo8Fixed8(v) }
}
fn c_8_8_to_d(w: u16) -> f64 {
    unsafe { _cms8Fixed8toDouble(w) }
}

/// Every input of the testbed 15.16 and 8.8 checks, plus the D50 constants and their rounded forms.
const CHECK_INPUTS_15_16: [f64; 11] = [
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
];
const CHECK_INPUTS_8_8: [f64; 6] =
    [1.0, 2.0, 1.23456, 0.99999, 0.1234567890123456789099999, 255.1234567890123456789099999];

#[test]
fn testcms2_15_16_inputs_bit_exact() {
    let mut inputs: Vec<f64> = CHECK_INPUTS_15_16.to_vec();
    inputs.extend([D50X, D50Y, D50Z, 0.96420288, 0.82490540, -0.0, 0.0]);
    for d in inputs {
        let r = double_to_s15f16(d);
        let c = c_d15_16(d);
        assert_eq!(r, c, "d={d:?}");
        assert_eq!(s15f16_to_double(r).to_bits(), c_15_16_to_d(c).to_bits(), "fix={r}");
    }
}

#[test]
fn testcms2_8_8_inputs_bit_exact() {
    for d in CHECK_INPUTS_8_8 {
        let r = double_to_u8f8(d);
        let c = c_d8_8(d);
        assert_eq!(r, c, "d={d:?}");
        assert_eq!(u8f8_to_double(r).to_bits(), c_8_8_to_d(c).to_bits(), "w={r}");
    }
}

/// Dense 15.16 sweep over the whole encodeable range (about 1M codes, with 3 offsets around each
/// half-way point). Stays inside +-32767 so the C out-of-range cast (UB) is never exercised.
#[test]
fn fixed15_16_grid_sweep_bit_exact() {
    let lo = -(32767i64 * 65536);
    let hi = 32767i64 * 65536;
    let mut rust_codes = Vec::new();
    let mut c_codes = Vec::new();
    let mut rust_back = Vec::new();
    let mut c_back = Vec::new();
    let mut k = lo;
    while k < hi {
        let base = k as f64 / 65536.0;
        for off in [0.0, 1.0 / 131072.0, -1.0 / 131072.0] {
            let d = base + off;
            let r = double_to_s15f16(d);
            let c = c_d15_16(d);
            rust_codes.push(r as u32);
            c_codes.push(c as u32);
            rust_back.push(s15f16_to_double(r));
            c_back.push(c_15_16_to_d(c));
        }
        k += 4099;
    }
    assert_bits_eq!(rust_codes, c_codes);
    assert_bits_eq!(rust_back, c_back);
}

/// 8.8 codes and their decision boundaries, over the full u16 range of the encoded value.
#[test]
fn fixed8_8_grid_sweep_bit_exact() {
    let mut rust = Vec::new();
    let mut c = Vec::new();
    for w in 0..=65535u32 {
        for off in [0.0, 1.0 / 512.0, -1.0 / 512.0] {
            // w/256 spans 0..255.996; with the +-1/512 offsets it stays inside the 8.8 domain
            let v = w as f64 / 256.0 + off;
            rust.push(double_to_u8f8(v));
            c.push(c_d8_8(v));
        }
    }
    assert_bits_eq!(rust, c);
}

/// C: `CheckQuickFloor` inputs.
#[test]
fn quick_floor_testcms2_inputs_bit_exact() {
    for d in [1.234, 32767.234, -1.234, -32767.1] {
        assert_eq!(quick_floor(d), unsafe { ref_QuickFloor(d) }, "d={d:?}");
    }
}

/// C: `CheckQuickFloorWord` over every word, at the testbed offset and at the rounding boundaries.
#[test]
fn quick_floor_word_all_words_bit_exact() {
    let mut rust = Vec::new();
    let mut c = Vec::new();
    for i in 0..65535u32 {
        for off in [0.1234, 0.0, 0.5, 1.0 - 1.0 / 131072.0, 1.0 / 131072.0] {
            let d = i as f64 + off;
            rust.push(quick_floor_word(d));
            c.push(unsafe { ref_QuickFloorWord(d) });
        }
    }
    assert_bits_eq!(rust, c);
}

/// The D50 check: the 15.16 round trip of the library constants and of the rounded literals is
/// bit-identical to the C round trip (so the Euclidean error is identical too).
#[test]
fn d50_roundtrip_bit_exact() {
    for xyz in [[D50X, D50Y, D50Z], [0.96420288, 1.0, 0.82490540]] {
        for v in xyz {
            let r = s15f16_to_double(double_to_s15f16(v));
            let c = c_15_16_to_d(c_d15_16(v));
            assert_eq!(r.to_bits(), c.to_bits(), "v={v:?}");
        }
    }
}
