//! MLU text codecs: language/country codes and the lenient UTF-8 <-> wide-char converters.
//! C: cmsnamed.c (strTo16, strFrom16, decodeUTF8, encodeUTF8, mywcslen). Unit: mlu-codec.
//!
//! `wchar_t` is 4 bytes and signed in the reference build (D12), so `WChar = i32` and the 2-byte
//! `wchar_t` branch of `decodeUTF8` is not ported.
use alloc::vec::Vec;

/// C `wchar_t` (signed 32-bit on the reference platforms).
pub type WChar = i32;

/// C: `strTo16` (src/cmsnamed.c). First two bytes big-endian; the third char is ignored.
/// `None` (C NULL) gives 0.
pub fn str_to_16(s: Option<&[u8; 3]>) -> u16 {
    match s {
        None => 0,
        Some(p) => ((p[0] as u16) << 8) | p[1] as u16,
    }
}

/// Like [`str_to_16`] for a slice; missing bytes read as 0 (C would read out of bounds).
pub fn str_to_16_slice(s: &[u8]) -> u16 {
    let b0 = s.first().copied().unwrap_or(0);
    let b1 = s.get(1).copied().unwrap_or(0);
    ((b0 as u16) << 8) | b1 as u16
}

/// C: `strFrom16` (src/cmsnamed.c). Always NUL-terminated.
pub fn str_from_16(n: u16) -> [u8; 3] {
    [(n >> 8) as u8, n as u8, 0]
}

/// C: `mywcslen` (src/cmsnamed.c). Length up to the first 0, or the slice length if none
/// (DIVERGENCE(mlu-codec): C would read past the end).
pub fn wcslen(s: &[WChar]) -> u32 {
    s.iter().position(|&c| c == 0).unwrap_or(s.len()) as u32
}

/// C: `decodeUTF8` (src/cmsnamed.c), `sizeof(wchar_t) > 2` branch, lenient and non-validating.
/// Input stops at the first NUL byte (or end of slice). Returns the decoded wide chars; the C
/// return value (size) is `.len()`. Replicates: stray continuation bytes accumulate, surrogates
/// and overlongs pass through, codepoints > 0x10FFFF are dropped.
pub fn decode_utf8(input: &[u8]) -> Vec<WChar> {
    let mut out = Vec::new();
    let mut codepoint: u32 = 0;
    let n = input.iter().position(|&b| b == 0).unwrap_or(input.len());
    let input = &input[..n];
    for (i, &ch) in input.iter().enumerate() {
        if ch <= 0x7f {
            codepoint = ch as u32;
        } else if ch <= 0xbf {
            codepoint = (codepoint << 6) | (ch & 0x3f) as u32;
        } else if ch <= 0xdf {
            codepoint = (ch & 0x1f) as u32;
        } else if ch <= 0xef {
            codepoint = (ch & 0x0f) as u32;
        } else {
            codepoint = (ch & 0x07) as u32;
        }
        // Next byte (NUL at end counts as "not a continuation").
        let next = input.get(i + 1).copied().unwrap_or(0);
        if (next & 0xc0) != 0x80 && codepoint <= 0x10ffff {
            out.push(codepoint as WChar);
        }
    }
    out
}

/// C: `encodeUTF8` (src/cmsnamed.c). `out = None` is the size query. Returns the full encoded
/// length regardless of clipping. Bytes are written (compacted, at the running write position)
/// only when `size + n < max_chars`; a multi-byte char that does not fit is skipped while later
/// smaller ones may still be written. Bytes never written keep the caller's contents.
/// DIVERGENCE(mlu-codec): writes are additionally bounded by `out.len()`.
pub fn encode_utf8(mut out: Option<&mut [u8]>, input: &[WChar], max_wchars: u32, max_chars: u32) -> u32 {
    let mut codepoint: u32 = 0;
    let mut size: u32 = 0;
    let mut pos: usize = 0;
    let mut len_w: u32 = 0;

    fn put(out: &mut Option<&mut [u8]>, pos: &mut usize, bytes: &[u8]) {
        if let Some(o) = out.as_deref_mut() {
            if *pos + bytes.len() <= o.len() {
                o[*pos..*pos + bytes.len()].copy_from_slice(bytes);
            }
            *pos += bytes.len();
        }
    }

    for &c in input {
        if len_w >= max_wchars || c == 0 {
            break;
        }
        if (0xd800..=0xdbff).contains(&c) {
            codepoint = (((c - 0xd800) << 10) + 0x10000) as u32;
        } else {
            if (0xdc00..=0xdfff).contains(&c) {
                codepoint |= (c - 0xdc00) as u32;
            } else {
                codepoint = c as u32;
            }

            let have = out.is_some();
            if codepoint <= 0x7f {
                if have && size.wrapping_add(1) < max_chars {
                    put(&mut out, &mut pos, &[codepoint as u8]);
                }
                size = size.wrapping_add(1);
            } else if codepoint <= 0x7ff {
                if have && max_chars > 0 && size.wrapping_add(2) < max_chars {
                    put(
                        &mut out,
                        &mut pos,
                        &[0xc0 | ((codepoint >> 6) & 0x1f) as u8, 0x80 | (codepoint & 0x3f) as u8],
                    );
                }
                size = size.wrapping_add(2);
            } else if codepoint <= 0xffff {
                if have && max_chars > 0 && size.wrapping_add(3) < max_chars {
                    put(
                        &mut out,
                        &mut pos,
                        &[
                            0xe0 | ((codepoint >> 12) & 0x0f) as u8,
                            0x80 | ((codepoint >> 6) & 0x3f) as u8,
                            0x80 | (codepoint & 0x3f) as u8,
                        ],
                    );
                }
                size = size.wrapping_add(3);
            } else {
                if have && max_chars > 0 && size.wrapping_add(4) < max_chars {
                    put(
                        &mut out,
                        &mut pos,
                        &[
                            0xf0 | ((codepoint >> 18) & 0x07) as u8,
                            0x80 | ((codepoint >> 12) & 0x3f) as u8,
                            0x80 | ((codepoint >> 6) & 0x3f) as u8,
                            0x80 | (codepoint & 0x3f) as u8,
                        ],
                    );
                }
                size = size.wrapping_add(4);
            }
            codepoint = 0;
        }
        len_w += 1;
    }
    size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_codes() {
        assert_eq!(str_to_16(Some(b"enU")), 0x656e);
        assert_eq!(str_to_16(None), 0);
        assert_eq!(str_to_16_slice(b"US"), 0x5553);
        assert_eq!(str_from_16(0x656e), *b"en\0");
    }

    #[test]
    fn wcslen_basic() {
        assert_eq!(wcslen(&[65, 66, 0, 67]), 2);
        assert_eq!(wcslen(&[]), 0);
    }

    #[test]
    fn decode_valid() {
        assert_eq!(decode_utf8("aé€😀".as_bytes()), alloc::vec![0x61, 0xe9, 0x20ac, 0x1f600]);
    }

    #[test]
    fn decode_quirks() {
        // stray continuation at start emits ch & 0x3f
        assert_eq!(decode_utf8(&[0x80]), alloc::vec![0]);
        assert_eq!(decode_utf8(&[0xbf]), alloc::vec![0x3f]);
        // surrogate encoding passes through
        assert_eq!(decode_utf8(&[0xed, 0xa0, 0x80]), alloc::vec![0xd800]);
        // > 0x10ffff dropped: F7 BF BF BF = 0x1FFFFF
        assert!(decode_utf8(&[0xf7, 0xbf, 0xbf, 0xbf]).is_empty());
        // overlong C0 80 -> 0
        assert_eq!(decode_utf8(&[0xc0, 0x80]), alloc::vec![0]);
        // truncated lead emits partial
        assert_eq!(decode_utf8(&[0xe2, 0x82]), alloc::vec![0x82 & 0x3f | (0x02 << 6)]);
        // long continuation run does not panic
        let _ = decode_utf8(&[0x80; 100]);
        // stops at NUL
        assert_eq!(decode_utf8(b"a\0b"), alloc::vec![0x61]);
    }

    #[test]
    fn encode_sizes() {
        let w = [0x61, 0xe9, 0x20ac, 0x1f600];
        assert_eq!(encode_utf8(None, &w, 4, 100), 10);
        let mut buf = [0xaau8; 16];
        assert_eq!(encode_utf8(Some(&mut buf), &w, 4, 16), 10);
        assert_eq!(&buf[..10], "aé€😀".as_bytes());
        assert_eq!(buf[10], 0xaa);
    }

    #[test]
    fn encode_clipping_and_surrogates() {
        // max_chars=3: 'a' fits (0+1<3), 'é' (1+2<3 false) skipped, then 'b' (3+1<3 false) skipped
        let w = [0x61, 0xe9, 0x62];
        let mut buf = [0xaau8; 8];
        assert_eq!(encode_utf8(Some(&mut buf), &w, 3, 3), 4);
        assert_eq!(buf[0], 0x61);
        assert_eq!(buf[1], 0xaa);
        // 3-byte char fits (0+3<4); trailing 'a' (3+1<4) does not
        let w = [0x20ac, 0x61];
        let mut buf = [0xaau8; 8];
        assert_eq!(encode_utf8(Some(&mut buf), &w, 2, 4), 4);
        assert_eq!(&buf[..4], &[0xe2, 0x82, 0xac, 0xaa]);
        // surrogate pair joins
        let w = [0xd83d, 0xde00];
        assert_eq!(encode_utf8(None, &w, 2, 0), 4);
        // lone low surrogate -> small codepoint
        assert_eq!(encode_utf8(None, &[0xdc41], 1, 0), 1);
        // lone high emits nothing
        assert_eq!(encode_utf8(None, &[0xd800], 1, 0), 0);
        // negative wchar -> 4-byte branch
        assert_eq!(encode_utf8(None, &[-1], 1, 0), 4);
        // stops at NUL and at max_wchars
        assert_eq!(encode_utf8(None, &[0x61, 0, 0x62], 3, 0), 1);
        assert_eq!(encode_utf8(None, &[0x61, 0x62], 1, 0), 1);
    }
}
