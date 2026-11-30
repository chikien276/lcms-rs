//! Differential tests for the namedcolor-list unit: `lcms_core::named::NamedColorList` against the C
//! `cmsNAMEDCOLORLIST` API (src/cmsnamed.c, built unmodified through shim_named.c).
//!
//! Covered: allocation limits, appends (name, PCS, colorant, NUL and length truncation), `cmsNamedColorInfo`
//! for every index and one out-of-range index, duplication, `cmsNamedColorIndex` (case-insensitive search),
//! and the 65536-color cap. The C externs are declared here because `ffi.rs` belongs to the diff-harness unit.
#![allow(non_snake_case)]
use core::ffi::{c_char, c_void};

use lcms_core::named::NamedColorList;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn cmsAllocNamedColorList(
        ctx: *mut c_void,
        n: u32,
        colorant_count: u32,
        prefix: *const c_char,
        suffix: *const c_char,
    ) -> *mut c_void;
    fn cmsFreeNamedColorList(v: *mut c_void);
    fn cmsDupNamedColorList(v: *const c_void) -> *mut c_void;
    fn cmsAppendNamedColor(v: *mut c_void, name: *const c_char, pcs: *const u16, colorant: *const u16)
        -> i32;
    fn cmsNamedColorCount(v: *const c_void) -> u32;
    fn cmsNamedColorInfo(
        v: *const c_void,
        n: u32,
        name: *mut c_char,
        prefix: *mut c_char,
        suffix: *mut c_char,
        pcs: *mut u16,
        colorant: *mut u16,
    ) -> i32;
    fn cmsNamedColorIndex(v: *const c_void, name: *const c_char) -> i32;
}

/// Owns a C `cmsNAMEDCOLORLIST` and frees it on drop.
struct CNcl(*mut c_void);

impl Drop for CNcl {
    fn drop(&mut self) {
        unsafe { cmsFreeNamedColorList(self.0) }
    }
}

/// NUL-terminated copy of `bytes`, so C sees the same string Rust sees (Rust stops at the first NUL too).
fn cstr(bytes: &[u8]) -> Vec<u8> {
    let mut v = bytes.to_vec();
    v.push(0);
    v
}

fn c_alloc(n: u32, cc: u32, prefix: &[u8], suffix: &[u8]) -> Option<CNcl> {
    let p = cstr(prefix);
    let s = cstr(suffix);
    let h = unsafe { cmsAllocNamedColorList(core::ptr::null_mut(), n, cc, p.as_ptr() as _, s.as_ptr() as _) };
    (!h.is_null()).then_some(CNcl(h))
}

fn c_dup(h: &CNcl) -> CNcl {
    let d = unsafe { cmsDupNamedColorList(h.0) };
    assert!(!d.is_null());
    CNcl(d)
}

fn c_append(h: &mut CNcl, name: Option<&[u8]>, pcs: Option<&[u16; 3]>, colorant: Option<&[u16; 16]>) -> bool {
    let nm = name.map(cstr);
    let rc = unsafe {
        cmsAppendNamedColor(
            h.0,
            nm.as_ref().map_or(core::ptr::null(), |v| v.as_ptr() as *const c_char),
            pcs.map_or(core::ptr::null(), |p| p.as_ptr()),
            colorant.map_or(core::ptr::null(), |c| c.as_ptr()),
        )
    };
    rc != 0
}

fn c_count(h: &CNcl) -> u32 {
    unsafe { cmsNamedColorCount(h.0) }
}

fn c_index(h: &CNcl, name: &[u8]) -> i32 {
    let s = cstr(name);
    unsafe { cmsNamedColorIndex(h.0, s.as_ptr() as *const c_char) }
}

/// A C string buffer read up to its NUL.
fn cbuf(b: &[c_char]) -> Vec<u8> {
    let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    b[..n].iter().map(|&c| c as u8).collect()
}

#[derive(Debug, PartialEq)]
struct CInfo {
    name: Vec<u8>,
    prefix: Vec<u8>,
    suffix: Vec<u8>,
    pcs: [u16; 3],
    colorant: Vec<u16>,
}

/// `cmsNamedColorInfo` with buffers sized as the C API expects (256, 33, 33, 3, 16). Returns `None` on FALSE.
fn c_info(h: &CNcl, i: u32, cc: u32) -> Option<CInfo> {
    let mut name = [0 as c_char; 256];
    let mut prefix = [0 as c_char; 33];
    let mut suffix = [0 as c_char; 33];
    let mut pcs = [0xBEEFu16; 3];
    let mut colorant = [0xBEEFu16; 16];
    let ok = unsafe {
        cmsNamedColorInfo(
            h.0,
            i,
            name.as_mut_ptr(),
            prefix.as_mut_ptr(),
            suffix.as_mut_ptr(),
            pcs.as_mut_ptr(),
            colorant.as_mut_ptr(),
        )
    };
    if ok == 0 {
        return None;
    }
    Some(CInfo {
        name: cbuf(&name),
        prefix: cbuf(&prefix),
        suffix: cbuf(&suffix),
        pcs,
        colorant: colorant[..cc as usize].to_vec(),
    })
}

/// Compares every index in `0..=count` (the last one is out of range) between the Rust and C lists.
fn assert_same(r: &NamedColorList, c: &CNcl, cc: u32) -> Result<(), TestCaseError> {
    prop_assert_eq!(r.count(), c_count(c), "count");
    prop_assert_eq!(r.colorant_count(), cc, "colorant count");
    for i in 0..=r.count() {
        let ri = r.info(i).map(|x| CInfo {
            name: x.name.to_vec(),
            prefix: x.prefix.to_vec(),
            suffix: x.suffix.to_vec(),
            pcs: x.pcs,
            colorant: x.colorant.to_vec(),
        });
        let ci = c_info(c, i, cc);
        prop_assert_eq!(&ri, &ci, "info at index {}", i);
    }
    Ok(())
}

fn ascii_flip(s: &[u8], mode: u8) -> Vec<u8> {
    s.iter()
        .enumerate()
        .map(|(i, &b)| match mode {
            0 => b.to_ascii_uppercase(),
            1 => b.to_ascii_lowercase(),
            _ => {
                if i % 2 == 0 {
                    b.to_ascii_uppercase()
                } else {
                    b.to_ascii_lowercase()
                }
            }
        })
        .collect()
}

/// Bytes for names and affixes: mostly NUL-free, sometimes with NULs (C stops there).
fn text(max: usize) -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        3 => prop::collection::vec(1u8..=255, 0..max),
        1 => prop::collection::vec(any::<u8>(), 0..max),
    ]
}

/// Names: absent, short, long (past the 255-byte cap), or containing NULs and high bytes.
fn name_strategy() -> impl Strategy<Value = Option<Vec<u8>>> {
    prop_oneof![
        1 => Just(None),
        4 => prop::collection::vec(1u8..=255, 0..40).prop_map(Some),
        2 => prop::collection::vec(1u8..=255, 240..300).prop_map(Some),
        2 => prop::collection::vec(any::<u8>(), 0..40).prop_map(Some),
    ]
}

type Append = (Option<Vec<u8>>, Option<[u16; 3]>, Option<[u16; 16]>);

fn append_strategy() -> impl Strategy<Value = Append> {
    (name_strategy(), prop::option::of(any::<[u16; 3]>()), prop::option::of(any::<[u16; 16]>()))
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Random alloc/append sequences, then full comparison: infos, out-of-range info, dup, and index search.
    #[test]
    fn list_matches_c(
        n in 0u32..200,
        cc in 0u32..=17,
        prefix in text(50),
        suffix in text(50),
        appends in prop::collection::vec(append_strategy(), 0..40),
    ) {
        let r = NamedColorList::alloc(n, cc, &prefix, &suffix);
        let c = c_alloc(n, cc, &prefix, &suffix);
        prop_assert_eq!(r.is_some(), c.is_some(), "alloc success for n={} cc={}", n, cc);
        let (Some(mut r), Some(mut c)) = (r, c) else {
            return Ok(());
        };
        for (name, pcs, col) in &appends {
            let rr = r.append(name.as_deref(), pcs.as_ref(), col.as_ref().map(|a| &a[..]));
            let rc = c_append(&mut c, name.as_deref(), pcs.as_ref(), col.as_ref());
            prop_assert_eq!(rr, rc, "append result");
        }
        assert_same(&r, &c, cc)?;

        // Duplicate: the copy must match C's copy (and the original).
        let rd = r.dup();
        let cd = c_dup(&c);
        assert_same(&rd, &cd, cc)?;

        // Name search: every stored name in several cases, with a NUL-suffixed variant, plus a random probe.
        for i in 0..r.count() {
            let stored = r.info(i).unwrap().name.to_vec();
            let mut probes = vec![stored.clone(), ascii_flip(&stored, 0), ascii_flip(&stored, 1), ascii_flip(&stored, 2)];
            let mut with_nul = stored.clone();
            with_nul.extend_from_slice(b"\0tail");
            probes.push(with_nul);
            for p in probes {
                let want = r.index_of(&p).map_or(-1, |x| x as i32);
                prop_assert_eq!(want, c_index(&c, &p), "index of {:?}", p);
            }
        }
        let fixed: [&[u8]; 4] = [b"", b"\0", b"no such color", b"Z\xff"];
        for probe in fixed {
            let want = r.index_of(probe).map_or(-1, |x| x as i32);
            prop_assert_eq!(want, c_index(&c, probe), "index of {:?}", probe);
        }
    }
}

#[test]
fn alloc_boundaries_match_c() {
    for (n, cc) in [
        (0u32, 0u32),
        (1, 0),
        (64, 3),
        (65535, 16),
        (65536, 0),
        (65536, 16),
        (65537, 0),
        (0, 16),
        (0, 17),
        (5, 255),
    ] {
        let r = NamedColorList::alloc(n, cc, b"", b"");
        let c = c_alloc(n, cc, b"", b"");
        assert_eq!(r.is_some(), c.is_some(), "alloc n={n} cc={cc}");
    }
}

#[test]
fn affix_truncation_matches_c() {
    let long = [b'q'; 45];
    let with_nul = b"abc\0def";
    for (p, s) in [(&long[..], &with_nul[..]), (&b""[..], &b"x"[..]), (&[b'z'; 32][..], &[b'w'; 33][..])] {
        let r = NamedColorList::alloc(0, 0, p, s).unwrap();
        let c = c_alloc(0, 0, p, s).unwrap();
        assert_same(&r, &c, 0).unwrap();
    }
}

#[test]
fn cap_at_65536_colors_matches_c() {
    let (n, cc) = (65536u32, 2u32);
    let mut r = NamedColorList::alloc(n, cc, b"P", b"S").unwrap();
    let mut c = c_alloc(n, cc, b"P", b"S").unwrap();
    for i in 0..65536u32 {
        let name = format!("c{i}");
        let pcs = [i as u16, (i >> 16) as u16, 7];
        let col = {
            let mut a = [0u16; 16];
            a[0] = i as u16;
            a[1] = 0xFFFF;
            a
        };
        assert!(r.append(Some(name.as_bytes()), Some(&pcs), Some(&col)), "rust append {i}");
        assert!(c_append(&mut c, Some(name.as_bytes()), Some(&pcs), Some(&col)), "c append {i}");
    }
    // Spot-check the first and last colors while C's list is still readable.
    for i in [0u32, 65535] {
        assert_eq!(
            r.info(i).map(|x| (x.name.to_vec(), x.pcs, x.colorant.to_vec())),
            c_info(&c, i, cc).map(|x| (x.name, x.pcs, x.colorant)),
            "info at {i}"
        );
    }
    // The 65537th color is refused by both. After the refusal C's list has a freed array and must not be read,
    // so only the counts are compared.
    assert!(!r.append(Some(b"late"), None, None));
    assert!(!c_append(&mut c, Some(b"late"), None, None));
    assert_eq!(r.count(), 65536);
    assert_eq!(c_count(&c), 65536);
    assert_eq!(r.info(65535).unwrap().name, b"c65535");
}

#[test]
fn cap_spot_checks_before_refusal_match_c() {
    // A list one color short of the cap: appends up to 65535 succeed, and every readable index matches C.
    let mut r = NamedColorList::alloc(0, 1, b"", b"").unwrap();
    let mut c = c_alloc(0, 1, b"", b"").unwrap();
    for i in 0..65535u32 {
        let mut col = [0u16; 16];
        col[0] = i as u16;
        assert!(r.append(None, None, Some(&col)));
        assert!(c_append(&mut c, None, None, Some(&col)));
    }
    assert_eq!(r.count(), 65535);
    assert_eq!(c_count(&c), 65535);
    for i in [0u32, 1, 255, 256, 32767, 65534] {
        let rr = r.info(i).map(|x| x.colorant.to_vec());
        let cc = c_info(&c, i, 1).map(|x| x.colorant);
        assert_eq!(rr, cc, "colorant at {i}");
    }
}
