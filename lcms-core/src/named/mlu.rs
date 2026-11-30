//! Multi-localized unicode object: entry table plus append-only wide-char pool. C: cmsnamed.c.
//! Unit: mlu-store. Entry `off`/`len` are BYTES (D12: the pool is 4-byte `wchar_t`), exactly as C stores them.
use alloc::vec::Vec;

use super::codec::{decode_utf8, str_from_16, str_to_16_slice, wcslen, WChar};
use super::{Mlu, MluEntry};

impl Mlu {
    /// C: `cmsMLUalloc` (src/cmsnamed.c). `n_items == 0` means 2. The count is only a capacity hint,
    /// so the observable behaviour is the same for every value.
    pub fn alloc(n_items: u32) -> Mlu {
        let n = if n_items == 0 { 2 } else { n_items };
        Mlu { entries: Vec::with_capacity(n.min(64) as usize), pool: Vec::new() }
    }

    /// C: `SearchMLUEntry` (src/cmsnamed.c). Exact (language, country) match, first hit.
    pub(crate) fn search_entry(&self, language: u16, country: u16) -> Option<usize> {
        self.entries.iter().position(|e| e.country == country && e.language == language)
    }

    /// C: `AddMLUBlock` (src/cmsnamed.c). `block` holds wide chars; the stored length is
    /// `block.len() * 4` bytes.
    ///
    /// Returns false for a duplicate (language, country) pair. Returns false for a zero-length block
    /// while the pool is still empty, because C's `MemPool` is NULL in that state (its `Ptr == NULL`
    /// check). Pool offsets are `u32` in C; overflowing them returns false here (unreachable in practice).
    pub(crate) fn add_block(&mut self, block: &[WChar], language: u16, country: u16) -> bool {
        if self.search_entry(language, country).is_some() {
            return false;
        }
        if block.is_empty() && self.pool.is_empty() {
            return false;
        }
        // DIVERGENCE(mlu-store): C stores 32-bit offsets/lengths and wraps on overflow; here the add fails.
        let off = match u32::try_from(self.pool.len() * 4) {
            Ok(v) => v,
            Err(_) => return false,
        };
        let len = match u32::try_from(block.len() * 4) {
            Ok(v) => v,
            Err(_) => return false,
        };
        if (off as u64) + (len as u64) > u32::MAX as u64 {
            return false;
        }
        self.pool.extend_from_slice(block);
        self.entries.push(MluEntry { language, country, off, len });
        true
    }

    /// C: `cmsMLUsetASCII` (src/cmsnamed.c). `language` and `country` follow `strTo16` (first two
    /// bytes, missing bytes read as 0; empty slice is code 0). `s` is read up to its first NUL, like
    /// `strlen`. Each byte is sign-extended to a wide char (`(wchar_t)(char)`). An empty string is stored
    /// as one NUL wide char.
    pub fn set_ascii(&mut self, language: &[u8], country: &[u8], s: &[u8]) -> bool {
        let lang = str_to_16_slice(language);
        let cntry = str_to_16_slice(country);
        let len = s.iter().position(|&b| b == 0).unwrap_or(s.len());
        if len == 0 {
            return self.add_block(&[0], lang, cntry);
        }
        let block: Vec<WChar> = s[..len].iter().map(|&b| b as i8 as WChar).collect();
        self.add_block(&block, lang, cntry)
    }

    /// C: `cmsMLUsetUTF8` (src/cmsnamed.c). Decoding is lenient (see `codec::decode_utf8`). An empty
    /// string, or one starting with NUL, is stored as one NUL wide char. Input that decodes to no
    /// characters (for example a lone 4-byte sequence above 0x10FFFF) returns false: C allocates the
    /// decoded block with `_cmsCalloc(0, 4)`, which returns NULL, and the setter then fails.
    pub fn set_utf8(&mut self, language: &[u8], country: &[u8], s: &[u8]) -> bool {
        let lang = str_to_16_slice(language);
        let cntry = str_to_16_slice(country);
        if s.first().map_or(true, |&b| b == 0) {
            return self.add_block(&[0], lang, cntry);
        }
        let wide = decode_utf8(s);
        if wide.is_empty() {
            return false;
        }
        self.add_block(&wide, lang, cntry)
    }

    /// C: `cmsMLUsetWide` (src/cmsnamed.c). The string is read up to its first NUL, or to the end of the
    /// slice when there is none (DIVERGENCE(mlu-store), see `codec::wcslen`). An empty string is stored as one
    /// NUL wide char, copied from the source.
    pub fn set_wide(&mut self, language: &[u8], country: &[u8], s: &[WChar]) -> bool {
        let lang = str_to_16_slice(language);
        let cntry = str_to_16_slice(country);
        let n = wcslen(s) as usize;
        if n == 0 {
            return self.add_block(&[0], lang, cntry);
        }
        self.add_block(&s[..n], lang, cntry)
    }

    /// C: `cmsMLUdup` (src/cmsnamed.c). Returns `None` when the pool is empty, which is C's quirk
    /// (`MemPool == NULL` leads to `goto Error`). Otherwise the entries and pool are copied verbatim.
    pub fn dup(&self) -> Option<Mlu> {
        if self.pool.is_empty() {
            return None;
        }
        Some(self.clone())
    }

    /// C: `cmsMLUfree` (src/cmsnamed.c). Storage is released by `Drop`; this only consumes the value.
    pub fn free(self) {
        drop(self);
    }

    /// C: `cmsMLUtranslationsCount` (src/cmsnamed.c). Number of (language, country) entries.
    pub fn translations_count(&self) -> u32 {
        self.entries.len() as u32
    }

    /// C: `cmsMLUtranslationsCodes` (src/cmsnamed.c). Language and country codes at `idx`, in the
    /// `strFrom16` form (two chars and a NUL). `None` if `idx` is out of range.
    pub fn translations_codes(&self, idx: u32) -> Option<([u8; 3], [u8; 3])> {
        let e = self.entries.get(idx as usize)?;
        Some((str_from_16(e.language), str_from_16(e.country)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wides(m: &Mlu, i: usize) -> Vec<WChar> {
        let e = m.entries[i];
        let start = (e.off / 4) as usize;
        let n = (e.len / 4) as usize;
        m.pool[start..start + n].to_vec()
    }

    #[test]
    fn alloc_is_empty_and_zero_means_two() {
        let m = Mlu::alloc(0);
        assert_eq!(m.translations_count(), 0);
        assert!(m.pool.is_empty());
        let m = Mlu::alloc(1000);
        assert_eq!(m.translations_count(), 0);
    }

    #[test]
    fn ascii_entry_layout_and_codes() {
        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(b"en", b"US", b"Hi"));
        assert_eq!(m.translations_count(), 1);
        assert_eq!(m.entries[0].off, 0);
        assert_eq!(m.entries[0].len, 8);
        assert_eq!(wides(&m, 0), alloc::vec![72, 105]);
        assert_eq!(m.translations_codes(0), Some(([b'e', b'n', 0], [b'U', b'S', 0])));
        assert_eq!(m.translations_codes(1), None);
    }

    #[test]
    fn ascii_sign_extends_high_bytes() {
        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(b"en", b"US", &[0xfe, 0xff, b'A']));
        assert_eq!(wides(&m, 0), alloc::vec![-2, -1, 65]);
    }

    #[test]
    fn ascii_stops_at_nul_and_empty_forces_nul() {
        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(b"en", b"US", b"ab\0cd"));
        assert_eq!(m.entries[0].len, 8);
        assert_eq!(wides(&m, 0), alloc::vec![97, 98]);

        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(b"de", b"DE", b""));
        assert_eq!(m.entries[0].len, 4);
        assert_eq!(wides(&m, 0), alloc::vec![0]);
    }

    #[test]
    fn duplicate_language_country_is_rejected() {
        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(b"en", b"US", b"one"));
        assert!(!m.set_ascii(b"en", b"US", b"two"));
        assert!(!m.set_utf8(b"en", b"US", b"three"));
        assert!(m.set_ascii(b"en", b"GB", b"four"));
        assert_eq!(m.translations_count(), 2);
        assert_eq!(wides(&m, 0), alloc::vec![111, 110, 101]);
    }

    #[test]
    fn utf8_decodes_and_stores_bytes_times_four() {
        let mut m = Mlu::alloc(0);
        // U+00E9 (two bytes) then U+20AC (three bytes)
        assert!(m.set_utf8(b"fr", b"FR", "\u{e9}\u{20ac}".as_bytes()));
        assert_eq!(m.entries[0].len, 8);
        assert_eq!(wides(&m, 0), alloc::vec![0xe9, 0x20ac]);
    }

    #[test]
    fn utf8_empty_and_undecodable_inputs() {
        let mut m = Mlu::alloc(0);
        assert!(m.set_utf8(b"en", b"US", b""));
        assert_eq!(m.entries[0].len, 4);
        assert_eq!(wides(&m, 0), alloc::vec![0]);

        // Only a 4-byte lead with continuation bytes gives codepoint > 0x10FFFF: zero decoded chars,
        // which C rejects (_cmsCalloc(0) is NULL), even when the pool is non-empty.
        let mut m = Mlu::alloc(0);
        assert!(!m.set_utf8(b"en", b"US", &[0xf7, 0xbf, 0xbf, 0xbf]));
        assert!(m.set_ascii(b"de", b"DE", b"x"));
        assert!(!m.set_utf8(b"fr", b"FR", &[0xf7, 0xbf, 0xbf, 0xbf]));
        assert_eq!(m.translations_count(), 1);
        assert_eq!(m.pool, alloc::vec![120]);
    }

    #[test]
    fn zero_length_block_on_empty_pool_fails() {
        let mut m = Mlu::alloc(0);
        assert!(!m.add_block(&[], 1, 2));
        assert_eq!(m.translations_count(), 0);
        assert!(m.add_block(&[7], 1, 2));
        assert!(m.add_block(&[], 3, 4));
        assert_eq!(m.entries[1].len, 0);
        assert_eq!(m.entries[1].off, 4);
    }

    #[test]
    fn wide_stops_at_nul_and_empty_is_nul() {
        let mut m = Mlu::alloc(0);
        assert!(m.set_wide(b"en", b"US", &[104, 105, 0, 99]));
        assert_eq!(m.entries[0].len, 8);
        assert_eq!(wides(&m, 0), alloc::vec![104, 105]);

        let mut m = Mlu::alloc(0);
        assert!(m.set_wide(b"en", b"US", &[0, 99]));
        assert_eq!(m.entries[0].len, 4);
        assert_eq!(wides(&m, 0), alloc::vec![0]);

        // No terminator in the slice: the whole slice is used.
        let mut m = Mlu::alloc(0);
        assert!(m.set_wide(b"en", b"US", &[1, 2, 3]));
        assert_eq!(m.entries[0].len, 12);
    }

    #[test]
    fn language_codes_follow_str_to_16() {
        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(b"", b"", b"zero"));
        assert_eq!(m.translations_codes(0), Some(([0, 0, 0], [0, 0, 0])));
        assert!(m.set_ascii(b"e", b"", b"one-char"));
        // "e" alone reads its second byte as 0, so the code is 0x6500 (not an error).
        assert_eq!(m.translations_codes(1), Some(([b'e', 0, 0], [0, 0, 0])));
    }

    #[test]
    fn dup_of_empty_is_none_and_populated_copies_verbatim() {
        assert!(Mlu::alloc(0).dup().is_none());
        assert!(Mlu::alloc(0).dup().is_none());

        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(b"en", b"US", b"abc"));
        assert!(m.set_ascii(b"de", b"DE", b"Hallo"));
        let d = m.dup().expect("populated mlu dups");
        assert_eq!(d.entries, m.entries);
        assert_eq!(d.pool, m.pool);
        assert_eq!(d.translations_count(), 2);
        m.free();
        assert_eq!(d.translations_count(), 2);
    }

    #[test]
    fn dup_of_zero_length_only_pool_is_none() {
        // Impossible through the setters (a zero-length entry needs a non-empty pool), so build it
        // directly: an empty pool means dup is None, whatever the entries say.
        let m = Mlu {
            entries: alloc::vec![MluEntry { language: 1, country: 2, off: 0, len: 0 }],
            pool: Vec::new(),
        };
        assert!(m.dup().is_none());
    }

    #[test]
    fn many_entries_and_pool_growth() {
        let mut m = Mlu::alloc(1);
        let s = [b'x'; 300];
        for i in 0..100u16 {
            let code = [b'a' + (i / 26) as u8, b'a' + (i % 26) as u8];
            assert!(m.set_ascii(&code, b"US", &s));
        }
        assert_eq!(m.translations_count(), 100);
        assert_eq!(m.pool.len(), 100 * 300);
        assert_eq!(m.entries[99].off, 99 * 300 * 4);
        assert_eq!(m.entries[99].len, 300 * 4);
        let d = m.dup().unwrap();
        assert_eq!(d.translations_count(), 100);
        assert_eq!(d.pool, m.pool);
    }

    #[test]
    fn translations_codes_out_of_range() {
        let m = Mlu::alloc(0);
        assert_eq!(m.translations_count(), 0);
        assert_eq!(m.translations_codes(0), None);
        assert_eq!(m.translations_codes(u32::MAX), None);
    }
}
