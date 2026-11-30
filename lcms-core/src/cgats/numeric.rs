//! cgats::numeric: real-number parsing of cmscgats.c (`xpow10`, `ReadReal`, `ParseFloatNumber`).
//!
//! FIDELITY: digits are accumulated in f64 exactly as in C (never `str::parse`), and `pow` goes
//! through the libm shim. Unit: cgats-numeric.

use crate::math;

/// Character cursor abstraction over the C `it8->ch` / `NextCh(it8)` pair, so `read_real` can be
/// driven by the lexer (owned by another unit). `ch` is a C `int`: negative/0 mean EOF.
pub trait CharCursor {
    /// Current character (`it8->ch`).
    fn ch(&self) -> i32;
    /// Advance (`NextCh`).
    fn next_ch(&mut self);
}

#[inline]
fn is_digit(c: i32) -> bool {
    (b'0' as i32..=b'9' as i32).contains(&c)
}

#[inline]
fn to_upper(c: i32) -> i32 {
    if (b'a' as i32..=b'z' as i32).contains(&c) {
        c - 32
    } else {
        c
    }
}

/// C `xpow10`: `pow(10, n)`.
pub fn xpow10(n: i32) -> f64 {
    math::pow(10.0, n as f64)
}

/// C `ReadReal(it8, inum)`: continue reading a real number after an integer prefix `inum`.
/// Returns the value (`it8->dnum`).
pub fn read_real<C: CharCursor>(c: &mut C, inum: i32) -> f64 {
    let mut dnum = inum as f64;

    while is_digit(c.ch()) {
        dnum = dnum * 10.0 + (c.ch() - b'0' as i32) as f64;
        c.next_ch();
    }

    if c.ch() == b'.' as i32 {
        let mut frac = 0.0f64;
        let mut prec: i32 = 0;
        c.next_ch();
        while is_digit(c.ch()) {
            frac = frac * 10.0 + (c.ch() - b'0' as i32) as f64;
            prec = prec.wrapping_add(1); // C int; overflow is UB there, unreachable in practice
            c.next_ch();
        }
        dnum += frac / xpow10(prec);
    }

    if to_upper(c.ch()) == b'E' as i32 {
        c.next_ch();
        let mut sgn: i32 = 1;
        if c.ch() == b'-' as i32 {
            sgn = -1;
            c.next_ch();
        } else if c.ch() == b'+' as i32 {
            sgn = 1;
            c.next_ch();
        }
        let mut e: i32 = 0;
        while is_digit(c.ch()) {
            let digit = c.ch() - b'0' as i32;
            if (e as f64) * 10.0 + (digit as f64) < 2147483647.0 {
                e = e * 10 + digit;
            }
            c.next_ch();
        }
        e *= sgn;
        dnum *= xpow10(e);
    }
    dnum
}

/// C `ParseFloatNumber`. `None` models `Buffer == NULL` (returns 0.0). Parsing stops at the
/// first byte that does not fit (trailing garbage ignored) or at an embedded NUL.
pub fn parse_float_number(buf: Option<&[u8]>) -> f64 {
    let Some(b) = buf else { return 0.0 };
    let mut i = 0usize;
    // C strings end at NUL; reading past the slice is treated the same.
    let at = |i: usize| -> u8 { b.get(i).copied().unwrap_or(0) };

    let mut dnum = 0.0f64;
    let mut sign: i32 = 1;

    if at(i) == b'-' || at(i) == b'+' {
        sign = if at(i) == b'-' { -1 } else { 1 };
        i += 1;
    }

    while at(i).is_ascii_digit() {
        dnum = dnum * 10.0 + (at(i) - b'0') as f64;
        i += 1;
    }

    if at(i) == b'.' {
        let mut frac = 0.0f64;
        let mut prec: i32 = 0;
        i += 1;
        while at(i).is_ascii_digit() {
            frac = frac * 10.0 + (at(i) - b'0') as f64;
            prec = prec.wrapping_add(1);
            i += 1;
        }
        dnum += frac / xpow10(prec);
    }

    if at(i) != 0 && at(i).to_ascii_uppercase() == b'E' {
        i += 1;
        let mut sgn: i32 = 1;
        if at(i) == b'-' {
            sgn = -1;
            i += 1;
        } else if at(i) == b'+' {
            sgn = 1;
            i += 1;
        }
        let mut e: i32 = 0;
        while at(i).is_ascii_digit() {
            let digit = (at(i) - b'0') as i32;
            if (e as f64) * 10.0 + (digit as f64) < 2147483647.0 {
                e = e * 10 + digit;
            }
            i += 1;
        }
        e *= sgn;
        dnum *= xpow10(e);
    }

    sign as f64 * dnum
}

/// Convenience for `&str` input.
pub fn parse_float_str(s: &str) -> f64 {
    parse_float_number(Some(s.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Cur<'a> {
        b: &'a [u8],
        p: usize,
    }
    impl CharCursor for Cur<'_> {
        fn ch(&self) -> i32 {
            self.b.get(self.p).map_or(-1, |&c| c as i32)
        }
        fn next_ch(&mut self) {
            self.p += 1;
        }
    }

    fn pf(s: &str) -> f64 {
        parse_float_str(s)
    }

    // Golden values captured from the C algorithm (gcc -O0 -ffp-contract=off, glibc pow)
    // are bit patterns; see port/progress/cgats-numeric.md.
    #[test]
    fn basic() {
        assert_eq!(pf("0"), 0.0);
        assert_eq!(pf("12"), 12.0);
        assert_eq!(pf("-12.5"), -12.5);
        assert_eq!(pf("+.5"), 0.5);
        assert_eq!(pf("."), 0.0);
        assert_eq!(pf("1e"), 1.0);
        assert_eq!(pf("34.00E+2"), 3400.0);
        assert_eq!(pf("1.5e-3").to_bits(), ((1.0 + 5.0 / 10.0) * xpow10(-3)).to_bits());
        assert_eq!(pf("12abc"), 12.0);
        assert!(pf("-0").is_sign_negative() && pf("-0") == 0.0);
        assert_eq!(parse_float_number(None), 0.0);
        assert_eq!(pf(""), 0.0);
    }

    #[test]
    fn exact_powers() {
        let mut p = 1.0f64;
        for n in 0..=22 {
            assert_eq!(xpow10(n), p);
            p *= 10.0;
        }
        assert_eq!(xpow10(-1), 0.1);
    }

    #[test]
    fn exponent_clamp() {
        // digits that would overflow i32 are ignored; e saturates at last value that fit
        assert!(pf("1e99999999999").is_infinite());
        assert_eq!(pf("1e-99999999999"), 0.0);
    }

    #[test]
    fn long_fraction_and_large() {
        // 30-digit fraction: prec > 22
        let v = pf("0.123456789012345678901234567890");
        assert!((v - 0.12345678901234568).abs() < 1e-16);
        assert_eq!(pf("4294967296"), 4294967296.0);
    }

    #[test]
    fn read_real_cursor() {
        // continues after integer prefix 12 (digit already consumed by the lexer)
        let mut c = Cur { b: b"34.5E1 x", p: 0 };
        let v = read_real(&mut c, 12);
        assert_eq!(v, (1234.0 + 5.0 / 10.0) * 10.0);
        assert_eq!(c.ch(), b' ' as i32);
        let mut c = Cur { b: b".25", p: 0 };
        assert_eq!(read_real(&mut c, 0), 0.25);
        let mut c = Cur { b: b"", p: 0 };
        assert_eq!(read_real(&mut c, 7), 7.0);
    }
}
