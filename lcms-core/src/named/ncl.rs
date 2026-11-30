//! Named color list (`cmsNAMEDCOLORLIST`): names, prefix and suffix, and per-color PCS and device colorant
//! values. C: cmsnamed.c (GrowNamedColorList, cmsAllocNamedColorList, cmsFreeNamedColorList,
//! cmsDupNamedColorList, cmsAppendNamedColor, cmsNamedColorCount, cmsNamedColorInfo, cmsNamedColorIndex).
//! Unit: namedcolor-list.
//!
//! Strings are byte strings, as in C. Names and affixes need not be UTF-8, and truncation cuts at a byte
//! count, so `String` cannot hold the result. Every string argument is read up to its first NUL, the way
//! C's `strncpy`, `strcpy` and `cmsstrcasecmp` read it.
use super::{NamedColor, NamedColorList};
use crate::types::MAX_CHANNELS;
use alloc::vec::Vec;

/// C: `cmsMAXCHANNELS`. Largest colorant count accepted by `alloc`.
const MAX_COLORANTS: u32 = MAX_CHANNELS as u32;

/// C: `cmsMAX_PATH - 1`. A color name keeps at most 255 bytes.
pub const MAX_NAME_LEN: usize = 255;

/// C: `sizeof(Prefix) - 1`. A prefix or suffix keeps at most 32 bytes.
pub const MAX_AFFIX_LEN: usize = 32;

/// Largest number of colors (spec 4.8). The allocation sizes go 64, 128, ..., 65536. The next step,
/// 131072, exceeds the 102400 cap in `GrowNamedColorList`, so `cmsAppendNamedColor` fails for the 65537th color.
pub const MAX_NAMED_COLORS: usize = 65536;

/// The fields of one color, as `cmsNamedColorInfo` returns them. `colorant` holds `colorant_count` entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedColorInfo<'a> {
    pub name: &'a [u8],
    pub prefix: &'a [u8],
    pub suffix: &'a [u8],
    pub pcs: [u16; 3],
    pub colorant: &'a [u16],
}

/// C string semantics for a source with at most `max` bytes: copy up to the first NUL, capped at `max`.
/// This is `strncpy(dst, src, max)` followed by reading back the copied length.
fn c_str_prefix(s: &[u8], max: usize) -> &[u8] {
    let n = s.iter().position(|&b| b == 0).unwrap_or(s.len());
    &s[..n.min(max)]
}

impl NamedColorList {
    /// C: `cmsAllocNamedColorList` (src/cmsnamed.c). Preallocates room for `n` colors.
    ///
    /// Returns `None` (C: NULL) when `colorant_count` is above 16, or when `n` is above 65536 (the
    /// growth cap). The prefix and suffix are truncated to 32 bytes, at the first NUL.
    pub fn alloc(n: u32, colorant_count: u32, prefix: &[u8], suffix: &[u8]) -> Option<NamedColorList> {
        if colorant_count > MAX_COLORANTS || n as usize > MAX_NAMED_COLORS {
            return None;
        }
        let mut list = Vec::new();
        list.try_reserve_exact(n as usize).ok()?;
        Some(NamedColorList {
            list,
            colorant_count,
            prefix: c_str_prefix(prefix, MAX_AFFIX_LEN).to_vec(),
            suffix: c_str_prefix(suffix, MAX_AFFIX_LEN).to_vec(),
        })
    }

    /// C: `cmsFreeNamedColorList` (src/cmsnamed.c). The storage is released by `Drop`.
    pub fn free(self) {
        drop(self);
    }

    /// C: `cmsDupNamedColorList` (src/cmsnamed.c). A deep copy with the same colors, affixes and colorant
    /// count. The C allocation failure path cannot be reached for a list that already exists, so this
    /// returns a value.
    pub fn dup(&self) -> NamedColorList {
        self.clone()
    }

    /// C: `cmsAppendNamedColor` (src/cmsnamed.c).
    ///
    /// `name` is read up to its first NUL and capped at 255 bytes. `None` gives an empty name. `pcs` and
    /// `colorant` default to zeros when `None`. Only the first `colorant_count` colorants are kept.
    /// Returns `false` when the list already holds 65536 colors. The list is then left unchanged.
    pub fn append(&mut self, name: Option<&[u8]>, pcs: Option<&[u16; 3]>, colorant: Option<&[u16]>) -> bool {
        // DIVERGENCE(namedcolor-list): C's failed grow frees the color array but leaves nColors at 65536, so
        // every later call reads freed memory. Rust keeps the list intact and returns false.
        if self.list.len() >= MAX_NAMED_COLORS {
            return false;
        }
        // C writes only ColorantCount entries and leaves the rest of the slot as realloc left it
        // (unspecified). Zeros are used here, which is not observable: nothing reads past ColorantCount.
        let mut device_colorant = [0u16; MAX_CHANNELS];
        let cc = self.colorant_count as usize;
        if let Some(src) = colorant {
            // DIVERGENCE(namedcolor-list): C reads cmsMAXCHANNELS entries from the caller's array. A shorter
            // slice gives 0 for the missing entries here instead of reading past its end.
            for (i, slot) in device_colorant[..cc].iter_mut().enumerate() {
                *slot = src.get(i).copied().unwrap_or(0);
            }
        }
        self.list.push(NamedColor {
            name: name.map_or_else(Vec::new, |n| c_str_prefix(n, MAX_NAME_LEN).to_vec()),
            pcs: pcs.copied().unwrap_or([0; 3]),
            device_colorant,
        });
        true
    }

    /// C: `cmsNamedColorCount` (src/cmsnamed.c). Number of colors in the list.
    pub fn count(&self) -> u32 {
        self.list.len() as u32
    }

    /// Number of device colorants per color (C: `ColorantCount`).
    pub fn colorant_count(&self) -> u32 {
        self.colorant_count
    }

    /// The prefix, without its NUL (C: `Prefix`).
    pub fn prefix(&self) -> &[u8] {
        &self.prefix
    }

    /// The suffix, without its NUL (C: `Suffix`).
    pub fn suffix(&self) -> &[u8] {
        &self.suffix
    }

    /// C: `cmsNamedColorInfo` (src/cmsnamed.c). `None` when `n >= count` (C returns FALSE).
    pub fn info(&self, n: u32) -> Option<NamedColorInfo<'_>> {
        let e = self.list.get(n as usize)?;
        Some(NamedColorInfo {
            name: &e.name,
            prefix: &self.prefix,
            suffix: &self.suffix,
            pcs: e.pcs,
            colorant: &e.device_colorant[..self.colorant_count as usize],
        })
    }

    /// C: `cmsNamedColorIndex` (src/cmsnamed.c). Index of the first color whose name matches `name`, ignoring
    /// ASCII case. `name` is read up to its first NUL, as `cmsstrcasecmp` reads it. `None` is C's -1.
    pub fn index_of(&self, name: &[u8]) -> Option<u32> {
        let want = c_str_prefix(name, usize::MAX);
        self.list.iter().position(|e| e.name.eq_ignore_ascii_case(want)).map(|i| i as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(l: &NamedColorList) -> Vec<Vec<u8>> {
        (0..l.count()).map(|i| l.info(i).unwrap().name.to_vec()).collect()
    }

    #[test]
    fn alloc_limits() {
        assert!(NamedColorList::alloc(0, 0, b"", b"").is_some());
        assert!(NamedColorList::alloc(65536, 0, b"", b"").is_some());
        assert!(NamedColorList::alloc(65537, 0, b"", b"").is_none());
        assert!(NamedColorList::alloc(10, 16, b"", b"").is_some());
        assert!(NamedColorList::alloc(10, 17, b"", b"").is_none());
    }

    #[test]
    fn alloc_is_empty_and_keeps_colorant_count() {
        let l = NamedColorList::alloc(5, 4, b"", b"").unwrap();
        assert_eq!(l.count(), 0);
        assert_eq!(l.colorant_count(), 4);
        assert!(l.info(0).is_none());
    }

    #[test]
    fn affixes_are_cut_at_32_bytes_and_at_nul() {
        let long = [b'p'; 40];
        let l = NamedColorList::alloc(0, 0, &long, b"ab\0cd").unwrap();
        assert_eq!(l.prefix(), &[b'p'; 32][..]);
        assert_eq!(l.suffix(), b"ab");
        let exact = [b's'; 32];
        let l = NamedColorList::alloc(0, 0, b"", &exact).unwrap();
        assert_eq!(l.suffix(), &exact[..]);
    }

    #[test]
    fn append_defaults_and_colorant_slice() {
        let mut l = NamedColorList::alloc(0, 3, b"P-", b"-S").unwrap();
        assert!(l.append(None, None, None));
        assert!(l.append(Some(b"Red"), Some(&[1, 2, 3]), Some(&[10, 20, 30, 40])));
        let i0 = l.info(0).unwrap();
        assert_eq!(i0.name, b"");
        assert_eq!(i0.pcs, [0, 0, 0]);
        assert_eq!(i0.colorant, &[0, 0, 0]);
        let i1 = l.info(1).unwrap();
        assert_eq!(i1.name, b"Red");
        assert_eq!(i1.pcs, [1, 2, 3]);
        assert_eq!(i1.colorant, &[10, 20, 30]);
        assert_eq!(i1.prefix, b"P-");
        assert_eq!(i1.suffix, b"-S");
        assert!(l.info(2).is_none());
    }

    #[test]
    fn append_short_colorant_slice_pads_with_zero() {
        let mut l = NamedColorList::alloc(0, 4, b"", b"").unwrap();
        assert!(l.append(Some(b"x"), None, Some(&[7, 8])));
        assert_eq!(l.info(0).unwrap().colorant, &[7, 8, 0, 0]);
    }

    #[test]
    fn append_name_is_cut_at_255_bytes_and_at_nul() {
        let mut l = NamedColorList::alloc(0, 0, b"", b"").unwrap();
        let long = [b'n'; 300];
        assert!(l.append(Some(&long), None, None));
        assert_eq!(l.info(0).unwrap().name.len(), 255);
        assert!(l.append(Some(b"ab\0cd"), None, None));
        assert_eq!(l.info(1).unwrap().name, b"ab");
    }

    #[test]
    fn name_keeps_non_utf8_bytes() {
        let mut l = NamedColorList::alloc(0, 0, b"", b"").unwrap();
        assert!(l.append(Some(&[0xe9, 0xff, b'A']), None, None));
        assert_eq!(l.info(0).unwrap().name, &[0xe9, 0xff, b'A']);
    }

    #[test]
    fn cap_at_65536_colors_and_list_survives_refusal() {
        let mut l = NamedColorList::alloc(0, 1, b"", b"").unwrap();
        for i in 0..MAX_NAMED_COLORS {
            assert!(l.append(Some(b"c"), Some(&[i as u16, 0, 0]), Some(&[i as u16])));
        }
        assert_eq!(l.count(), 65536);
        assert!(!l.append(Some(b"late"), None, None));
        assert!(!l.append(Some(b"later"), None, None));
        assert_eq!(l.count(), 65536);
        assert_eq!(l.info(65535).unwrap().pcs, [65535, 0, 0]);
        assert_eq!(l.info(65535).unwrap().colorant, &[65535]);
    }

    #[test]
    fn index_is_first_case_insensitive_match() {
        let mut l = NamedColorList::alloc(0, 0, b"", b"").unwrap();
        for n in [&b"Cyan"[..], b"magenta", b"CYAN", b"Yellow"] {
            assert!(l.append(Some(n), None, None));
        }
        assert_eq!(l.index_of(b"cyan"), Some(0));
        assert_eq!(l.index_of(b"MAGENTA"), Some(1));
        assert_eq!(l.index_of(b"yElLoW"), Some(3));
        assert_eq!(l.index_of(b"black"), None);
        assert_eq!(l.index_of(b""), None);
    }

    #[test]
    fn index_search_stops_at_nul_and_needs_full_length() {
        let mut l = NamedColorList::alloc(0, 0, b"", b"").unwrap();
        assert!(l.append(Some(b"ab"), None, None));
        assert!(l.append(Some(b""), None, None));
        assert_eq!(l.index_of(b"ab\0zz"), Some(0));
        assert_eq!(l.index_of(b"a"), None);
        assert_eq!(l.index_of(b"\0"), Some(1));
        assert_eq!(l.index_of(b"abc"), None);
    }

    #[test]
    fn dup_is_deep_and_independent() {
        let mut l = NamedColorList::alloc(3, 2, b"pre", b"suf").unwrap();
        assert!(l.append(Some(b"one"), Some(&[1, 1, 1]), Some(&[5, 6])));
        let d = l.dup();
        assert!(l.append(Some(b"two"), None, None));
        assert_eq!(d.count(), 1);
        assert_eq!(d.info(0), l.info(0));
        assert_eq!(d.prefix(), b"pre");
        assert_eq!(d.suffix(), b"suf");
        assert_eq!(d.colorant_count(), 2);
        l.free();
        assert_eq!(names(&d), alloc::vec![b"one".to_vec()]);
    }
}
