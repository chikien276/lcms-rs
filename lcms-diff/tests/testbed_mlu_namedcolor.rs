//! Differential tests for the testbed MLU and named-color checks (unit `test-mlu-namedcolor`).
//!
//! The C side is the unmodified `src/cmsnamed.c`, `src/cmsio0.c` and friends, driven through their public
//! API with the same operations as `CheckMLU`, `CheckMLU_UTF8`, `CheckNamedColorList` and
//! `CreateNamedColorProfile` (`testbed/testcms2.c`). Profiles go through memory, not files.
//!
//! Covered:
//! - the 4096-locale MLU written to a v4.3 profile: saved bytes equal (creation date normalised), and the
//!   C-saved bytes read back in Rust give the same strings;
//! - `cmsMLUsetWide` + `cmsMLUgetUTF8` over random wide strings: return value and the full 256-byte buffer;
//! - the 4096-entry named color list in a NamedColor2 tag: saved bytes equal, and the Rust-saved bytes read
//!   back in C give the same count, index and per-entry info;
//! - the full `CreateNamedColorProfile` profile: saved bytes equal.
//!
//! The C externs are declared here because `ffi.rs` belongs to the diff-harness unit.
#![allow(non_snake_case)]
use core::ffi::{c_char, c_void};
use std::ffi::CString;

use lcms_core::context::Context;
use lcms_core::io::FixedClock;
use lcms_core::named::{Mlu, NamedColorList};
use lcms_core::pcs::lab::float_to_lab_encoded_v2;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig, INTENT_PERCEPTUAL};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieLab, DateTime, D50_XYZ};
use lcms_diff as _;
use proptest::prelude::*;

type H = *mut c_void;

// Public signature values, as in lcms2.h.
const TAG_PROFILE_DESCRIPTION: u32 = 0x64657363;
const TAG_COPYRIGHT: u32 = 0x63707274;
const TAG_MEDIA_WHITE_POINT: u32 = 0x77747074;
const TAG_NAMED_COLOR2: u32 = 0x6E636C32;
const CLASS_NAMED_COLOR: u32 = 0x6E6D636C;
const SPACE_CMYK: u32 = 0x434D594B;
const SPACE_LAB: u32 = 0x4C616220;

/// C `cmsCIELab`.
#[repr(C)]
#[derive(Clone, Copy)]
struct CLab {
    L: f64,
    a: f64,
    b: f64,
}

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn cmsCreateProfilePlaceholder(ctx: *mut c_void) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsSaveProfileToMem(h: H, mem: *mut u8, needed: *mut u32) -> i32;
    fn cmsSetProfileVersion(h: H, v: f64);
    fn cmsSetDeviceClass(h: H, v: u32);
    fn cmsSetColorSpace(h: H, v: u32);
    fn cmsSetPCS(h: H, v: u32);
    fn cmsSetHeaderRenderingIntent(h: H, v: u32);
    fn cmsWriteTag(h: H, sig: u32, data: *const c_void) -> i32;
    fn cmsReadTag(h: H, sig: u32) -> *const c_void;
    fn cmsD50_XYZ() -> *const c_void;
    fn cmsFloat2LabEncodedV2(wlab: *mut u16, lab: *const CLab);

    fn cmsMLUalloc(ctx: *mut c_void, n_items: u32) -> *mut c_void;
    fn cmsMLUfree(m: *mut c_void);
    fn cmsMLUsetASCII(m: *mut c_void, lang: *const c_char, country: *const c_char, s: *const c_char) -> i32;
    fn cmsMLUsetWide(m: *mut c_void, lang: *const c_char, country: *const c_char, s: *const i32) -> i32;
    fn cmsMLUgetASCII(
        m: *const c_void,
        lang: *const c_char,
        country: *const c_char,
        buf: *mut c_char,
        n: u32,
    ) -> u32;
    fn cmsMLUgetUTF8(
        m: *const c_void,
        lang: *const c_char,
        country: *const c_char,
        buf: *mut c_char,
        n: u32,
    ) -> u32;

    fn cmsAllocNamedColorList(
        ctx: *mut c_void,
        n: u32,
        colorant_count: u32,
        prefix: *const c_char,
        suffix: *const c_char,
    ) -> *mut c_void;
    fn cmsFreeNamedColorList(v: *mut c_void);
    fn cmsAppendNamedColor(v: *mut c_void, name: *const c_char, pcs: *const u16, colorant: *const u16)
        -> i32;
    fn cmsNamedColorCount(v: *const c_void) -> u32;
    fn cmsNamedColorIndex(v: *const c_void, name: *const c_char) -> i32;
    fn cmsNamedColorInfo(
        v: *const c_void,
        n: u32,
        name: *mut c_char,
        prefix: *mut c_char,
        suffix: *mut c_char,
        pcs: *mut u16,
        colorant: *mut u16,
    ) -> i32;
}

/// Owns a C profile handle and closes it on drop.
struct CProfile(H);
impl Drop for CProfile {
    fn drop(&mut self) {
        unsafe { cmsCloseProfile(self.0) };
    }
}

/// Owns a C `cmsMLU*` and frees it on drop.
struct CMlu(*mut c_void);
impl Drop for CMlu {
    fn drop(&mut self) {
        unsafe { cmsMLUfree(self.0) }
    }
}

/// Owns a C `cmsNAMEDCOLORLIST` and frees it on drop.
struct CNcl(*mut c_void);
impl Drop for CNcl {
    fn drop(&mut self) {
        unsafe { cmsFreeNamedColorList(self.0) }
    }
}

/// C `cmsSaveProfileToMem`: size query, then the bytes.
fn c_save(h: H) -> Vec<u8> {
    let mut n = 0u32;
    assert!(unsafe { cmsSaveProfileToMem(h, core::ptr::null_mut(), &mut n) } != 0, "C size query");
    let mut buf = vec![0u8; n as usize];
    let mut m = n;
    assert!(unsafe { cmsSaveProfileToMem(h, buf.as_mut_ptr(), &mut m) } != 0, "C save");
    buf.truncate(m as usize);
    buf
}

/// Zeroes the creation date (header bytes 24..36), which comes from `time()` on the C side.
fn norm(mut v: Vec<u8>) -> Vec<u8> {
    if v.len() >= 36 {
        v[24..36].fill(0);
    }
    v
}

fn clock() -> FixedClock {
    FixedClock(DateTime::default())
}

/// C: `Lang[0] = (char)(i % 255); Lang[1] = (char)(i / 255); Lang[2] = 0;`
fn locale3(i: usize) -> [u8; 3] {
    [(i % 255) as u8, (i / 255) as u8, 0]
}

/// Rust mirror of [`locale3`], without the NUL (the codes are two bytes).
fn locale2(i: usize) -> [u8; 2] {
    [(i % 255) as u8, (i / 255) as u8]
}

fn cs(s: &str) -> CString {
    CString::new(s).unwrap()
}

/// C `cmsMLUgetASCII` into a 256-byte buffer, read up to the NUL.
fn c_get_ascii(m: *const c_void, lang: &[u8; 3], country: &[u8; 3]) -> Vec<u8> {
    let mut buf = [0u8; 256];
    unsafe {
        cmsMLUgetASCII(
            m,
            lang.as_ptr() as *const c_char,
            country.as_ptr() as *const c_char,
            buf.as_mut_ptr() as *mut c_char,
            256,
        );
    }
    let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    buf[..n].to_vec()
}

/// Rust `Mlu::get_ascii` into a 256-byte buffer, read up to the NUL.
fn r_get_ascii(m: &Mlu, lang: &[u8], country: &[u8]) -> Vec<u8> {
    let mut buf = [0u8; 256];
    m.get_ascii(lang, country, Some(&mut buf));
    let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    buf[..n].to_vec()
}

// ---------------------------------------------------------------------------------------------
// CheckMLU: 4096 locales in a v4.3 ProfileDescription

fn c_mlu_profile(n: usize) -> Vec<u8> {
    let h = CProfile(unsafe { cmsCreateProfilePlaceholder(core::ptr::null_mut()) });
    assert!(!h.0.is_null());
    unsafe { cmsSetProfileVersion(h.0, 4.3) };
    let m = CMlu(unsafe { cmsMLUalloc(core::ptr::null_mut(), 0) });
    for i in 0..n {
        let lang = locale3(i);
        let s = cs(&format!("String #{i}"));
        let ok = unsafe {
            cmsMLUsetASCII(m.0, lang.as_ptr() as *const c_char, lang.as_ptr() as *const c_char, s.as_ptr())
        };
        assert!(ok != 0, "C cmsMLUsetASCII at {i}");
    }
    assert!(unsafe { cmsWriteTag(h.0, TAG_PROFILE_DESCRIPTION, m.0 as *const c_void) } != 0);
    c_save(h.0)
}

fn r_mlu_profile(ctx: &Context, n: usize) -> Vec<u8> {
    let mut m = Mlu::alloc(0);
    for i in 0..n {
        let lang = locale2(i);
        assert!(m.set_ascii(&lang, &lang, format!("String #{i}").as_bytes()), "set_ascii at {i}");
    }
    let mut p = Profile::placeholder(ctx);
    p.set_version(4.3);
    p.write_tag(TagSig::PROFILE_DESCRIPTION, Some(TagValue::Mlu(m))).unwrap();
    p.save_to_vec(&clock()).unwrap()
}

#[test]
fn mlu_4096_profile_bytes_match_c() {
    let ctx = Context::new();
    let c = c_mlu_profile(4096);
    let r = r_mlu_profile(&ctx, 4096);
    assert!(c.len() > 100_000, "4096 locales should not be tiny: {}", c.len());
    assert_eq!(norm(c.clone()), norm(r.clone()), "saved profile bytes");

    // C-saved bytes read back in Rust: every locale resolves to its string.
    let p = Profile::open_mem(&ctx, &c).unwrap();
    let v = p.read_tag(TagSig::PROFILE_DESCRIPTION).unwrap().expect("MLU tag");
    let TagValue::Mlu(m) = &*v else { panic!("not an MLU") };
    for i in 0..4096usize {
        let lang = locale2(i);
        assert_eq!(r_get_ascii(m, &lang, &lang), format!("String #{i}").as_bytes(), "locale {i}");
    }

    // Rust-saved bytes read back in C: the same strings through cmsMLUgetASCII.
    let h = CProfile(unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), r.as_ptr(), r.len() as u32) });
    assert!(!h.0.is_null());
    let m = unsafe { cmsReadTag(h.0, TAG_PROFILE_DESCRIPTION) };
    assert!(!m.is_null(), "C reads the MLU");
    for i in 0..4096usize {
        let lang = locale3(i);
        assert_eq!(c_get_ascii(m, &lang, &lang), format!("String #{i}").as_bytes(), "C locale {i}");
    }
}

// ---------------------------------------------------------------------------------------------
// CheckMLU_UTF8 and the wide-string path: return value and the whole output buffer must match.

fn wide_strategy() -> impl Strategy<Value = Vec<i32>> {
    // Non-zero code points, excluding NUL (it ends the string) and staying within Unicode. Surrogate
    // code points are excluded too, so the input is valid UTF-32 for both sides.
    prop::collection::vec(prop_oneof![1i32..0xD800, 0xE000i32..0x11_0000], 0..24)
}

fn check_wide_utf8(s: &[i32]) {
    let lang = b"en";
    let country = b"US";

    let mut nul_terminated = s.to_vec();
    nul_terminated.push(0);
    let m = CMlu(unsafe { cmsMLUalloc(core::ptr::null_mut(), 0) });
    let c_ok = unsafe {
        cmsMLUsetWide(
            m.0,
            lang.as_ptr() as *const c_char,
            country.as_ptr() as *const c_char,
            nul_terminated.as_ptr(),
        )
    };

    let mut r = Mlu::alloc(0);
    let r_ok = r.set_wide(lang, country, s);
    assert_eq!(c_ok != 0, r_ok, "set_wide result for {s:x?}");

    let mut c_buf = [0u8; 256];
    let c_n = unsafe {
        cmsMLUgetUTF8(
            m.0,
            lang.as_ptr() as *const c_char,
            country.as_ptr() as *const c_char,
            c_buf.as_mut_ptr() as *mut c_char,
            256,
        )
    };
    let mut r_buf = [0u8; 256];
    let r_n = r.get_utf8(lang, country, Some(&mut r_buf));
    assert_eq!(c_n, r_n, "get_utf8 size for {s:x?}");
    assert_eq!(c_buf, r_buf, "get_utf8 bytes for {s:x?}");
}

#[test]
fn check_mlu_utf8_testbed_string_matches_c() {
    // U+03B2 U+014B: the testbed string, expected as CE B2 C5 8B.
    check_wide_utf8(&[0x3b2, 0x14b]);
    check_wide_utf8(&[]);
    check_wide_utf8(&[0x1F600, 0x41, 0x10FFFF]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn wide_utf8_matches_c(s in wide_strategy()) {
        check_wide_utf8(&s);
    }
}

// ---------------------------------------------------------------------------------------------
// CheckNamedColorList: 4096 entries in a NamedColor2 tag

fn named_entry(i: u32) -> ([u16; 3], [u16; 4]) {
    ([i as u16; 3], [(4096 - i) as u16; 4])
}

fn c_named_profile() -> Vec<u8> {
    let h = CProfile(unsafe { cmsCreateProfilePlaceholder(core::ptr::null_mut()) });
    let nc = CNcl(unsafe {
        cmsAllocNamedColorList(core::ptr::null_mut(), 0, 4, cs("prefix").as_ptr(), cs("suffix").as_ptr())
    });
    assert!(!nc.0.is_null());
    for i in 0..4096u32 {
        let (pcs, col) = named_entry(i);
        let name = cs(&format!("#{i}"));
        let ok = unsafe { cmsAppendNamedColor(nc.0, name.as_ptr(), pcs.as_ptr(), col.as_ptr()) };
        assert!(ok != 0, "C append at {i}");
    }
    assert!(unsafe { cmsWriteTag(h.0, TAG_NAMED_COLOR2, nc.0 as *const c_void) } != 0);
    c_save(h.0)
}

fn r_named_profile(ctx: &Context) -> Vec<u8> {
    let mut nc = NamedColorList::alloc(0, 4, b"prefix", b"suffix").unwrap();
    for i in 0..4096u32 {
        let (pcs, col) = named_entry(i);
        let name = format!("#{i}");
        assert!(nc.append(Some(name.as_bytes()), Some(&pcs), Some(&col[..])));
    }
    let mut p = Profile::placeholder(ctx);
    p.write_tag(TagSig::NAMED_COLOR2, Some(TagValue::NamedColors(nc))).unwrap();
    p.save_to_vec(&clock()).unwrap()
}

#[test]
fn named_color_list_profile_bytes_match_c() {
    let ctx = Context::new();
    let c = c_named_profile();
    let r = r_named_profile(&ctx);
    assert!(c.len() > 100_000, "4096 named colors should not be tiny: {}", c.len());
    assert_eq!(norm(c.clone()), norm(r.clone()), "saved profile bytes");
}

#[test]
fn rust_named_color_profile_reads_back_in_c() {
    // The Rust-saved bytes, opened and read by the C library: count, index and per-entry info.
    let ctx = Context::new();
    let bytes = r_named_profile(&ctx);
    let h = CProfile(unsafe {
        cmsOpenProfileFromMemTHR(core::ptr::null_mut(), bytes.as_ptr(), bytes.len() as u32)
    });
    assert!(!h.0.is_null());
    let nc = unsafe { cmsReadTag(h.0, TAG_NAMED_COLOR2) };
    assert!(!nc.is_null());
    assert_eq!(unsafe { cmsNamedColorCount(nc) }, 4096);
    assert_eq!(unsafe { cmsNamedColorIndex(nc, cs("#123").as_ptr()) }, 123);
    for i in 0..4096u32 {
        let (pcs, col) = named_entry(i);
        let mut name = [0 as c_char; 256];
        let mut got_pcs = [0u16; 3];
        let mut got_col = [0u16; 16];
        let ok = unsafe {
            cmsNamedColorInfo(
                nc,
                i,
                name.as_mut_ptr(),
                core::ptr::null_mut(),
                core::ptr::null_mut(),
                got_pcs.as_mut_ptr(),
                got_col.as_mut_ptr(),
            )
        };
        assert!(ok != 0, "C info at {i}");
        assert_eq!(got_pcs, pcs, "pcs at {i}");
        assert_eq!(&got_col[..4], &col[..], "colorant at {i}");
        let n = name.iter().position(|&b| b == 0).unwrap_or(name.len());
        let got_name: Vec<u8> = name[..n].iter().map(|&b| b as u8).collect();
        assert_eq!(got_name, format!("#{i}").as_bytes(), "name at {i}");
    }
}

// ---------------------------------------------------------------------------------------------
// CreateNamedColorProfile: the whole profile, built the same way on both sides.

fn c_named_color_profile() -> Vec<u8> {
    let colors = CNcl(unsafe {
        cmsAllocNamedColorList(core::ptr::null_mut(), 10, 4, cs("PANTONE").as_ptr(), cs("TCX").as_ptr())
    });
    let h = CProfile(unsafe { cmsCreateProfilePlaceholder(core::ptr::null_mut()) });
    unsafe {
        cmsSetProfileVersion(h.0, 4.3);
        cmsSetDeviceClass(h.0, CLASS_NAMED_COLOR);
        cmsSetColorSpace(h.0, SPACE_CMYK);
        cmsSetPCS(h.0, SPACE_LAB);
        cmsSetHeaderRenderingIntent(h.0, INTENT_PERCEPTUAL);
    }

    let desc = CMlu(unsafe { cmsMLUalloc(core::ptr::null_mut(), 1) });
    let copy = CMlu(unsafe { cmsMLUalloc(core::ptr::null_mut(), 1) });
    let en = b"en\0";
    let us = b"US\0";
    let d: Vec<i32> = "Profile description".chars().map(|c| c as i32).chain([0]).collect();
    let c: Vec<i32> = "Profile copyright".chars().map(|c| c as i32).chain([0]).collect();
    unsafe {
        cmsMLUsetWide(desc.0, en.as_ptr() as *const c_char, us.as_ptr() as *const c_char, d.as_ptr());
        cmsMLUsetWide(copy.0, en.as_ptr() as *const c_char, us.as_ptr() as *const c_char, c.as_ptr());
        assert!(cmsWriteTag(h.0, TAG_PROFILE_DESCRIPTION, desc.0 as *const c_void) != 0);
        assert!(cmsWriteTag(h.0, TAG_COPYRIGHT, copy.0 as *const c_void) != 0);
        assert!(cmsWriteTag(h.0, TAG_MEDIA_WHITE_POINT, cmsD50_XYZ()) != 0);
    }

    let col1 = [10u16 * 257, 20 * 257, 30 * 257, 40 * 257];
    let mut pcs = [0u16; 3];
    let lab = CLab { L: 50.0, a: 10.0, b: -10.0 };
    unsafe { cmsFloat2LabEncodedV2(pcs.as_mut_ptr(), &lab) };
    let name = cs("Hazelnut 14-1315");
    assert!(unsafe { cmsAppendNamedColor(colors.0, name.as_ptr(), pcs.as_ptr(), col1.as_ptr()) } != 0);

    let lab = CLab { L: 40.0, a: -5.0, b: 8.0 };
    unsafe { cmsFloat2LabEncodedV2(pcs.as_mut_ptr(), &lab) };
    let name = cs("Kale 18-0107");
    assert!(unsafe { cmsAppendNamedColor(colors.0, name.as_ptr(), pcs.as_ptr(), col1.as_ptr()) } != 0);

    assert!(unsafe { cmsWriteTag(h.0, TAG_NAMED_COLOR2, colors.0 as *const c_void) } != 0);
    c_save(h.0)
}

fn r_named_color_profile(ctx: &Context) -> Vec<u8> {
    let mut colors = NamedColorList::alloc(10, 4, b"PANTONE", b"TCX").unwrap();
    let mut p = Profile::placeholder(ctx);
    p.set_version(4.3);
    p.set_device_class(ProfileClassSig::NAMED_COLOR);
    p.set_color_space(ColorSpaceSig::CMYK);
    p.set_pcs(ColorSpaceSig::LAB);
    p.set_header_rendering_intent(INTENT_PERCEPTUAL);

    let mut desc = Mlu::alloc(1);
    let mut copy = Mlu::alloc(1);
    desc.set_wide(b"en", b"US", &"Profile description".chars().map(|c| c as i32).collect::<Vec<_>>());
    copy.set_wide(b"en", b"US", &"Profile copyright".chars().map(|c| c as i32).collect::<Vec<_>>());
    p.write_tag(TagSig::PROFILE_DESCRIPTION, Some(TagValue::Mlu(desc))).unwrap();
    p.write_tag(TagSig::COPYRIGHT, Some(TagValue::Mlu(copy))).unwrap();
    p.write_tag(TagSig::MEDIA_WHITE_POINT, Some(TagValue::Xyz(D50_XYZ))).unwrap();

    let col1 = [10u16 * 257, 20 * 257, 30 * 257, 40 * 257];
    let pcs1 = float_to_lab_encoded_v2(&CieLab { L: 50.0, a: 10.0, b: -10.0 });
    colors.append(Some(b"Hazelnut 14-1315"), Some(&pcs1), Some(&col1[..]));
    let pcs2 = float_to_lab_encoded_v2(&CieLab { L: 40.0, a: -5.0, b: 8.0 });
    colors.append(Some(b"Kale 18-0107"), Some(&pcs2), Some(&col1[..]));
    p.write_tag(TagSig::NAMED_COLOR2, Some(TagValue::NamedColors(colors))).unwrap();
    p.save_to_vec(&clock()).unwrap()
}

#[test]
fn create_named_color_profile_bytes_match_c() {
    let ctx = Context::new();
    let c = c_named_color_profile();
    let r = r_named_color_profile(&ctx);
    assert!(c.len() > 300, "profile should carry all tags: {}", c.len());
    assert_eq!(norm(c.clone()), norm(r.clone()), "saved profile bytes");

    // C-saved bytes read back in Rust: the named colors and the description.
    let p = Profile::open_mem(&ctx, &c).unwrap();
    let v = p.read_tag(TagSig::NAMED_COLOR2).unwrap().expect("named color tag");
    let TagValue::NamedColors(nc) = &*v else { panic!("not a named color list") };
    assert_eq!(nc.count(), 2);
    assert_eq!(nc.info(0).unwrap().name, b"Hazelnut 14-1315");
    assert_eq!(nc.info(1).unwrap().name, b"Kale 18-0107");
    assert_eq!(nc.prefix(), b"PANTONE");
    assert_eq!(nc.suffix(), b"TCX");
}
