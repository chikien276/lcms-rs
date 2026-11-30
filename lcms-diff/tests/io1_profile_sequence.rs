//! Differential tests for the io1-profile-sequence unit: `lcms_core::iccio::seq` against the C
//! `_cmsReadProfileSequence`, `_cmsWriteProfileSequence` and `_cmsCompileProfileSequence` (src/cmsio1.c,
//! built unmodified). `GetMLUFromProfile` is static and is reached through `_cmsCompileProfileSequence`.
//!
//! Profiles are made by the C writer (placeholder, header setters, `cmsWriteTag` / `cmsWriteRawTag`, save
//! to memory). Each image is then opened on both sides, so both readers see the same bytes. Compared: NULL-ness,
//! every descriptor field, each MLU through its translation codes and ASCII text, the raw bytes of `pseq` and
//! `psid` after a write, and the write status.
#![allow(non_snake_case)]
use core::ffi::{c_char, c_void};
use std::ptr::null_mut;

use lcms_core::context::Context;
use lcms_core::iccio::seq::{compile_profile_sequence, read_profile_sequence, write_profile_sequence};
use lcms_core::named::{Mlu, ProfileSeqDesc, Seq};
use lcms_core::profile::Profile;
use lcms_core::sig::{TagSig, TechnologySig};
use lcms_core::types::ProfileId;
use lcms_diff::ffi::save_profile_to_vec;
use proptest::prelude::*;

type H = *mut c_void;
type Codes = ([u8; 3], [u8; 3]);

extern "C" {
    fn cmsCreateProfilePlaceholder(ctx: *mut c_void) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsSetEncodedICCversion(h: H, v: u32);
    fn cmsSetHeaderAttributes(h: H, attributes: u64);
    fn cmsSetHeaderManufacturer(h: H, m: u32);
    fn cmsSetHeaderModel(h: H, m: u32);
    fn cmsSetHeaderProfileID(h: H, id: *mut u8);
    fn cmsSetDeviceClass(h: H, sig: u32);
    fn cmsSetColorSpace(h: H, sig: u32);
    fn cmsSetPCS(h: H, sig: u32);
    fn cmsWriteTag(h: H, sig: u32, data: *const c_void) -> i32;
    fn cmsWriteRawTag(h: H, sig: u32, data: *const u8, n: u32) -> i32;
    fn cmsReadRawTag(h: H, sig: u32, data: *mut u8, n: u32) -> u32;

    fn cmsMLUalloc(ctx: *mut c_void, n_items: u32) -> *mut c_void;
    fn cmsMLUfree(mlu: *mut c_void);
    fn cmsMLUsetASCII(mlu: *mut c_void, lang: *const c_char, country: *const c_char, s: *const c_char)
        -> i32;
    fn cmsMLUtranslationsCount(mlu: *const c_void) -> u32;
    fn cmsMLUtranslationsCodes(mlu: *const c_void, idx: u32, lang: *mut c_char, country: *mut c_char) -> i32;
    fn cmsMLUgetASCII(
        mlu: *const c_void,
        lang: *const c_char,
        country: *const c_char,
        buf: *mut c_char,
        n: u32,
    ) -> u32;

    fn cmsAllocProfileSequenceDescription(ctx: *mut c_void, n: u32) -> *mut CSeq;
    fn cmsFreeProfileSequenceDescription(p: *mut CSeq);

    fn _cmsReadProfileSequence(h: H) -> *mut CSeq;
    fn _cmsWriteProfileSequence(h: H, seq: *const CSeq) -> i32;
    fn _cmsCompileProfileSequence(ctx: *mut c_void, n: u32, hs: *mut H) -> *mut CSeq;
}

const PSEQ: u32 = 0x70736571; // profileSequenceDescTag
const PSID: u32 = 0x70736964; // profileSequenceIdTag
const MFG: u32 = 0x646D6E64; // deviceMfgDescTag
const MODEL: u32 = 0x646D6464; // deviceModelDescTag
const DESC: u32 = 0x64657363; // profileDescriptionTag
const TECH: u32 = 0x74656368; // technologyTag

const V2: u32 = 0x0210_0000;
const V3: u32 = 0x0300_0000;
const V4: u32 = 0x0400_0000;
const V43: u32 = 0x0430_0000;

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

// ---------------------------------------------------------------------------------------------------------
// Specs: one description of the data, turned into both a C object and a Rust object.

#[derive(Clone, Debug)]
struct Tr {
    lang: [u8; 2],
    country: [u8; 2],
    text: Vec<u8>,
}

/// `None` is a NULL MLU. `Some(vec![])` is an MLU with no translations, which both sides treat as empty.
type MluSpec = Option<Vec<Tr>>;

#[derive(Clone, Debug)]
struct DescSpec {
    mfg: u32,
    model: u32,
    attr: u64,
    tech: u32,
    id: [u8; 16],
    manu: MluSpec,
    model_m: MluSpec,
    desc: MluSpec,
}

#[derive(Clone, Debug)]
enum Blob {
    Absent,
    /// Written through the C writer. An empty list is treated as absent, to avoid half-written tags.
    Cooked(Vec<DescSpec>),
    /// Written as raw bytes, so any byte pattern can reach the reader.
    Raw(Vec<u8>),
}

#[derive(Clone, Debug)]
struct ProfSpec {
    version: u32,
    attr: u64,
    mfg: u32,
    model: u32,
    id: [u8; 16],
    tech: Option<u32>,
    manu: MluSpec,
    model_m: MluSpec,
    desc: MluSpec,
    pseq: Blob,
    psid: Blob,
}

fn lang_strat() -> impl Strategy<Value = [u8; 2]> {
    prop::sample::select(vec![*b"en", *b"fr", *b"de", *b"ja"])
}

fn country_strat() -> impl Strategy<Value = [u8; 2]> {
    prop::sample::select(vec![*b"US", *b"FR", *b"DE", *b"JP"])
}

fn tr_strat() -> impl Strategy<Value = Tr> {
    // Non-zero bytes only (the text is NUL terminated). High bytes are included on purpose: both sides
    // sign-extend them.
    (lang_strat(), country_strat(), prop::collection::vec(1u8..=255, 0..=8))
        .prop_map(|(lang, country, text)| Tr { lang, country, text })
}

/// Both sides refuse a second entry for the same language and country (C `AddMLUBlock`, Rust `add_block`),
/// so the list is deduplicated here and every translation is accepted.
fn mlu_strat() -> impl Strategy<Value = MluSpec> {
    prop::option::of(prop::collection::vec(tr_strat(), 0..=3).prop_map(|v| {
        let mut out: Vec<Tr> = Vec::new();
        for t in v {
            if !out.iter().any(|o| o.lang == t.lang && o.country == t.country) {
                out.push(t);
            }
        }
        out
    }))
}

fn desc_strat() -> impl Strategy<Value = DescSpec> {
    (
        any::<u32>(),
        any::<u32>(),
        any::<u64>(),
        any::<u32>(),
        any::<[u8; 16]>(),
        mlu_strat(),
        mlu_strat(),
        mlu_strat(),
    )
        .prop_map(|(mfg, model, attr, tech, id, manu, model_m, desc)| DescSpec {
            mfg,
            model,
            attr,
            tech,
            id,
            manu,
            model_m,
            desc,
        })
}

fn version_strat() -> impl Strategy<Value = u32> {
    prop_oneof![Just(V2), Just(V3), Just(V4), Just(V43)]
}

fn blob_strat(tag: &'static [u8; 4]) -> impl Strategy<Value = Blob> {
    prop_oneof![
        1 => Just(Blob::Absent),
        2 => prop::collection::vec(desc_strat(), 1..=3).prop_map(Blob::Cooked),
        2 => prop::collection::vec(any::<u8>(), 0..48).prop_map(move |body| {
            let mut b = tag.to_vec();
            b.extend_from_slice(&[0; 4]);
            b.extend(body);
            Blob::Raw(b)
        }),
    ]
}

/// Profiles for the read test: both sequence tags, plus a mirror option that gives `psid` the same count.
fn read_spec_strat() -> impl Strategy<Value = ProfSpec> {
    (version_strat(), blob_strat(b"pseq"), blob_strat(b"psid"), any::<bool>()).prop_map(
        |(version, pseq, psid, mirror)| {
            let psid = match (&pseq, mirror) {
                (Blob::Cooked(v), true) => Blob::Cooked(
                    v.iter().map(|d| DescSpec { id: [d.id[0].wrapping_add(1); 16], ..d.clone() }).collect(),
                ),
                _ => psid,
            };
            ProfSpec {
                version,
                attr: 0x0102_0304_0506_0708,
                mfg: 0x4150_504C,
                model: 1,
                id: [0x5A; 16],
                tech: None,
                manu: None,
                model_m: None,
                desc: None,
                pseq,
                psid,
            }
        },
    )
}

/// Profiles for the compile test: header fields and the tags it reads, with no sequence tags.
fn compile_spec_strat() -> impl Strategy<Value = ProfSpec> {
    (
        version_strat(),
        any::<u64>(),
        any::<u32>(),
        any::<u32>(),
        any::<[u8; 16]>(),
        prop::option::of(any::<u32>()),
        mlu_strat(),
        mlu_strat(),
        mlu_strat(),
    )
        .prop_map(|(version, attr, mfg, model, id, tech, manu, model_m, desc)| ProfSpec {
            version,
            attr,
            mfg,
            model,
            id,
            tech,
            manu,
            model_m,
            desc,
            pseq: Blob::Absent,
            psid: Blob::Absent,
        })
}

// ---------------------------------------------------------------------------------------------------------
// C-side builders. Each owned pointer is released by its caller.

/// C MLU from a spec, or NULL. The caller owns the result.
///
/// SAFETY: the C library is linked and the returned pointer is either NULL or a fresh `cmsMLU*`.
unsafe fn c_mlu(spec: &MluSpec) -> *mut c_void {
    let Some(trs) = spec else { return null_mut() };
    // SAFETY: the C allocator returns a fresh MLU that is released by the caller.
    let m = unsafe { cmsMLUalloc(null_mut(), 0) };
    assert!(!m.is_null());
    for t in trs {
        let lang = [t.lang[0] as c_char, t.lang[1] as c_char, 0];
        let country = [t.country[0] as c_char, t.country[1] as c_char, 0];
        let mut text = t.text.clone();
        text.push(0);
        // SAFETY: all three pointers are NUL terminated and live for the call.
        let ok =
            unsafe { cmsMLUsetASCII(m, lang.as_ptr(), country.as_ptr(), text.as_ptr() as *const c_char) };
        assert!(ok != 0);
    }
    m
}

/// C `cmsSEQ` from descriptor specs. The MLUs are owned by the sequence and freed by
/// `cmsFreeProfileSequenceDescription`. With no descriptors, `n` is 0.
///
/// SAFETY: the returned sequence is freed with `cmsFreeProfileSequenceDescription`.
unsafe fn c_seq(descs: &[DescSpec]) -> *mut CSeq {
    // SAFETY: the allocation is at least one entry, so writing `descs.len()` entries stays in bounds.
    unsafe {
        let s = cmsAllocProfileSequenceDescription(null_mut(), descs.len().max(1) as u32);
        assert!(!s.is_null());
        (*s).n = descs.len() as u32;
        for (i, d) in descs.iter().enumerate() {
            *(*s).seq.add(i) = CPseqDesc {
                device_mfg: d.mfg,
                device_model: d.model,
                attributes: d.attr,
                technology: d.tech,
                profile_id: d.id,
                manufacturer: c_mlu(&d.manu),
                model: c_mlu(&d.model_m),
                description: c_mlu(&d.desc),
            };
        }
        s
    }
}

fn write_blob(h: H, sig: u32, blob: &Blob) {
    match blob {
        Blob::Absent => {}
        Blob::Cooked(v) if v.is_empty() => {}
        Blob::Cooked(v) => {
            // SAFETY: `s` is freed right after the write; `cmsWriteTag` copies what it needs.
            unsafe {
                let s = c_seq(v);
                cmsWriteTag(h, sig, s as *const c_void);
                cmsFreeProfileSequenceDescription(s);
            }
        }
        Blob::Raw(b) => {
            // SAFETY: the slice is live for the call.
            unsafe { cmsWriteRawTag(h, sig, b.as_ptr(), b.len() as u32) };
        }
    }
}

/// Saved image of a C profile built from `spec`.
fn c_profile(spec: &ProfSpec) -> Vec<u8> {
    // SAFETY: the handle is closed at the end of this function; each owned MLU is freed after its write.
    unsafe {
        let h = cmsCreateProfilePlaceholder(null_mut());
        assert!(!h.is_null());
        cmsSetEncodedICCversion(h, spec.version);
        cmsSetHeaderAttributes(h, spec.attr);
        cmsSetHeaderManufacturer(h, spec.mfg);
        cmsSetHeaderModel(h, spec.model);
        let mut id = spec.id;
        cmsSetHeaderProfileID(h, id.as_mut_ptr());
        cmsSetDeviceClass(h, 0x6D6E_7472); // mntr
        cmsSetColorSpace(h, 0x5247_4220); // RGB
        cmsSetPCS(h, 0x5859_5A20); // XYZ

        if let Some(t) = spec.tech {
            cmsWriteTag(h, TECH, &t as *const u32 as *const c_void);
        }
        for (sig, m) in [(MFG, &spec.manu), (MODEL, &spec.model_m), (DESC, &spec.desc)] {
            let p = c_mlu(m);
            if !p.is_null() {
                cmsWriteTag(h, sig, p);
                cmsMLUfree(p);
            }
        }
        write_blob(h, PSEQ, &spec.pseq);
        write_blob(h, PSID, &spec.psid);

        let bytes = save_profile_to_vec(h);
        cmsCloseProfile(h);
        bytes
    }
}

// ---------------------------------------------------------------------------------------------------------
// Views: comparable snapshots of both sides.

type MluView = Vec<(Codes, Vec<u8>)>;

#[derive(Debug, PartialEq, Eq)]
struct DescView {
    mfg: u32,
    model: u32,
    attr: u64,
    tech: u32,
    id: [u8; 16],
    manu: MluView,
    model_m: MluView,
    desc: MluView,
}

/// Translation codes and ASCII text of every translation of a C MLU. A NULL MLU is empty.
///
/// SAFETY: `p` is NULL or a live `cmsMLU*`.
unsafe fn c_mlu_view(p: *const c_void) -> MluView {
    if p.is_null() {
        return Vec::new();
    }
    // SAFETY: `p` is live (checked above) and every buffer passed below is sized for the call.
    unsafe {
        (0..cmsMLUtranslationsCount(p))
            .map(|i| {
                let mut lang = [0 as c_char; 3];
                let mut country = [0 as c_char; 3];
                assert!(cmsMLUtranslationsCodes(p, i, lang.as_mut_ptr(), country.as_mut_ptr()) != 0);
                let n = cmsMLUgetASCII(p, lang.as_ptr(), country.as_ptr(), null_mut(), 0);
                let mut buf = vec![0 as c_char; n as usize];
                cmsMLUgetASCII(p, lang.as_ptr(), country.as_ptr(), buf.as_mut_ptr(), n);
                let text: Vec<u8> = buf.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
                let codes = (
                    [lang[0] as u8, lang[1] as u8, lang[2] as u8],
                    [country[0] as u8, country[1] as u8, country[2] as u8],
                );
                (codes, text)
            })
            .collect()
    }
}

fn r_mlu_view(m: &Mlu) -> MluView {
    (0..m.translations_count())
        .map(|i| {
            let (lang, country) = m.translations_codes(i).unwrap();
            let n = m.get_ascii(&lang[..2], &country[..2], None);
            let mut buf = vec![0u8; n as usize];
            m.get_ascii(&lang[..2], &country[..2], Some(&mut buf));
            let text: Vec<u8> = buf.iter().take_while(|&&c| c != 0).copied().collect();
            ((lang, country), text)
        })
        .collect()
}

/// `None` is a NULL sequence.
fn c_view(s: *mut CSeq) -> Option<Vec<DescView>> {
    if s.is_null() {
        return None;
    }
    // SAFETY: `s` is a live sequence; its `n` entries are readable, and an empty one is not read.
    unsafe {
        let n = (*s).n as usize;
        if n == 0 {
            return Some(Vec::new());
        }
        let entries = std::slice::from_raw_parts((*s).seq, n);
        Some(
            entries
                .iter()
                .map(|e| DescView {
                    mfg: e.device_mfg,
                    model: e.device_model,
                    attr: e.attributes,
                    tech: e.technology,
                    id: e.profile_id,
                    manu: c_mlu_view(e.manufacturer),
                    model_m: c_mlu_view(e.model),
                    desc: c_mlu_view(e.description),
                })
                .collect(),
        )
    }
}

fn r_view(s: &Option<Seq>) -> Option<Vec<DescView>> {
    s.as_ref().map(|s| {
        s.seq
            .iter()
            .map(|d: &ProfileSeqDesc| DescView {
                mfg: d.device_mfg,
                model: d.device_model,
                attr: d.attributes,
                tech: d.technology.0,
                id: d.profile_id.0,
                manu: r_mlu_view(&d.manufacturer),
                model_m: r_mlu_view(&d.model),
                desc: r_mlu_view(&d.description),
            })
            .collect()
    })
}

/// Raw bytes of a tag on the C side (`None` when absent).
fn c_raw(h: H, sig: u32) -> Option<Vec<u8>> {
    // SAFETY: the size query passes a NULL buffer, which the C API defines.
    let n = unsafe { cmsReadRawTag(h, sig, null_mut(), 0) };
    if n == 0 {
        return None;
    }
    let mut v = vec![0u8; n as usize];
    // SAFETY: `v` holds `n` bytes.
    let m = unsafe { cmsReadRawTag(h, sig, v.as_mut_ptr(), n) };
    assert_eq!(m, n);
    Some(v)
}

// ---------------------------------------------------------------------------------------------------------
// Rust-side builders.

fn r_mlu(spec: &MluSpec) -> Mlu {
    match spec {
        None => Mlu::default(),
        Some(trs) => {
            let mut m = Mlu::alloc(0);
            for t in trs {
                assert!(m.set_ascii(&t.lang, &t.country, &t.text));
            }
            m
        }
    }
}

fn r_seq(descs: &[DescSpec]) -> Seq {
    Seq {
        seq: descs
            .iter()
            .map(|d| ProfileSeqDesc {
                device_mfg: d.mfg,
                device_model: d.model,
                attributes: d.attr,
                technology: TechnologySig(d.tech),
                profile_id: ProfileId(d.id),
                manufacturer: r_mlu(&d.manu),
                model: r_mlu(&d.model_m),
                description: r_mlu(&d.desc),
            })
            .collect(),
    }
}

fn r_raw(p: &Profile, sig: u32) -> Option<Vec<u8>> {
    p.read_raw_tag(TagSig(sig)).ok().flatten()
}

/// Opens the same image on both sides, and checks that both succeed or both fail.
fn open_both(bytes: &[u8]) -> Option<(H, Profile)> {
    // SAFETY: the handle is closed by the caller through `close_c`.
    let c = unsafe { cmsOpenProfileFromMemTHR(null_mut(), bytes.as_ptr(), bytes.len() as u32) };
    let r = Profile::open_mem(&Context::new(), bytes);
    assert_eq!(c.is_null(), r.is_err(), "open disagreement");
    r.ok().map(|p| (c, p))
}

fn close_c(h: H) {
    // SAFETY: `h` came from `cmsOpenProfileFromMemTHR` and is closed once.
    unsafe { cmsCloseProfile(h) };
}

fn check_read(bytes: &[u8]) {
    let Some((c, p)) = open_both(bytes) else { return };
    // SAFETY: the returned sequence is freed below.
    let cs = unsafe { _cmsReadProfileSequence(c) };
    let rs = read_profile_sequence(&p);
    assert_eq!(c_view(cs), r_view(&rs));
    // SAFETY: `cs` was returned by the C reader (or is NULL).
    unsafe {
        if !cs.is_null() {
            cmsFreeProfileSequenceDescription(cs);
        }
    }
    close_c(c);
}

// ---------------------------------------------------------------------------------------------------------
// Tests.

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    /// Both tags present, one, or neither; raw garbage, count-0 and mismatched-count tags included.
    #[test]
    fn read_profile_sequence_matches_c(spec in read_spec_strat()) {
        check_read(&c_profile(&spec));
    }

    /// Writes the same descriptor list on both sides, for every version. Status, then the raw bytes of both tags.
    #[test]
    fn write_profile_sequence_matches_c(version in version_strat(), descs in prop::collection::vec(desc_strat(), 0..=3)) {
        // SAFETY: the handles are closed below; the sequence is freed after the write.
        unsafe {
            let h = cmsCreateProfilePlaceholder(null_mut());
            cmsSetEncodedICCversion(h, version);
            let s = c_seq(&descs);
            let ok_c = _cmsWriteProfileSequence(h, s) != 0;
            cmsFreeProfileSequenceDescription(s);

            let mut p = Profile::placeholder(&Context::new());
            p.set_encoded_icc_version(version);
            let ok_r = write_profile_sequence(&mut p, &r_seq(&descs)).is_ok();
            prop_assert_eq!(ok_c, ok_r);
            if ok_c {
                prop_assert_eq!(c_raw(h, PSEQ), r_raw(&p, PSEQ), "pseq bytes");
                prop_assert_eq!(c_raw(h, PSID), r_raw(&p, PSID), "psid bytes");
            }
            cmsCloseProfile(h);
        }
    }

    /// Profiles built by C from random headers and text tags, compiled from one to four of them.
    #[test]
    fn compile_profile_sequence_matches_c(specs in prop::collection::vec(compile_spec_strat(), 1..=4)) {
        let images: Vec<Vec<u8>> = specs.iter().map(c_profile).collect();
        let opened: Vec<(H, Profile)> = images.iter().map(|b| open_both(b).expect("both sides open a C image")).collect();

        let mut hs: Vec<H> = opened.iter().map(|(c, _)| *c).collect();
        // SAFETY: `hs` holds live handles for the call; the result is freed below.
        let cs = unsafe { _cmsCompileProfileSequence(null_mut(), hs.len() as u32, hs.as_mut_ptr()) };
        let refs: Vec<&Profile> = opened.iter().map(|(_, p)| p).collect();
        let rs = compile_profile_sequence(&refs);
        prop_assert_eq!(c_view(cs), r_view(&rs));

        // SAFETY: freed exactly once.
        unsafe {
            if !cs.is_null() {
                cmsFreeProfileSequenceDescription(cs);
            }
        }
        for (c, _) in opened {
            close_c(c);
        }
    }
}

#[test]
fn read_none_when_both_absent_matches_c() {
    let spec = ProfSpec {
        version: V4,
        attr: 0,
        mfg: 0,
        model: 0,
        id: [0; 16],
        tech: None,
        manu: None,
        model_m: None,
        desc: None,
        pseq: Blob::Absent,
        psid: Blob::Absent,
    };
    check_read(&c_profile(&spec));
    let (c, p) = open_both(&c_profile(&spec)).unwrap();
    assert!(read_profile_sequence(&p).is_none());
    assert!(c_view(unsafe { _cmsReadProfileSequence(c) }).is_none());
    close_c(c);
}

#[test]
fn read_merge_and_mismatch_match_c() {
    let d = |id: u8, text: &[u8]| DescSpec {
        mfg: 0x4D4F_4E4B,
        model: 2,
        attr: 9,
        tech: 0x6463_616D,
        id: [id; 16],
        manu: Some(vec![Tr { lang: *b"en", country: *b"US", text: text.to_vec() }]),
        model_m: None,
        desc: Some(vec![Tr { lang: *b"de", country: *b"DE", text: b"pseq-desc".to_vec() }]),
    };
    let base = |pseq: Vec<DescSpec>, psid: Vec<DescSpec>| ProfSpec {
        version: V4,
        attr: 1,
        mfg: 2,
        model: 3,
        id: [4; 16],
        tech: None,
        manu: None,
        model_m: None,
        desc: None,
        pseq: Blob::Cooked(pseq),
        psid: Blob::Cooked(psid),
    };
    // Equal counts: the psid ID and description win.
    check_read(&c_profile(&base(vec![d(1, b"a"), d(2, b"b")], vec![d(7, b"x"), d(8, b"y")])));
    // Different counts: the pseq copy is returned.
    check_read(&c_profile(&base(vec![d(1, b"a")], vec![d(7, b"x"), d(8, b"y")])));
    // psid only, pseq only, and a v2 image with a psid that the writer would not produce.
    check_read(&c_profile(&ProfSpec { psid: Blob::Absent, ..base(vec![d(1, b"a")], vec![]) }));
    check_read(&c_profile(&ProfSpec { pseq: Blob::Absent, version: V2, ..base(vec![], vec![d(5, b"q")]) }));
}

#[test]
fn read_zero_count_tag_is_null_in_both() {
    // A pseq with count 0 reads as an empty sequence, which dup rejects, so both sides give NULL.
    let raw = ProfSpec {
        version: V4,
        attr: 0,
        mfg: 0,
        model: 0,
        id: [0; 16],
        tech: None,
        manu: None,
        model_m: None,
        desc: None,
        pseq: Blob::Raw([b"pseq\0\0\0\0".as_slice(), &0u32.to_be_bytes()].concat()),
        psid: Blob::Absent,
    };
    let bytes = c_profile(&raw);
    let (c, p) = open_both(&bytes).unwrap();
    assert!(read_profile_sequence(&p).is_none());
    assert!(c_view(unsafe { _cmsReadProfileSequence(c) }).is_none());
    close_c(c);
}

#[test]
fn compile_zero_and_too_many_profiles_match_c() {
    let spec = ProfSpec {
        version: V4,
        attr: 0,
        mfg: 0,
        model: 0,
        id: [0; 16],
        tech: None,
        manu: None,
        model_m: None,
        desc: None,
        pseq: Blob::Absent,
        psid: Blob::Absent,
    };
    let (c, p) = open_both(&c_profile(&spec)).unwrap();

    // SAFETY: count 0 never dereferences the array.
    let zero = unsafe { _cmsCompileProfileSequence(null_mut(), 0, null_mut()) };
    assert!(c_view(zero).is_none());
    assert!(compile_profile_sequence(&[]).is_none());

    // 256 entries is above C's cap of 255. The same handle is repeated, which is allowed.
    let mut hs = vec![c; 256];
    // SAFETY: `hs` holds 256 live handles for the call.
    let big = unsafe { _cmsCompileProfileSequence(null_mut(), 256, hs.as_mut_ptr()) };
    assert!(c_view(big).is_none());
    let refs: Vec<&Profile> = vec![&p; 256];
    assert!(compile_profile_sequence(&refs).is_none());

    // 255 is the largest allowed count.
    let mut hs = vec![c; 255];
    let max = unsafe { _cmsCompileProfileSequence(null_mut(), 255, hs.as_mut_ptr()) };
    let refs: Vec<&Profile> = vec![&p; 255];
    assert_eq!(c_view(max), r_view(&compile_profile_sequence(&refs)));
    // SAFETY: freed once.
    unsafe {
        if !max.is_null() {
            cmsFreeProfileSequenceDescription(max);
        }
    }
    close_c(c);
}
