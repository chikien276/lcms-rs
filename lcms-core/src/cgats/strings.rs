//! cgats::strings: character classes, C-string helpers, path helpers and the integer parser of
//! `src/cmscgats.c`. Unit: cgats-charclass-strings.
//!
//! C: `isseparator`, `ismiddle`, `isidchar`, `isfirstidchar`, `StringAlloc`, `StringClear`, `StringAppend`,
//! `StringPtr`, `StringCat`, `isabsolutepath`, `BuildAbsolutePath`, `NoMeta`, `satoi`, and the `atoi` that
//! `satoi` calls.
//!
//! Replacements for the `string` arena type: it is a `Vec<u8>`. `StringClear` is `clear`, `StringAppend` is
//! `push`, `StringCat` is `extend_from_slice`, and `StringPtr` is [`string_ptr`], the bytes up to the first NUL.
//! The 10x growth, the arena and the allocation-failure path are gone.
//!
//! FIDELITY: the character classes are ASCII only, as in the C locale. C `isalnum`/`isdigit` on values outside
//! `0..=255` (other than EOF, `-1`) are undefined; they return `false` here.
//!
//! FIDELITY: [`atoi`] reproduces glibc and macOS `atoi`, which is `(int) strtol(s, NULL, 10)` on a 64-bit
//! host. `strtol` saturates at `LONG_MIN`/`LONG_MAX` (i64), and the cast to `int` keeps the low 32 bits. C
//! leaves overflow undefined. A 32-bit-long libc (wasm32) would saturate at `i32` instead; this crate uses the
//! 64-bit behaviour on every target, so output does not depend on the target.

use alloc::vec::Vec;

/// C: `DIR_CHAR` for the two host families. `CMS_IS_WINDOWS_` selects the backslash form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PathStyle {
    /// C: `DIR_CHAR` `'/'` (every non-Windows build, including wasm32).
    Unix,
    /// C: `DIR_CHAR` `'\\'` plus the drive-letter form of `isabsolutepath` (`CMS_IS_WINDOWS_`).
    Windows,
}

impl PathStyle {
    /// The style of the build target, as `CMS_IS_WINDOWS_` selects it in C.
    #[cfg(windows)]
    pub const HOST: PathStyle = PathStyle::Windows;
    /// The style of the build target, as `CMS_IS_WINDOWS_` selects it in C.
    #[cfg(not(windows))]
    pub const HOST: PathStyle = PathStyle::Unix;

    /// C: `DIR_CHAR`.
    pub const fn dir_char(self) -> u8 {
        match self {
            PathStyle::Unix => b'/',
            PathStyle::Windows => b'\\',
        }
    }
}

/// C: `isalnum` in the C locale. Only ASCII letters and digits; any other value is `false`.
#[inline]
fn isalnum(c: i32) -> bool {
    (0..=127).contains(&c) && (c as u8).is_ascii_alphanumeric()
}

/// C: `isdigit` in the C locale.
#[inline]
fn isdigit(c: i32) -> bool {
    (b'0' as i32..=b'9' as i32).contains(&c)
}

/// C: `isseparator`. Checks whether `c` is a separator: space or tab.
pub fn isseparator(c: i32) -> bool {
    c == b' ' as i32 || c == b'\t' as i32
}

/// C: `ismiddle`. Checks whether `c` is a valid identifier middle char: printable ASCII (33..=126) except
/// space, `#`, `"` and `'`.
pub fn ismiddle(c: i32) -> bool {
    !isseparator(c) && c != b'#' as i32 && c != b'"' as i32 && c != b'\'' as i32 && c > 32 && c < 127
}

/// C: `isidchar`. Checks whether `c` may appear after the first char of an identifier: `isalnum(c) || ismiddle(c)`.
pub fn isidchar(c: i32) -> bool {
    isalnum(c) || ismiddle(c)
}

/// C: `isfirstidchar`. Checks whether `c` may start an identifier: not `-`, not a digit, and a middle char.
pub fn isfirstidchar(c: i32) -> bool {
    c != b'-' as i32 && !isdigit(c) && ismiddle(c)
}

/// C: `StringPtr` read as a C string. The bytes up to the first NUL, or the whole slice if there is none.
pub fn string_ptr(s: &[u8]) -> &[u8] {
    match s.iter().position(|&b| b == 0) {
        Some(i) => &s[..i],
        None => s,
    }
}

/// C: `NoMeta`. A message containing `%` would be a format string in C, so it is replaced by a fixed text.
pub fn no_meta(s: &str) -> &str {
    if s.contains('%') {
        "**** CORRUPTED FORMAT STRING ***"
    } else {
        s
    }
}

/// C: `isabsolutepath`. Guesses whether `path` (a C string) is absolute. An empty path is not absolute.
pub fn is_absolute_path(path: &[u8], style: PathStyle) -> bool {
    let p = string_ptr(path);
    let Some(&first) = p.first() else {
        return false;
    };
    if first == style.dir_char() {
        return true;
    }
    style == PathStyle::Windows && first.is_ascii_alphabetic() && p.get(1) == Some(&b':')
}

/// C: `BuildAbsolutePath`. Joins `rel` onto the directory of `base`, or returns `rel` when it is absolute.
/// `max_len` is the buffer size `MaxLen` of C, including the terminator. `None` is C `FALSE`. The result is
/// the path without its terminator, at most `max_len - 1` bytes.
///
/// C: an absolute `rel` is copied and cut to `MaxLen - 1` bytes. Otherwise the directory part of `base`
/// (up to and including its last separator) is followed by `rel`. Unlike C, the result is always terminated
/// inside the buffer. C writes one byte past the buffer here (`strncpy` with `MaxLen - len` bytes).
///
/// DIVERGENCE(cgats-charclass-strings): `max_len == 0` returns `None`. C writes `buffer[-1]`, which is
/// undefined. When `rel` is too long for the buffer, the result is cut to `max_len - 1` bytes. C leaves the
/// buffer without a terminator there, which is undefined to read. See port/DIVERGENCES.md.
///
/// NOTE: this function does not check that the file exists. It is pure string work; lcms-std opens the file.
pub fn build_absolute_path(rel: &[u8], base: &[u8], max_len: usize, style: PathStyle) -> Option<Vec<u8>> {
    if max_len == 0 {
        // DIVERGENCE(cgats-charclass-strings): C writes buffer[-1] here (undefined behaviour).
        return None;
    }
    let cap = max_len - 1;
    let rel = string_ptr(rel);

    // Already absolute?
    if is_absolute_path(rel, style) {
        return Some(rel[..rel.len().min(cap)].to_vec());
    }

    // No, search for the last separator in the base path, cut to the buffer.
    let base = string_ptr(base);
    let base = &base[..base.len().min(cap)];
    let tail = base.iter().rposition(|&b| b == style.dir_char())?; // Is not absolute and has no separators??

    // The relative part gets the room after the separator, up to the terminator at `cap`.
    // DIVERGENCE(cgats-charclass-strings): a longer `rel` is cut here; C leaves the buffer unterminated.
    let room = cap.saturating_sub(tail + 1);
    let mut out = Vec::new();
    out.extend_from_slice(&base[..=tail]);
    out.extend_from_slice(&rel[..rel.len().min(room)]);
    Some(out)
}

/// C: `atoi` on the reference host (glibc / macOS): `(int) strtol(b, NULL, 10)`.
///
/// Reads `b` as a C string. Skips leading C-locale whitespace, takes one optional sign, then decimal digits
/// up to the first other byte. No digits gives 0. Overflow saturates to `i64::MIN`/`i64::MAX` first, and the
/// result is truncated to 32 bits (see the module note).
pub fn atoi(b: &[u8]) -> i32 {
    let s = string_ptr(b);
    let mut i = 0usize;
    while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let mut neg = false;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        neg = s[i] == b'-';
        i += 1;
    }
    let mut acc: u64 = 0;
    let mut over = false;
    while i < s.len() && s[i].is_ascii_digit() {
        if !over {
            let d = (s[i] - b'0') as u64;
            match acc.checked_mul(10).and_then(|v| v.checked_add(d)) {
                Some(v) => acc = v,
                None => over = true,
            }
        }
        i += 1;
    }
    let long: i64 = if neg {
        // Magnitude 2^63 is LONG_MIN itself.
        if over || acc > (1u64 << 63) {
            i64::MIN
        } else {
            (acc as i64).wrapping_neg()
        }
    } else if over || acc > i64::MAX as u64 {
        i64::MAX
    } else {
        acc as i64
    };
    long as i32 // C: (int) cast of a long keeps the low 32 bits
}

/// C: `satoi`. A safe `atoi`: `None` (C `NULL`) gives 0, and the result is clamped to `+-0x7ffffff0`.
pub fn satoi(b: Option<&[u8]>) -> i32 {
    let Some(b) = b else {
        return 0;
    };
    let n = atoi(b);
    if n > 0x7ffffff0 {
        return 0x7ffffff0;
    }
    if n < -0x7ffffff0 {
        return -0x7ffffff0;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separators_and_middle_chars() {
        assert!(isseparator(b' ' as i32));
        assert!(isseparator(b'\t' as i32));
        assert!(!isseparator(b'\n' as i32));
        assert!(!isseparator(-1));

        assert!(ismiddle(b'a' as i32));
        assert!(ismiddle(b'~' as i32));
        assert!(ismiddle(b'!' as i32));
        assert!(!ismiddle(b'#' as i32));
        assert!(!ismiddle(b'"' as i32));
        assert!(!ismiddle(b'\'' as i32));
        assert!(!ismiddle(b' ' as i32));
        assert!(!ismiddle(127));
        assert!(!ismiddle(32));
        assert!(!ismiddle(-1));
    }

    #[test]
    fn identifier_chars() {
        assert!(isidchar(b'7' as i32));
        assert!(isidchar(b'-' as i32));
        assert!(!isidchar(b'#' as i32));
        assert!(!isidchar(b'\t' as i32));
        assert!(!isidchar(200));
        assert!(!isidchar(-1));

        assert!(isfirstidchar(b'a' as i32));
        assert!(!isfirstidchar(b'-' as i32));
        assert!(!isfirstidchar(b'0' as i32));
        assert!(isfirstidchar(b'_' as i32));
    }

    #[test]
    fn string_ptr_stops_at_nul() {
        assert_eq!(string_ptr(b"ab\0cd"), b"ab");
        assert_eq!(string_ptr(b"abc"), b"abc");
        assert_eq!(string_ptr(b""), b"");
        assert_eq!(string_ptr(b"\0"), b"");
    }

    #[test]
    fn no_meta_rejects_percent() {
        assert_eq!(no_meta("plain text"), "plain text");
        assert_eq!(no_meta("100%"), "**** CORRUPTED FORMAT STRING ***");
    }

    #[test]
    fn absolute_paths() {
        assert!(is_absolute_path(b"/abs/x", PathStyle::Unix));
        assert!(!is_absolute_path(b"rel/x", PathStyle::Unix));
        assert!(!is_absolute_path(b"", PathStyle::Unix));
        assert!(!is_absolute_path(b"C:\\x", PathStyle::Unix));
        assert!(is_absolute_path(b"\\x", PathStyle::Windows));
        assert!(is_absolute_path(b"C:\\x", PathStyle::Windows));
        assert!(is_absolute_path(b"c:x", PathStyle::Windows));
        assert!(!is_absolute_path(b"C", PathStyle::Windows));
    }

    #[test]
    fn build_path_joins_relative_to_base_directory() {
        let p = |rel: &[u8], base: &[u8]| build_absolute_path(rel, base, 256, PathStyle::Unix);
        assert_eq!(p(b"a.it8", b"/dir/x.cgats").unwrap(), b"/dir/a.it8");
        assert_eq!(p(b"a.it8", b"/x.cgats").unwrap(), b"/a.it8");
        assert_eq!(p(b"/abs/a", b"/dir/x").unwrap(), b"/abs/a");
        assert_eq!(p(b"a", b"dir/x/").unwrap(), b"dir/x/a");
        // No separator in the base, and not absolute: fails.
        assert_eq!(p(b"a.it8", b"x.cgats"), None);
        assert_eq!(p(b"a.it8", b""), None);
        // Absolute path: the base is not needed.
        assert_eq!(p(b"/x", b""), Some(b"/x".to_vec()));
    }

    #[test]
    fn build_path_cut_to_buffer() {
        let rel = [b'a'; 300];
        let out = build_absolute_path(&rel, b"/d/x", 256, PathStyle::Unix).unwrap();
        assert_eq!(out.len(), 255);
        assert!(out.starts_with(b"/d/"));
        let mut abs_rel = alloc::vec![b'/'];
        abs_rel.extend_from_slice(&rel);
        let abs = build_absolute_path(&abs_rel, b"", 256, PathStyle::Unix).unwrap();
        assert_eq!(abs.len(), 255);
        assert!(abs.starts_with(b"/aaa"));
        assert_eq!(build_absolute_path(b"/x", b"/d/", 0, PathStyle::Unix), None);
        assert_eq!(build_absolute_path(b"/x", b"/d/", 1, PathStyle::Unix), Some(Vec::new()));
    }

    #[test]
    fn atoi_glibc_examples() {
        assert_eq!(atoi(b""), 0);
        assert_eq!(atoi(b"  12"), 12);
        assert_eq!(atoi(b"\t\n\x0b\x0c\r-7"), -7);
        assert_eq!(atoi(b"+5"), 5);
        assert_eq!(atoi(b"-0"), 0);
        assert_eq!(atoi(b"0x10"), 0);
        assert_eq!(atoi(b"12abc"), 12);
        assert_eq!(atoi(b"-"), 0);
        assert_eq!(atoi(b"2147483647"), 2147483647);
        // Truncation of the long result (glibc on a 64-bit host).
        assert_eq!(atoi(b"2147483648"), -2147483648);
        assert_eq!(atoi(b"4294967297"), 1);
        assert_eq!(atoi(b"9223372036854775807"), -1);
        assert_eq!(atoi(b"9223372036854775808"), -1);
        assert_eq!(atoi(b"-9223372036854775808"), 0);
        assert_eq!(atoi(b"-9223372036854775809"), 0);
        assert_eq!(atoi(b"99999999999999999999999999"), -1);
        assert_eq!(atoi(b"12\0034"), 12);
    }

    #[test]
    fn satoi_clamps() {
        assert_eq!(satoi(None), 0);
        assert_eq!(satoi(Some(b"")), 0);
        assert_eq!(satoi(Some(b"2147483632")), 0x7ffffff0);
        assert_eq!(satoi(Some(b"2147483647")), 0x7ffffff0);
        assert_eq!(satoi(Some(b"-2147483632")), -0x7ffffff0);
        assert_eq!(satoi(Some(b"-2147483647")), -0x7ffffff0);
        assert_eq!(satoi(Some(b"123")), 123);
        assert_eq!(satoi(Some(b"-123")), -123);
    }
}
