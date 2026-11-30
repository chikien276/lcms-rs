//! Differential tests for the pseq-dict unit: `lcms_core::named::{Seq, Dict}` against the C
//! `cmsAllocProfileSequenceDescription` / `cmsDupProfileSequenceDescription` and `cmsDict*` API
//! (src/cmsnamed.c, built unmodified). The C externs are declared here, as in `mlu_store.rs`, because
//! `ffi.rs` belongs to the diff-harness unit.
//!
//! Compared: NULL-ness of every return value, descriptor fields, every stored MLU through its
//! translation codes, and dictionary list order, names, values and display MLUs after build, dup and
//! dup-of-dup. The public `cmsDICTentry` and `cmsPSEQDESC` layouts are mirrored with `#[repr(C)]`.
#![allow(non_snake_case)]
use core::ffi::{c_char, c_void};

use lcms_core::named::{Dict, Mlu, Seq};
use lcms_core::sig::TechnologySig;
use lcms_core::types::ProfileId;
use proptest::prelude::*;

// The whole archive is pulled in: nothing else references cmsnamed.o from the Rust side.
#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn cmsMLUalloc(ctx: *mut c_void, n_items: u32) -> *mut c_void;
    fn cmsMLUfree(mlu: *mut c_void);
    fn cmsMLUsetASCII(mlu: *mut c_void, lang: *const c_char, country: *const c_char, s: *const c_char)
        -> i32;
    fn cmsMLUtranslationsCount(mlu: *const c_void) -> u32;
    fn cmsMLUtranslationsCodes(mlu: *const c_void, idx: u32, lang: *mut c_char, country: *mut c_char) -> i32;

    fn cmsAllocProfileSequenceDescription(ctx: *mut c_void, n: u32) -> *mut CSeq;
    fn cmsFreeProfileSequenceDescription(p: *mut CSeq);
    fn cmsDupProfileSequenceDescription(p: *const CSeq) -> *mut CSeq;

    fn cmsDictAlloc(ctx: *mut c_void) -> *mut c_void;
    fn cmsDictFree(h: *mut c_void);
    fn cmsDictAddEntry(
        h: *mut c_void,
        name: *const i32,
        value: *const i32,
        display_name: *const c_void,
        display_value: *const c_void,
    ) -> i32;
    fn cmsDictDup(h: *mut c_void) -> *mut c_void;
    fn cmsDictGetEntryList(h: *mut c_void) -> *const CDictEntry;
    fn cmsDictNextEntry(e: *const CDictEntry) -> *const CDictEntry;
}

/// `cmsSEQ`: `{ cmsUInt32Number n; cmsContext ContextID; cmsPSEQDESC* seq; }`
#[repr(C)]
struct CSeq {
    n: u32,
    context_id: *mut c_void,
    seq: *mut CPseqDesc,
}

/// `cmsPSEQDESC`. `cmsProfileID` is a union whose first view is `ID8[16]`, so it is a plain byte array.
#[repr(C)]
#[derive(Clone, Copy)]
struct CPseqDesc {
    device_mfg: u32,
    device_model: u32,
    attributes: u64,
    technology: u32,
    profile_id: [u8; 16],
    manufacturer: *mut c_void,
    model: *mut c_void,
    description: *mut c_void,
}

/// `cmsDICTentry`
#[repr(C)]
struct CDictEntry {
    next: *const CDictEntry,
    display_name: *const c_void,
    display_value: *const c_void,
    name: *const i32,
    value: *const i32,
}

/// Owns a C `cmsMLU*` and frees it on drop, unless `into_raw` hands ownership to a C container.
struct CMlu(*mut c_void);

impl CMlu {
    fn new() -> Self {
        let p = unsafe { cmsMLUalloc(core::ptr::null_mut(), 0) };
        assert!(!p.is_null());
        CMlu(p)
    }

    fn into_raw(self) -> *mut c_void {
        let p = self.0;
        core::mem::forget(self);
        p
    }
}

impl Drop for CMlu {
    fn drop(&mut self) {
        unsafe { cmsMLUfree(self.0) }
    }
}

/// Owns a C `cmsSEQ*`.
struct CSeqGuard(*mut CSeq);

impl Drop for CSeqGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { cmsFreeProfileSequenceDescription(self.0) }
        }
    }
}

/// Owns a C dictionary handle.
struct CDict(*mut c_void);

impl CDict {
    fn new() -> Self {
        let h = unsafe { cmsDictAlloc(core::ptr::null_mut()) };
        assert!(!h.is_null());
        CDict(h)
    }

    fn dup(&self) -> CDict {
        let h = unsafe { cmsDictDup(self.0) };
        assert!(!h.is_null());
        CDict(h)
    }

    fn view(&self) -> Vec<View> {
        let mut out = Vec::new();
        unsafe {
            let mut e = cmsDictGetEntryList(self.0);
            while !e.is_null() {
                let ce = &*e;
                out.push(View {
                    name: read_wstr(ce.name),
                    value: if ce.value.is_null() { None } else { Some(read_wstr(ce.value)) },
                    display_name: c_codes_opt(ce.display_name),
                    display_value: c_codes_opt(ce.display_value),
                });
                e = cmsDictNextEntry(e);
            }
        }
        out
    }
}

impl Drop for CDict {
    fn drop(&mut self) {
        unsafe { cmsDictFree(self.0) }
    }
}

/// Snapshot of one dictionary entry, comparable between Rust and C.
#[derive(Debug, PartialEq, Eq)]
struct View {
    name: Vec<i32>,
    value: Option<Vec<i32>>,
    display_name: Option<Vec<Codes>>,
    display_value: Option<Vec<Codes>>,
}

type Codes = ([u8; 3], [u8; 3]);

/// Reads a NUL-terminated `wchar_t` string.
///
/// SAFETY: `p` must point to a NUL-terminated array of `wchar_t` (C dictionary names and values always are).
unsafe fn read_wstr(p: *const i32) -> Vec<i32> {
    let mut v = Vec::new();
    let mut i = 0usize;
    loop {
        // SAFETY: the caller guarantees NUL termination, so every index up to the NUL is in bounds.
        let c = unsafe { *p.add(i) };
        if c == 0 {
            return v;
        }
        v.push(c);
        i += 1;
    }
}

/// Translation codes of a C MLU; an empty list for NULL.
///
/// SAFETY: `p` is NULL or a live `cmsMLU*`.
unsafe fn c_codes(p: *const c_void) -> Vec<Codes> {
    if p.is_null() {
        return Vec::new();
    }
    // SAFETY: `p` is a live cmsMLU (checked non-NULL above).
    let n = unsafe { cmsMLUtranslationsCount(p) };
    (0..n)
        .map(|i| {
            let mut lang = [0 as c_char; 3];
            let mut country = [0 as c_char; 3];
            // SAFETY: `p` is live, and both out buffers hold three chars.
            let ok = unsafe { cmsMLUtranslationsCodes(p, i, lang.as_mut_ptr(), country.as_mut_ptr()) };
            assert!(ok != 0);
            (
                [lang[0] as u8, lang[1] as u8, lang[2] as u8],
                [country[0] as u8, country[1] as u8, country[2] as u8],
            )
        })
        .collect()
}

/// SAFETY: `p` is NULL or a live `cmsMLU*`.
unsafe fn c_codes_opt(p: *const c_void) -> Option<Vec<Codes>> {
    if p.is_null() {
        None
    } else {
        // SAFETY: forwarded from the caller; `p` is live and non-NULL.
        Some(unsafe { c_codes(p) })
    }
}

/// Translation codes of a Rust MLU.
fn r_codes(m: &Mlu) -> Vec<Codes> {
    (0..m.translations_count()).map(|i| m.translations_codes(i).unwrap()).collect()
}

fn r_codes_opt(m: &Option<Mlu>) -> Option<Vec<Codes>> {
    m.as_ref().map(r_codes)
}

fn rust_view(d: &Dict) -> Vec<View> {
    d.iter()
        .map(|e| View {
            name: e.name.clone(),
            value: e.value.clone(),
            display_name: r_codes_opt(&e.display_name),
            display_value: r_codes_opt(&e.display_value),
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Inputs

const LANGS: [[u8; 3]; 5] = [[b'e', b'n', 0], [b'f', b'r', 0], [b'd', b'e', 0], [0, 0, 0], [b'e', 0, 0]];
const COUNTRIES: [[u8; 3]; 3] = [[b'U', b'S', 0], [b'G', b'B', 0], [0, 0, 0]];

fn cstr(bytes: &[u8]) -> Vec<u8> {
    let mut v = bytes.to_vec();
    v.push(0);
    v
}

/// A sequence of `set_ascii` operations that builds one MLU on both sides.
#[derive(Debug, Clone)]
struct MluSpec(Vec<(usize, usize, Vec<u8>)>);

/// Builds the same MLU in Rust and in C. The two sides must agree on every setter result.
fn build_mlu(spec: &MluSpec) -> (Mlu, CMlu) {
    let mut r = Mlu::alloc(0);
    let c = CMlu::new();
    for (l, k, s) in &spec.0 {
        let lang = LANGS[*l];
        let country = COUNTRIES[*k];
        let rs = r.set_ascii(&lang, &country, s);
        let cs = cstr(s);
        let rc = unsafe { cmsMLUsetASCII(c.0, lang.as_ptr() as _, country.as_ptr() as _, cs.as_ptr() as _) };
        assert_eq!(rs, rc != 0, "set_ascii return value");
    }
    (r, c)
}

fn mlu_spec() -> impl Strategy<Value = MluSpec> {
    let li = 0..LANGS.len();
    let ci = 0..COUNTRIES.len();
    prop::collection::vec((li, ci, prop::collection::vec(1u8..=255, 0..12)), 0..4).prop_map(MluSpec)
}

/// Wide-char strings with NULs, surrogates, negative values and astral code points.
fn wide_vec() -> impl Strategy<Value = Vec<i32>> {
    let elem = prop_oneof![
        6 => 1i32..0x80,
        1 => Just(0i32),
        1 => Just(-2i32),
        1 => Just(0xd800i32),
        1 => Just(0xdc00i32),
        1 => Just(0x10000i32),
        1 => 0i32..0x12000,
    ];
    prop::collection::vec(elem, 0..8)
}

#[derive(Debug, Clone)]
struct DescSpec {
    mfg: u32,
    model: u32,
    attributes: u64,
    technology: u32,
    profile_id: [u8; 16],
    // manufacturer, model, description. None is a NULL pointer.
    mlus: [Option<MluSpec>; 3],
}

fn desc_spec() -> impl Strategy<Value = DescSpec> {
    (
        any::<u32>(),
        any::<u32>(),
        any::<u64>(),
        any::<u32>(),
        prop::array::uniform16(any::<u8>()),
        prop::option::of(mlu_spec()),
        prop::option::of(mlu_spec()),
        prop::option::of(mlu_spec()),
    )
        .prop_map(|(mfg, model, attributes, technology, profile_id, a, b, c)| DescSpec {
            mfg,
            model,
            attributes,
            technology,
            profile_id,
            mlus: [a, b, c],
        })
}

#[derive(Debug, Clone)]
struct EntrySpec {
    name: Vec<i32>,
    value: Option<Vec<i32>>,
    display_name: Option<MluSpec>,
    display_value: Option<MluSpec>,
}

fn entry_spec() -> impl Strategy<Value = EntrySpec> {
    (wide_vec(), prop::option::of(wide_vec()), prop::option::of(mlu_spec()), prop::option::of(mlu_spec()))
        .prop_map(|(name, value, display_name, display_value)| EntrySpec {
            name,
            value,
            display_name,
            display_value,
        })
}

/// C requires a NUL terminator. Rust takes the slice and stops at the first NUL or at its end.
fn nul_terminated(v: &[i32]) -> Vec<i32> {
    let mut w = v.to_vec();
    w.push(0);
    w
}

/// Turns a spec into a C MLU pointer (owned by the caller's container) and a Rust MLU.
fn build_opt(spec: &Option<MluSpec>) -> (Option<Mlu>, Option<CMlu>) {
    match spec {
        Some(s) => {
            let (r, c) = build_mlu(s);
            (Some(r), Some(c))
        }
        None => (None, None),
    }
}

fn opt_ptr(c: &Option<CMlu>) -> *const c_void {
    c.as_ref().map_or(core::ptr::null(), |c| c.0)
}

// ---------------------------------------------------------------------------------------------
// Tests

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    /// NULL-ness of `cmsAllocProfileSequenceDescription` matches `Seq::alloc`, and the length is right.
    #[test]
    fn seq_alloc_matches_c(n in prop_oneof![
        Just(0u32), Just(1u32), Just(254u32), Just(255u32), Just(256u32), Just(u32::MAX), 0u32..=300
    ]) {
        let p = CSeqGuard(unsafe { cmsAllocProfileSequenceDescription(core::ptr::null_mut(), n) });
        let r = Seq::alloc(n);
        prop_assert_eq!(r.is_some(), !p.0.is_null(), "alloc({}) presence", n);
        if let Some(r) = r {
            let cn = unsafe { (*p.0).n };
            prop_assert_eq!(r.seq.len() as u32, cn);
            for d in &r.seq {
                prop_assert_eq!(d.device_mfg, 0);
                prop_assert_eq!(d.attributes, 0);
                prop_assert!(d.manufacturer.translations_count() == 0);
            }
        }
    }

    /// Fills descriptors with the same fields and MLUs on both sides, then duplicates. Presence, every
    /// field and every stored MLU's codes must match, and NULL MLUs stay NULL (empty on the Rust side).
    #[test]
    fn seq_fill_and_dup_match_c(descs in prop::collection::vec(desc_spec(), 1..=5)) {
        let n = descs.len() as u32;
        let p = CSeqGuard(unsafe { cmsAllocProfileSequenceDescription(core::ptr::null_mut(), n) });
        prop_assert!(!p.0.is_null());
        let mut rs = Seq::alloc(n).unwrap();

        for (i, spec) in descs.iter().enumerate() {
            let (m0, c0) = build_opt(&spec.mlus[0]);
            let (m1, c1) = build_opt(&spec.mlus[1]);
            let (m2, c2) = build_opt(&spec.mlus[2]);
            // The C descriptor takes ownership of these pointers: cmsFreeProfileSequenceDescription frees them.
            let (p0, p1, p2) = (
                c0.map_or(core::ptr::null_mut(), CMlu::into_raw),
                c1.map_or(core::ptr::null_mut(), CMlu::into_raw),
                c2.map_or(core::ptr::null_mut(), CMlu::into_raw),
            );
            // SAFETY: `p.0` is a live cmsSEQ with `n` descriptors, and `i < n`.
            unsafe {
                let d = (*p.0).seq.add(i);
                (*d).device_mfg = spec.mfg;
                (*d).device_model = spec.model;
                (*d).attributes = spec.attributes;
                (*d).technology = spec.technology;
                (*d).profile_id = spec.profile_id;
                (*d).manufacturer = p0;
                (*d).model = p1;
                (*d).description = p2;
            }

            let r = &mut rs.seq[i];
            r.device_mfg = spec.mfg;
            r.device_model = spec.model;
            r.attributes = spec.attributes;
            r.technology = TechnologySig(spec.technology);
            r.profile_id = ProfileId(spec.profile_id);
            r.manufacturer = m0.unwrap_or_default();
            r.model = m1.unwrap_or_default();
            r.description = m2.unwrap_or_default();
        }

        let rd = rs.dup();
        let cd = CSeqGuard(unsafe { cmsDupProfileSequenceDescription(p.0) });
        prop_assert_eq!(rd.is_some(), !cd.0.is_null(), "dup presence");

        if let Some(rd) = rd {
            prop_assert_eq!(rd.seq.len() as u32, unsafe { (*cd.0).n });
            for (i, r) in rd.seq.iter().enumerate() {
                unsafe {
                    let c = *(*cd.0).seq.add(i);
                    prop_assert_eq!(r.device_mfg, c.device_mfg, "deviceMfg {}", i);
                    prop_assert_eq!(r.device_model, c.device_model, "deviceModel {}", i);
                    prop_assert_eq!(r.attributes, c.attributes, "attributes {}", i);
                    prop_assert_eq!(r.technology.0, c.technology, "technology {}", i);
                    prop_assert_eq!(r.profile_id.0, c.profile_id, "ProfileID {}", i);
                    prop_assert_eq!(r_codes(&r.manufacturer), c_codes(c.manufacturer), "manufacturer {}", i);
                    prop_assert_eq!(r_codes(&r.model), c_codes(c.model), "model {}", i);
                    prop_assert_eq!(r_codes(&r.description), c_codes(c.description), "description {}", i);
                    // A NULL MLU duplicates to NULL, and so does an empty one.
                    prop_assert_eq!(c.manufacturer.is_null(), r.manufacturer.translations_count() == 0);
                    prop_assert_eq!(c.model.is_null(), r.model.translations_count() == 0);
                    prop_assert_eq!(c.description.is_null(), r.description.translations_count() == 0);
                }
            }
        }
    }

    /// Builds a dictionary with the same entries on both sides. The list order, names, values and
    /// display MLUs must match after the build, after one dup and after a dup of the dup.
    #[test]
    fn dict_build_and_dup_match_c(entries in prop::collection::vec(entry_spec(), 0..6)) {
        let mut rust = Dict::alloc();
        let c = CDict::new();
        for e in &entries {
            let name = nul_terminated(&e.name);
            let value = e.value.as_ref().map(|v| nul_terminated(v));
            let (rdn, cdn) = build_opt(&e.display_name);
            let (rdv, cdv) = build_opt(&e.display_value);
            let value_ptr = value.as_ref().map_or(core::ptr::null(), |v| v.as_ptr());
            let rc = unsafe {
                cmsDictAddEntry(c.0, name.as_ptr(), value_ptr, opt_ptr(&cdn) as _, opt_ptr(&cdv) as _)
            };
            let ok = rust.add_entry(&e.name, e.value.as_deref(), rdn.as_ref(), rdv.as_ref());
            prop_assert_eq!(ok, rc != 0, "add_entry return value");
        }
        let rv = rust_view(&rust);
        let cv = c.view();
        prop_assert_eq!(&rv, &cv, "after build");
        prop_assert_eq!(rust.len(), cv.len());

        let rd = rust.dup();
        let cd = c.dup();
        prop_assert_eq!(rust_view(&rd), cd.view(), "after dup");

        let rdd = rd.dup();
        let cdd = cd.dup();
        prop_assert_eq!(rust_view(&rdd), cdd.view(), "after dup of dup");
        prop_assert_eq!(&rust_view(&rdd), &rv, "dup of dup restores the original order");
    }
}

/// A `cmsSEQ` whose `n` is 0 cannot be produced by the allocator. `cmsDupProfileSequenceDescription`
/// still fails for it (`_cmsCalloc(0, ...)` is NULL), and so must `Seq::dup`.
#[test]
fn seq_dup_with_zero_descriptors_fails_in_both() {
    let p = CSeqGuard(unsafe { cmsAllocProfileSequenceDescription(core::ptr::null_mut(), 2) });
    assert!(!p.0.is_null());
    unsafe { (*p.0).n = 0 };
    let cd = unsafe { cmsDupProfileSequenceDescription(p.0) };
    assert!(cd.is_null());
    unsafe { (*p.0).n = 2 };

    let rs = Seq { seq: Vec::new() };
    assert!(rs.dup().is_none());
}

/// Empty dictionaries: alloc, iterate and dup, on both sides.
#[test]
fn dict_empty_matches_c() {
    let c = CDict::new();
    assert!(c.view().is_empty());
    assert!(c.dup().view().is_empty());
    let rust = Dict::alloc();
    assert!(rust_view(&rust.dup()).is_empty());
}
