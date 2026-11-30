//! MLU getters: best-match lookup and ASCII / UTF-8 / wide extraction. C: cmsnamed.c. Unit: mlu-get.
//! Sizes follow C: ASCII and UTF-8 sizes are bytes (including the NUL); wide sizes are BYTES of
//! 4-byte `wchar_t` (D12).
use super::codec::{encode_utf8, str_from_16, str_to_16_slice, WChar};
use super::Mlu;

impl Mlu {
    /// C: `_cmsMLUgetWide` (src/cmsnamed.c). Exact (language, country) match, else first entry with the
    /// same language, else entry 0. Returns the wide string and the used (language, country) codes.
    /// `None` for an empty MLU or an entry outside the pool (C checks the bounds only on the fallback
    /// path; here both paths are checked, DIVERGENCE(mlu-get), unreachable for MLUs built by the setters).
    pub(crate) fn get_wide_best(&self, language: u16, country: u16) -> Option<(&[WChar], u16, u16)> {
        let mut best: Option<usize> = None;
        let mut found = None;
        for (i, v) in self.entries.iter().enumerate() {
            if v.language == language {
                if best.is_none() {
                    best = Some(i);
                }
                if v.country == country {
                    found = Some(i);
                    break;
                }
            }
        }
        let idx = match found {
            Some(i) => i,
            None => {
                if self.entries.is_empty() {
                    return None;
                }
                best.unwrap_or(0)
            }
        };
        let v = self.entries[idx];
        let start = (v.off / 4) as usize;
        let end = start.checked_add((v.len / 4) as usize)?;
        let s = self.pool.get(start..end)?;
        Some((s, v.language, v.country))
    }

    /// C: `cmsMLUgetASCII` (src/cmsnamed.c). `buf = None` is the size query and returns length + 1.
    /// `buf.len()` is BufferSize. Returns 0 when no entry matches or the buffer is empty.
    /// Wide chars `< 0xff` (signed) are truncated to a byte; the rest become `?`.
    pub fn get_ascii(&self, language: &[u8], country: &[u8], buf: Option<&mut [u8]>) -> u32 {
        let lang = str_to_16_slice(language);
        let cntry = str_to_16_slice(country);
        let Some((wide, _, _)) = self.get_wide_best(lang, cntry) else { return 0 };
        let mut len = wide.len() as u32;
        let Some(buf) = buf else { return len.wrapping_add(1) };
        let size = buf.len() as u32;
        if size == 0 {
            return 0;
        }
        if size < len.wrapping_add(1) {
            len = size - 1;
        }
        for i in 0..len as usize {
            let wc = wide[i];
            buf[i] = if wc < 0xff { wc as u8 } else { b'?' };
        }
        buf[len as usize] = 0;
        len + 1
    }

    /// C: `cmsMLUgetUTF8` (src/cmsnamed.c). `buf = None` is the size query (full encoded length + 1).
    /// `buf.len()` is BufferSize. When clipped, bytes skipped by `encode_utf8` keep the caller's
    /// contents (see its notes), and the returned length still counts them.
    pub fn get_utf8(&self, language: &[u8], country: &[u8], buf: Option<&mut [u8]>) -> u32 {
        let lang = str_to_16_slice(language);
        let cntry = str_to_16_slice(country);
        let Some((wide, _, _)) = self.get_wide_best(lang, cntry) else { return 0 };
        let n = wide.len() as u32;
        let size = buf.as_ref().map_or(0, |b| b.len() as u32);
        let mut len = encode_utf8(None, wide, n, size);
        let Some(buf) = buf else { return len.wrapping_add(1) };
        if size == 0 {
            return 0;
        }
        if size < len.wrapping_add(1) {
            len = size - 1;
        }
        encode_utf8(Some(&mut *buf), wide, n, size);
        // DIVERGENCE(mlu-get): C writes the NUL at Buffer[len] unconditionally; len < size always holds here.
        buf[len as usize] = 0;
        len + 1
    }

    /// C: `cmsMLUgetWide` (src/cmsnamed.c) with `BufferSize = buf.len() * 4` bytes. Returns BYTES
    /// (string bytes + 4 for the terminator). `buf = None` is the size query.
    pub fn get_wide(&self, language: &[u8], country: &[u8], buf: Option<&mut [WChar]>) -> u32 {
        let size = buf.as_ref().map_or(0, |b| (b.len() as u32).wrapping_mul(4));
        self.get_wide_bytes(language, country, buf, size)
    }

    /// C: `cmsMLUgetWide` with an explicit BufferSize in bytes, which need not be a multiple of 4.
    /// Mirrors the C partial-wchar clip: `memmove` copies `StrLen` bytes, then the wchar at
    /// `StrLen / 4` is zeroed, so a trailing partial wchar is overwritten by the terminator.
    /// DIVERGENCE(mlu-get): writes are bounded by `buf.len()`; C would overrun a buffer whose byte size is
    /// not a multiple of 4 when the terminator lands past it.
    pub fn get_wide_bytes(
        &self,
        language: &[u8],
        country: &[u8],
        buf: Option<&mut [WChar]>,
        buffer_size: u32,
    ) -> u32 {
        let lang = str_to_16_slice(language);
        let cntry = str_to_16_slice(country);
        let Some((wide, _, _)) = self.get_wide_best(lang, cntry) else { return 0 };
        let mut str_len = (wide.len() as u32).wrapping_mul(4);
        let Some(buf) = buf else { return str_len.wrapping_add(4) };
        if buffer_size < 4 {
            return 0;
        }
        if buffer_size < str_len.wrapping_add(4) {
            str_len = buffer_size - 4;
        }
        let full = (str_len / 4) as usize;
        for i in 0..full.min(buf.len()) {
            buf[i] = wide[i];
        }
        // The partial trailing wchar (if any) is overwritten by the terminator below.
        if full < buf.len() {
            buf[full] = 0;
        }
        str_len + 4
    }

    /// C: `cmsMLUgetTranslation` (src/cmsnamed.c). The (language, country) codes of the entry that
    /// `get_wide_best` selects; `None` when the MLU is empty.
    pub fn get_translation(&self, language: &[u8], country: &[u8]) -> Option<([u8; 3], [u8; 3])> {
        let lang = str_to_16_slice(language);
        let cntry = str_to_16_slice(country);
        let (_, l, c) = self.get_wide_best(lang, cntry)?;
        Some((str_from_16(l), str_from_16(c)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Mlu {
        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(b"en", b"US", b"Hello"));
        assert!(m.set_ascii(b"fr", b"FR", b"Salut"));
        assert!(m.set_ascii(b"en", b"GB", b"Hi"));
        m
    }

    #[test]
    fn best_match_rules() {
        let m = sample();
        assert_eq!(m.get_translation(b"en", b"GB"), Some((*b"en\0", *b"GB\0")));
        assert_eq!(m.get_translation(b"fr", b"XX"), Some((*b"fr\0", *b"FR\0")));
        // language-only match takes the first same-language entry
        assert_eq!(m.get_translation(b"en", b"XX"), Some((*b"en\0", *b"US\0")));
        // nothing matches: entry 0
        assert_eq!(m.get_translation(b"de", b"DE"), Some((*b"en\0", *b"US\0")));
        assert_eq!(Mlu::alloc(0).get_translation(b"en", b"US"), None);
    }

    #[test]
    fn ascii_sizes_and_clipping() {
        let m = sample();
        assert_eq!(m.get_ascii(b"en", b"US", None), 6);
        let mut b = [0xaau8; 8];
        assert_eq!(m.get_ascii(b"en", b"US", Some(&mut b)), 6);
        assert_eq!(&b[..6], b"Hello\0");
        let mut b = [0xaau8; 3];
        assert_eq!(m.get_ascii(b"en", b"US", Some(&mut b)), 3);
        assert_eq!(&b, b"He\0");
        assert_eq!(m.get_ascii(b"en", b"US", Some(&mut [])), 0);
        assert_eq!(Mlu::alloc(0).get_ascii(b"en", b"US", None), 0);
    }

    #[test]
    fn ascii_substitution() {
        let mut m = Mlu::alloc(0);
        assert!(m.set_wide(b"en", b"US", &[0x41, 0xfe, 0xff, 0x100, -1, 0]));
        let mut b = [0u8; 8];
        assert_eq!(m.get_ascii(b"en", b"US", Some(&mut b)), 6);
        assert_eq!(&b[..6], &[0x41, 0xfe, b'?', b'?', 0xff, 0]);
    }

    #[test]
    fn utf8_roundtrip_and_clip() {
        let mut m = Mlu::alloc(0);
        assert!(m.set_utf8(b"en", b"US", "a\u{e9}\u{20ac}".as_bytes()));
        assert_eq!(m.get_utf8(b"en", b"US", None), 7);
        let mut b = [0xaau8; 10];
        assert_eq!(m.get_utf8(b"en", b"US", Some(&mut b)), 7);
        assert_eq!(&b[..7], "a\u{e9}\u{20ac}\0".as_bytes());
        let mut b = [0xaau8; 2];
        assert_eq!(m.get_utf8(b"en", b"US", Some(&mut b)), 2);
        assert_eq!(b[1], 0);
    }

    #[test]
    fn wide_sizes_and_clipping() {
        let m = sample();
        assert_eq!(m.get_wide(b"en", b"US", None), 24);
        let mut b = [7 as WChar; 8];
        assert_eq!(m.get_wide(b"en", b"US", Some(&mut b)), 24);
        assert_eq!(&b[..6], &[72, 101, 108, 108, 111, 0]);
        let mut b = [7 as WChar; 3];
        assert_eq!(m.get_wide(b"en", b"US", Some(&mut b)), 12);
        assert_eq!(b, [72, 101, 0]);
        // partial wchar: 10 bytes -> StrLen 6 -> one full wchar copied, next zeroed
        let mut b = [7 as WChar; 4];
        assert_eq!(m.get_wide_bytes(b"en", b"US", Some(&mut b), 10), 10);
        assert_eq!(b, [72, 0, 7, 7]);
        let mut b = [7 as WChar; 4];
        assert_eq!(m.get_wide_bytes(b"en", b"US", Some(&mut b), 3), 0);
        assert_eq!(b, [7; 4]);
    }
}
