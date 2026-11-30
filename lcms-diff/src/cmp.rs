//! Comparison helpers: bit-exact, ulp, byte diff with first-mismatch report.
use core::fmt::Debug;

/// Types comparable by bit pattern.
pub trait Bits: Copy + Debug {
    type U: Copy + PartialEq + core::fmt::LowerHex;
    fn bits(self) -> Self::U;
    /// Monotonic integer key (for ulp distance).
    fn ordered(self) -> i64;
}
macro_rules! int_bits { ($($t:ty),*) => {$(impl Bits for $t { type U=$t; fn bits(self)->$t{self} fn ordered(self)->i64{self as i64} })*}; }
int_bits!(u8, u16, u32, i32);
impl Bits for f32 {
    type U = u32;
    fn bits(self) -> u32 {
        self.to_bits()
    }
    fn ordered(self) -> i64 {
        let b = self.to_bits() as i32;
        (if b < 0 { i32::MIN.wrapping_sub(b) } else { b }) as i64
    }
}
impl Bits for f64 {
    type U = u64;
    fn bits(self) -> u64 {
        self.to_bits()
    }
    fn ordered(self) -> i64 {
        let b = self.to_bits() as i64;
        if b < 0 {
            i64::MIN.wrapping_sub(b)
        } else {
            b
        }
    }
}

/// First index where `a` and `b` differ bitwise (or length mismatch -> min len).
pub fn first_mismatch<T: Bits>(a: &[T], b: &[T]) -> Option<usize> {
    if let Some(i) = a.iter().zip(b).position(|(x, y)| x.bits() != y.bits()) {
        return Some(i);
    }
    (a.len() != b.len()).then(|| a.len().min(b.len()))
}

/// Hex dump of a window of `s` around `i`.
pub fn hex_window<T: Bits>(s: &[T], i: usize) -> String {
    let lo = i.saturating_sub(4);
    let hi = (i + 5).min(s.len());
    let mut out = format!("[{lo}..{hi}]");
    for (k, v) in s[lo..hi].iter().enumerate() {
        let mark = if lo + k == i { '*' } else { ' ' };
        out += &format!(" {mark}{:#x}", v.bits());
    }
    out
}

/// Report of the first mismatch, or `Ok(())`.
pub fn bits_eq<T: Bits>(rust: &[T], c: &[T]) -> Result<(), String> {
    match first_mismatch(rust, c) {
        None => Ok(()),
        Some(i) => Err(format!(
            "first mismatch at index {i} (len rust={} c={})\n  rust: {}\n  c:    {}\n  rust value {:?} vs c value {:?}",
            rust.len(), c.len(), hex_window(rust, i.min(rust.len().saturating_sub(1))),
            hex_window(c, i.min(c.len().saturating_sub(1))),
            rust.get(i), c.get(i)
        )),
    }
}

/// Distance in representable values (0 = identical; NaNs only equal if bit-identical).
pub fn ulp_diff<T: Bits>(a: T, b: T) -> u64 {
    if a.bits() == b.bits() {
        0
    } else {
        ((a.ordered() as i128) - (b.ordered() as i128)).unsigned_abs() as u64
    }
}

/// Byte slices diff with offset of the first mismatch and a hexdump window.
pub fn bytes_eq(rust: &[u8], c: &[u8]) -> Result<(), String> {
    bits_eq(rust, c)
}

/// `assert_bits_eq!(rust_slice, c_slice)` – panics with the first mismatching index and hex dumps.
#[macro_export]
macro_rules! assert_bits_eq {
    ($rust:expr, $c:expr) => {
        if let Err(e) = $crate::cmp::bits_eq(&$rust[..], &$c[..]) {
            panic!("assert_bits_eq failed: {}", e);
        }
    };
}

/// `assert_ulps!(a, b, n)` – ONLY for documented FIDELITY exceptions.
#[macro_export]
macro_rules! assert_ulps {
    ($a:expr, $b:expr, $n:expr) => {{
        let d = $crate::cmp::ulp_diff($a, $b);
        assert!(d <= $n as u64, "assert_ulps failed: {:?} vs {:?} differ by {} ulps (max {})", $a, $b, d, $n);
    }};
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mismatch_report() {
        assert!(bits_eq(&[1u16, 2, 3], &[1, 2, 3]).is_ok());
        let e = bits_eq(&[1u16, 2, 3], &[1, 9, 3]).unwrap_err();
        assert!(e.contains("index 1"), "{e}");
        assert_eq!(first_mismatch(&[1u8, 2], &[1u8]), Some(1));
    }
    #[test]
    fn ulps() {
        assert_eq!(ulp_diff(1.0f32, f32::from_bits(1.0f32.to_bits() + 3)), 3);
        assert_eq!(ulp_diff(0.0f64, -0.0f64), 0);
        assert_eq!(ulp_diff(-1.0f64, f64::from_bits((-1.0f64).to_bits() + 2)), 2);
        assert_ulps!(1.0f32, f32::from_bits(1.0f32.to_bits() + 1), 1);
    }
    #[test]
    #[should_panic(expected = "first mismatch")]
    fn macro_panics() {
        assert_bits_eq!([1u8, 2], [1u8, 3]);
    }
}
