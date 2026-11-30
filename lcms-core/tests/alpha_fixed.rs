//! Testbed port of `testbed/alpha_test.c` (unit test-alpha-fixed).
//!
//! The C `main()` only prints. Its output is captured in `golden/alpha_test_stdout.txt` (the unmodified C
//! program compiled with `cc -O2 -std=c99 -ffp-contract=off`). The Rust functions below reproduce the same
//! scans, so the printed numbers must match exactly. Bit-exact differential checks against the C functions
//! live in `lcms-diff/tests/alpha_fixed.rs`.
//!
//! The float oracles are the C `*_float` functions, the fixed ones are the integer `to_premul*` / `from_premul*`
//! (both in `lcms_core::alpha_ref`). Float and fixed results are expected to differ by one LSB in places; the
//! test records the maximum differences and does not "fix" them.
use lcms_core::alpha_ref::*;
use lcms_core::fixed::{from_fixed_domain, to_fixed_domain};
use std::fmt::Write;

/// Golden output of the unmodified C `alpha_test` program.
const GOLDEN: &str = include_str!("golden/alpha_test_stdout.txt");

/// (max, value of the float version, value of the fixed version, a, g). `a` and `g` are only meaningful for
/// the scans whose C printf reports them.
#[derive(Default, Debug, PartialEq, Eq)]
struct Scan {
    max: i32,
    max1: i32,
    max2: i32,
    maxa: i32,
    maxg: i32,
}

/// Shared scan loop: `a` runs over `a_values`, `g` over `0..g_n`, both in C order. Keeps the first
/// strictly-larger difference, as the C code does.
fn scan<F: Fn(u32, u32) -> (i32, i32)>(a_values: &[u32], g_n: u32, f: F) -> Scan {
    let mut s = Scan::default();
    for &a in a_values {
        for g in 0..g_n {
            let (pre, pre1) = f(g, a);
            if pre != pre1 {
                let dif = (pre - pre1).abs();
                if dif > s.max {
                    s.max = dif;
                    s.max1 = pre;
                    s.max2 = pre1;
                    s.maxa = a as i32;
                    s.maxg = g as i32;
                }
            }
        }
    }
    s
}

/// The `a` values of `dif16to` / `dif16from`: 0, 255, 510, ..., 65535.
fn a16_values() -> Vec<u32> {
    (0..65536u32).step_by(255).collect()
}

fn a8_values() -> Vec<u32> {
    (0..256u32).collect()
}

/// C: `dif8from`. Prints the maxima with `a` and `g`.
fn dif8from() -> String {
    let s = scan(&a8_values(), 256, |g, a| {
        (from_premul8_float(g as u8, a as u8) as i32, from_premul8(g as u8, a as u8) as i32)
    });
    format!(
        "Premul FROM8 diff\nError max={} on pre:{} pre1:{} (a:{} g:{})\n",
        s.max, s.max1, s.max2, s.maxa, s.maxg
    )
}

/// C: `dif8to`. Prints the maxima only.
fn dif8to() -> String {
    let s = scan(&a8_values(), 256, |g, a| {
        (to_premul8_float(g as u8, a as u8) as i32, to_premul8(g as u8, a as u8) as i32)
    });
    format!("Premul TO8 diff\nError max={} on pre:{} pre1:{}\n", s.max, s.max1, s.max2)
}

/// C: `dif16from`. Prints the maxima with `a` and `g`.
fn dif16from() -> String {
    let s = scan(&a16_values(), 65536, |g, a| {
        (from_premul16_float(g as u16, a as u16) as i32, from_premul16(g as u16, a as u16) as i32)
    });
    format!(
        "Premul FROM diff\nError max={} on pre:{} pre1:{} (a:{} g:{})\n",
        s.max, s.max1, s.max2, s.maxa, s.maxg
    )
}

/// C: `dif16to`. Prints the maxima only.
fn dif16to() -> String {
    let s = scan(&a16_values(), 65536, |g, a| {
        (to_premul16_float(g as u16, a as u16) as i32, to_premul16(g as u16, a as u16) as i32)
    });
    format!("Premul TO diff\nError max={} on pre:{} pre1:{}\n", s.max, s.max1, s.max2)
}

/// C: `toFixedDomain`. Prints one line per mismatch against `round(g / 65535 * 65536)`.
fn to_fixed_domain_report() -> String {
    let mut out = String::new();
    for g in 0..65536i32 {
        let a = to_fixed_domain(g) as u32;
        let b = libm::round((g as f64 / 65535.0) * 65536.0) as u32;
        if a != b {
            writeln!(out, "{a} != {b}").unwrap();
        }
    }
    out
}

/// C: `fromFixedDomain`. Prints one line per mismatch against `round(g / 65536 * 65535)`.
fn from_fixed_domain_report() -> String {
    let mut out = String::new();
    for g in 0..=65536i32 {
        let a = from_fixed_domain(g) as u32;
        let b = libm::round((g as f64 / 65536.0) * 65535.0) as u32;
        if a != b {
            writeln!(out, "{a} != {b}").unwrap();
        }
    }
    out
}

/// The whole C `main()`, in order.
fn alpha_test_stdout() -> String {
    let mut out = String::new();
    out += &to_fixed_domain_report();
    out += &from_fixed_domain_report();
    out += &dif8from();
    out += &dif8to();
    out += &dif16from();
    out += &dif16to();
    out
}

/// C: `main` of testbed/alpha_test.c. Output must reproduce the captured C stdout byte for byte.
#[test]
fn alpha_test_golden_stdout() {
    assert_eq!(alpha_test_stdout(), GOLDEN);
}

/// C: `toFixedDomain` and `fromFixedDomain` print nothing (every value matches the round-based reference).
#[test]
fn fixed_domain_matches_round_reference() {
    assert_eq!(to_fixed_domain_report(), "");
    assert_eq!(from_fixed_domain_report(), "");
}

/// Hand-computed values of the fixed functions, plus the zero-alpha and full-alpha identities.
#[test]
fn fixed_premul_hand_values() {
    // alpha 0 returns the input unchanged (both directions, both depths).
    assert_eq!(to_premul8(77, 0), 77);
    assert_eq!(from_premul8(77, 0), 77);
    assert_eq!(to_premul16(0xBEEF, 0), 0xBEEF);
    assert_eq!(from_premul16(0xBEEF, 0), 0xBEEF);

    // alpha 255 / 65535 means opaque: the fixed factor is exactly 1.0 (0x10000) and the round trip is exact.
    assert_eq!(to_fixed_domain(65535), 65536);
    assert_eq!(to_fixed_domain(255 * 257), 65536); // 255 * 257 == 65535
    for v in 0..=255u8 {
        assert_eq!(to_premul8(v, 255), v);
        assert_eq!(from_premul8(v, 255), v);
    }
    for v in [0u16, 1, 2, 255, 256, 32767, 32768, 65534, 65535] {
        assert_eq!(to_premul16(v, 65535), v);
        assert_eq!(from_premul16(v, 65535), v);
    }

    // Half alpha: 100 * 0.5 = 50 (fixed: a8 = 128 widens to 0x8080, factor 32897, (100 * 32897 + 0x8000) >> 16 = 50).
    assert_eq!(to_premul8(100, 128), 50);
    // 200 / 0.5 would be 400, which clamps to 255.
    assert_eq!(from_premul8(200, 128), 255);
    // from_premul16 truncates (no rounding): factor 32769, (1000 << 16) / 32769 = 1999; the float version rounds 1999.97 to 2000.
    assert_eq!(from_premul16(1000, 32768), 1999);
    assert_eq!(from_premul16_float(1000, 32768), 2000);
}

/// Float oracles: sanity values and the clamp in the `from_*` direction.
#[test]
fn float_premul_hand_values() {
    assert_eq!(to_premul8_float(100, 128), 50); // 100 * 128/255 = 50.196 -> 50
    assert_eq!(to_premul8_float(255, 128), 128); // 255 * 128/255 = 128 exactly
    assert_eq!(from_premul8_float(200, 128), 255); // 200 * 255/128 = 398 -> clamped to 255
    assert_eq!(from_premul8_float(0, 1), 0);
    assert_eq!(to_premul16_float(65535, 1), 1);
    assert_eq!(from_premul16_float(65535, 65535), 65535);
    assert_eq!(from_premul16_float(40000, 65535), 40000);
    assert_eq!(to_premul16_float(0, 0), 0);
    assert_eq!(from_premul16_float(60000, 30000), 65535); // clamped
}

/// The fixed and float versions agree to within one LSB for 8-bit (the C maxima are 1, see golden).
#[test]
fn fixed_vs_float_8bit_within_one_lsb() {
    for a in 0..256u32 {
        for g in 0..256u32 {
            let d = to_premul8(g as u8, a as u8) as i32 - to_premul8_float(g as u8, a as u8) as i32;
            assert!(d.abs() <= 1, "to  g={g} a={a}");
            let d = from_premul8(g as u8, a as u8) as i32 - from_premul8_float(g as u8, a as u8) as i32;
            assert!(d.abs() <= 1, "from g={g} a={a}");
        }
    }
}

/// Maximum float/fixed difference over 16-bit (documented in the golden file as 1 and 2). Cheap enough to run on
/// every release test run: 257 alpha values times 65536 codes.
#[test]
fn fixed_vs_float_16bit_bounds() {
    let mut max_to = 0i32;
    let mut max_from = 0i32;
    for a in a16_values() {
        for g in 0..65536u32 {
            let d = to_premul16(g as u16, a as u16) as i32 - to_premul16_float(g as u16, a as u16) as i32;
            max_to = max_to.max(d.abs());
            let d = from_premul16(g as u16, a as u16) as i32 - from_premul16_float(g as u16, a as u16) as i32;
            max_from = max_from.max(d.abs());
        }
    }
    assert_eq!((max_to, max_from), (1, 2));
}
