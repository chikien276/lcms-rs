//! Testbed port, MLU and named-color part (unit `test-mlu-namedcolor`).
//!
//! C: `testbed/testcms2.c` lines 3594-3907 (`CheckMLU`, `CheckMLU_UTF8`, `CheckNamedColorList`,
//! `CreateNamedColorProfile`). The file-based steps (`mlucheck.icc`, `namedcol.icc`, `named.icc`) are
//! replaced by in-memory profiles: `Profile::save_to_vec` followed by `Profile::open_mem`.
//! Bit-exact comparison against the C library lives in `lcms-diff/tests/testbed_mlu_namedcolor.rs`.
mod common;

use common::*;
use lcms_core::context::Context;
use lcms_core::io::FixedClock;
use lcms_core::named::{Mlu, NamedColorList};
use lcms_core::pcs::lab::float_to_lab_encoded_v2;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig, INTENT_PERCEPTUAL};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieLab, DateTime, D50_XYZ};

/// Any library or test error as the `Fail()` text.
fn e<E: core::fmt::Debug>(err: E) -> String {
    format!("{err:?}")
}

/// C: `cmsMLUsetWide` takes a `wchar_t` string. Wide chars are `i32` here (4-byte `wchar_t`, D12).
fn wide(s: &str) -> Vec<i32> {
    s.chars().map(|c| c as i32).collect()
}

/// C: `cmsMLUgetASCII` into a 256-byte buffer, read up to the NUL.
fn ascii(m: &Mlu, lang: &[u8], country: &[u8]) -> Vec<u8> {
    let mut buf = [0u8; 256];
    m.get_ascii(lang, country, Some(&mut buf));
    let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    buf[..n].to_vec()
}

/// C: `cmsMLUgetUTF8` into a 256-byte buffer, read up to the NUL.
fn utf8(m: &Mlu, lang: &[u8], country: &[u8]) -> Vec<u8> {
    let mut buf = [0u8; 256];
    m.get_utf8(lang, country, Some(&mut buf));
    let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    buf[..n].to_vec()
}

/// C: `Lang[0] = (char)(i % 255); Lang[1] = (char)(i / 255); Lang[2] = 0;`
fn locale(i: usize) -> [u8; 2] {
    [(i % 255) as u8, (i / 255) as u8]
}

/// C: `Fail("Unexpected string '%s'", ...)`.
fn unexpected(got: &[u8]) -> String {
    format!("Unexpected string '{}'", String::from_utf8_lossy(got))
}

/// C: the 4096-locale loop check, shared by the in-memory MLU and the one read back from the profile.
fn verify_locales(m: &Mlu) -> TestResult {
    for i in 0..4096usize {
        let lang = locale(i);
        let want = format!("String #{i}");
        let got = ascii(m, &lang, &lang);
        if got != want.as_bytes() {
            return Err(unexpected(&got));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// C: CheckMLU

fn check_mlu_body(ctx: &Context) -> TestResult {
    // Four localizations, read back per language.
    let mut mlu = Mlu::alloc(0);
    let sets: [(&[u8], &[u8], &str); 4] = [
        (b"en", b"US", "Hello, world"),
        (b"es", b"ES", "Hola, mundo"),
        (b"fr", b"FR", "Bonjour, le monde"),
        (b"ca", b"CA", "Hola, mon"),
    ];
    for (lang, country, s) in sets {
        if !mlu.set_wide(lang, country, &wide(s)) {
            return Err(format!("cmsMLUsetWide failed for '{s}'"));
        }
    }
    for (lang, country, s) in sets {
        let got = ascii(&mlu, lang, country);
        if got != s.as_bytes() {
            return Err(unexpected(&got));
        }
    }
    drop(mlu);

    // Several thousands of languages, duplicated, then the original is gone.
    let mut mlu = Mlu::alloc(0);
    for i in 0..4096usize {
        let lang = locale(i);
        if !mlu.set_ascii(&lang, &lang, format!("String #{i}").as_bytes()) {
            return Err(format!("cmsMLUsetASCII failed at locale {i}"));
        }
    }
    let mlu2 = mlu.dup().ok_or("cmsMLUdup returned NULL")?;
    drop(mlu);
    verify_locales(&mlu2)?;

    // Profile IO: write as ProfileDescription (v4.3), save, reopen, read back.
    let mut p = Profile::placeholder(ctx);
    p.set_version(4.3);
    p.write_tag(TagSig::PROFILE_DESCRIPTION, Some(TagValue::Mlu(mlu2))).map_err(e)?;
    let bytes = p.save_to_vec(&FixedClock(DateTime::default())).map_err(e)?;
    let r = Profile::open_mem(ctx, &bytes).map_err(e)?;
    let v = r.read_tag(TagSig::PROFILE_DESCRIPTION).map_err(e)?.ok_or("Profile didn't get the MLU")?;
    match &*v {
        TagValue::Mlu(m3) => verify_locales(m3),
        _ => Err("Profile didn't get the MLU".into()),
    }
}

#[test]
fn check_mlu() {
    check("CheckMLU", |h| check_mlu_body(&h.ctx));
}

// ---------------------------------------------------------------------------------------------
// C: CheckMLU_UTF8

fn check_mlu_utf8_body() -> TestResult {
    let mut mlu = Mlu::alloc(0);
    if !mlu.set_wide(b"en", b"US", &[0x3b2, 0x14b]) {
        return Err("cmsMLUsetWide failed".into());
    }
    let got = utf8(&mlu, b"en", b"US");
    // U+03B2 U+014B encodes to CE B2 C5 8B.
    if got != "\u{3b2}\u{14b}".as_bytes() {
        return Err(unexpected(&got));
    }
    Ok(())
}

#[test]
fn check_mlu_utf8() {
    check("CheckMLU_UTF8", |_h| check_mlu_utf8_body());
}

// ---------------------------------------------------------------------------------------------
// C: CheckNamedColorList

/// C: the `PCS` and `Colorant` values written for entry `i` (`i` and `4096 - i`).
fn named_entry(i: u32) -> ([u16; 3], [u16; 4]) {
    ([i as u16; 3], [(4096 - i) as u16; 4])
}

/// C: the per-entry comparison loop of `CheckNamedColorList`, used for both the in-memory list and the
/// list read back from the profile.
fn verify_named(nc: &NamedColorList) -> TestResult {
    for i in 0..4096u32 {
        let info = nc.info(i).ok_or_else(|| format!("cmsNamedColorInfo failed at {i}"))?;
        let (pcs, colorant) = named_entry(i);
        if info.pcs != pcs {
            return Err("Invalid PCS".into());
        }
        if info.colorant != &colorant[..] {
            return Err("Invalid Colorant".into());
        }
        if info.name != format!("#{i}").as_bytes() {
            return Err("Invalid Name".into());
        }
    }
    Ok(())
}

fn check_named_color_list_body(ctx: &Context) -> TestResult {
    let mut nc =
        NamedColorList::alloc(0, 4, b"prefix", b"suffix").ok_or("cmsAllocNamedColorList returned NULL")?;
    for i in 0..4096u32 {
        let (pcs, colorant) = named_entry(i);
        let name = format!("#{i}");
        if !nc.append(Some(name.as_bytes()), Some(&pcs), Some(&colorant[..])) {
            return Err(format!("cmsAppendNamedColor failed at {i}"));
        }
    }
    verify_named(&nc)?;

    // Profile IO: write as NamedColor2, save, reopen, read back.
    let mut p = Profile::placeholder(ctx);
    p.write_tag(TagSig::NAMED_COLOR2, Some(TagValue::NamedColors(nc))).map_err(e)?;
    let bytes = p.save_to_vec(&FixedClock(DateTime::default())).map_err(e)?;
    let r = Profile::open_mem(ctx, &bytes).map_err(e)?;
    let v = r.read_tag(TagSig::NAMED_COLOR2).map_err(e)?.ok_or("Profile didn't get the named color list")?;
    let TagValue::NamedColors(nc2) = &*v else {
        return Err("Profile didn't get the named color list".into());
    };
    if nc2.count() != 4096 {
        return Err("Invalid count".into());
    }
    if nc2.index_of(b"#123") != Some(123) {
        return Err("Invalid index".into());
    }
    verify_named(nc2)
}

#[test]
fn check_named_color_list() {
    check("CheckNamedColorList", |h| check_named_color_list_body(&h.ctx));
}

// ---------------------------------------------------------------------------------------------
// C: CreateNamedColorProfile (the C version has no error checking and always returns 1)

fn create_named_color_profile_body(ctx: &Context) -> TestResult {
    let mut colors =
        NamedColorList::alloc(10, 4, b"PANTONE", b"TCX").ok_or("cmsAllocNamedColorList returned NULL")?;

    let mut p = Profile::placeholder(ctx);
    p.set_version(4.3);
    p.set_device_class(ProfileClassSig::NAMED_COLOR);
    p.set_color_space(ColorSpaceSig::CMYK);
    p.set_pcs(ColorSpaceSig::LAB);
    p.set_header_rendering_intent(INTENT_PERCEPTUAL);

    // Description and copyright, en/US only.
    let mut description = Mlu::alloc(1);
    let mut copyright = Mlu::alloc(1);
    description.set_wide(b"en", b"US", &wide("Profile description"));
    copyright.set_wide(b"en", b"US", &wide("Profile copyright"));
    p.write_tag(TagSig::PROFILE_DESCRIPTION, Some(TagValue::Mlu(description))).map_err(e)?;
    p.write_tag(TagSig::COPYRIGHT, Some(TagValue::Mlu(copyright))).map_err(e)?;
    p.write_tag(TagSig::MEDIA_WHITE_POINT, Some(TagValue::Xyz(D50_XYZ))).map_err(e)?;

    // Colorant = CMYK in 16 bits, PCS = Lab in V2 encoding.
    let lab1 = CieLab { L: 50.0, a: 10.0, b: -10.0 };
    let pcs1 = float_to_lab_encoded_v2(&lab1);
    let colorant1 = [10 * 257, 20 * 257, 30 * 257, 40 * 257];
    colors.append(Some(b"Hazelnut 14-1315"), Some(&pcs1), Some(&colorant1[..]));

    let lab2 = CieLab { L: 40.0, a: -5.0, b: 8.0 };
    let pcs2 = float_to_lab_encoded_v2(&lab2);
    colors.append(Some(b"Kale 18-0107"), Some(&pcs2), Some(&colorant1[..]));

    p.write_tag(TagSig::NAMED_COLOR2, Some(TagValue::NamedColors(colors))).map_err(e)?;
    let bytes = p.save_to_vec(&FixedClock(DateTime::default())).map_err(e)?;

    let r = Profile::open_mem(ctx, &bytes).map_err(e)?;
    if r.device_class() != ProfileClassSig::NAMED_COLOR {
        return Err("Invalid device class".into());
    }
    if r.color_space() != ColorSpaceSig::CMYK || r.pcs() != ColorSpaceSig::LAB {
        return Err("Invalid color spaces".into());
    }
    if r.header_rendering_intent() != INTENT_PERCEPTUAL {
        return Err("Invalid rendering intent".into());
    }

    let d = r.read_tag(TagSig::PROFILE_DESCRIPTION).map_err(e)?.ok_or("Missing description")?;
    match &*d {
        TagValue::Mlu(m) => {
            let got = ascii(m, b"en", b"US");
            if got != b"Profile description" {
                return Err(unexpected(&got));
            }
        }
        _ => return Err("Description is not an MLU".into()),
    }
    let c = r.read_tag(TagSig::COPYRIGHT).map_err(e)?.ok_or("Missing copyright")?;
    match &*c {
        TagValue::Mlu(m) => {
            let got = ascii(m, b"en", b"US");
            if got != b"Profile copyright" {
                return Err(unexpected(&got));
            }
        }
        _ => return Err("Copyright is not an MLU".into()),
    }
    let w = r.read_tag(TagSig::MEDIA_WHITE_POINT).map_err(e)?.ok_or("Missing white point")?;
    match &*w {
        TagValue::Xyz(x) => {
            // XYZ tags are s15Fixed16: the round trip is within 1/65535 (C: IsGoodFixed15_16).
            let want = [D50_XYZ.X, D50_XYZ.Y, D50_XYZ.Z];
            let got = [x.X, x.Y, x.Z];
            for (g, w) in got.iter().zip(want.iter()) {
                if (g - w).abs() > FIXED_PRECISION_15_16 {
                    return Err("Invalid white point".into());
                }
            }
        }
        _ => return Err("White point is not XYZ".into()),
    }

    let n = r.read_tag(TagSig::NAMED_COLOR2).map_err(e)?.ok_or("Missing named colors")?;
    let TagValue::NamedColors(nc) = &*n else {
        return Err("Named colors are not a NamedColor2 list".into());
    };
    if nc.count() != 2 || nc.prefix() != b"PANTONE" || nc.suffix() != b"TCX" {
        return Err("Invalid named color list header".into());
    }
    let i0 = nc.info(0).ok_or("Missing first named color")?;
    if i0.name != b"Hazelnut 14-1315" || i0.pcs != pcs1 || i0.colorant != &colorant1[..] {
        return Err("Invalid first named color".into());
    }
    let i1 = nc.info(1).ok_or("Missing second named color")?;
    if i1.name != b"Kale 18-0107" || i1.pcs != pcs2 || i1.colorant != &colorant1[..] {
        return Err("Invalid second named color".into());
    }
    Ok(())
}

#[test]
fn create_named_color_profile() {
    check("CreateNamedColorProfile", |h| create_named_color_profile_body(&h.ctx));
}
