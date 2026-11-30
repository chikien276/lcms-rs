//! Testbed port, complex tag round trips (unit `test-tags-complex`).
//!
//! C: `testbed/testcms2.c` lines 4649-5352: `CheckLUT`, `CheckMPE` (with `CreateSegmentedCurve`), `CheckUcrBg`,
//! `CheckCRDinfo`, `CheckProfileSequenceTag`, `CheckProfileSequenceIDTag` (with `CheckOneStr` and `SetOneStr`),
//! `CheckICCViewingConditions`, `CheckVCGT`, `CheckDictionary24` and the unused `CheckDictionary16`.
//! Helpers `Check16LUT`, `CheckFloatLUT` and `AddIdentityCLUTfloat` come from the same file (lines 3189-3310).
//!
//! As in `tags_simple.rs`, Pass 1 is a `write_*` function, Pass 2 is a `read_*` function, and the profile is
//! saved and reopened between them. Bit-exact comparison with C lives in `lcms-diff/tests/testbed_tags_complex.rs`.
mod common;

use common::*;
use lcms_core::gamma::{CurveSegment, ToneCurve};
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::named::{Dict, Mlu, Seq};
use lcms_core::profile::Profile;
use lcms_core::sig::{TagSig, GLOSSY, MATTE, REFLECTIVE, TRANSPARENCY};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyz, DateTime, ProfileId, UcrBg, ViewingConditions};
use lcms_core::Context;
use std::sync::Arc;

type WriteFn = fn(&Harness, &mut Profile, TagSig) -> TestResult;
type ReadFn = fn(&mut Harness, &Profile, TagSig) -> TestResult;

struct Group {
    title: &'static str,
    tags: &'static [TagSig],
    write: WriteFn,
    read: ReadFn,
}

fn new_profile(h: &Harness) -> Profile {
    let mut p = Profile::placeholder(&h.ctx);
    p.set_version(4.3);
    p
}

fn write(p: &mut Profile, sig: TagSig, v: TagValue) -> TestResult {
    p.write_tag(sig, Some(v)).map_err(|e| format!("cmsWriteTag({:08x}) failed: {e}", sig.0))
}

fn read(p: &Profile, sig: TagSig) -> Result<Arc<TagValue>, String> {
    match p.read_tag(sig) {
        Ok(Some(v)) => Ok(v),
        Ok(None) => Err(format!("cmsReadTag({:08x}) returned NULL", sig.0)),
        Err(e) => Err(format!("cmsReadTag({:08x}) failed: {e}", sig.0)),
    }
}

fn reopen(h: &Harness, p: &Profile) -> Result<Profile, String> {
    let bytes = p.save_to_vec(&FixedClock(DateTime::default())).map_err(|e| format!("save failed: {e}"))?;
    Profile::open_mem(&h.ctx, &bytes).map_err(|e| format!("reopen failed: {e}"))
}

/// C: `strcmp(Buffer, ..)` on a `cmsMLUgetASCII` result (256-byte buffer).
fn ascii(m: &Mlu, language: &[u8], country: &[u8]) -> Vec<u8> {
    let mut buf = [0u8; 256];
    m.get_ascii(language, country, Some(&mut buf));
    let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    buf[..n].to_vec()
}

fn wide(s: &str) -> Vec<i32> {
    s.chars().map(|c| c as i32).collect()
}

// ---- LUT helpers ------------------------------------------------------------------------------------

/// C: `AddIdentityCLUTfloat`.
pub fn identity_clut_float_table() -> [f32; 24] {
    [
        0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0,
        1.0, 1.0, 1.0,
    ]
}

/// C: `Check16LUT`. j in 0..65535 (the C loop excludes 65535).
fn check_16_lut(lut: &Pipeline) -> bool {
    let mut n2 = 0;
    for j in 0..65535u32 {
        let inw = [j as u16; 3];
        let mut outw = [0u16; 3];
        lut.eval16(&inw, &mut outw);
        for o in outw {
            if o as u32 != j {
                n2 += 1;
            }
        }
    }
    n2 == 0
}

/// C: `CheckFloatLUT`.
fn check_float_lut(lut: &Pipeline) -> bool {
    let mut n1 = 0;
    for j in 0..65535u32 {
        let inf = [j as f32 / 65535.0f32; 3];
        let mut outf = [0f32; 3];
        lut.eval_f32(&inf, &mut outf);
        for o in outf {
            let a = (o as f64 * 65535.0 + 0.5).floor() as i32;
            if a != j as i32 {
                n1 += 1;
            }
        }
    }
    n1 == 0
}

// ---- CheckLUT ---------------------------------------------------------------------------------------

/// C: `CheckLUT` Pass 1. Identity curves, identity 16-bit CLUT, identity curves.
fn write_lut(h: &Harness, p: &mut Profile, tag: TagSig) -> TestResult {
    let mut lut = Pipeline::new(3, 3).map_err(|e| e.to_string())?;
    let e = |e: lcms_core::Error| e.to_string();
    lut.insert_stage(StageLoc::Begin, Stage::alloc_identity_curves(&h.ctx, 3).map_err(e)?).map_err(e)?;
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_clut(&h.ctx, 3).map_err(e)?).map_err(e)?;
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(&h.ctx, 3).map_err(e)?).map_err(e)?;
    write(p, tag, TagValue::Lut(lut))
}

/// C: `CheckLUT` Pass 2.
fn read_lut(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Lut(l) = &*v else { return Err("not a LUT".into()) };
    if check_16_lut(l) {
        Ok(())
    } else {
        Err("LUT is not identity".into())
    }
}

const LUT_TAGS: &[TagSig] = &[
    TagSig::A_TO_B0,
    TagSig::A_TO_B1,
    TagSig::A_TO_B2,
    TagSig::B_TO_A0,
    TagSig::B_TO_A1,
    TagSig::B_TO_A2,
    TagSig::PREVIEW0,
    TagSig::PREVIEW1,
    TagSig::PREVIEW2,
    TagSig::GAMUT,
];
const LUT: Group = Group { title: "Tags holding LUTs", tags: LUT_TAGS, write: write_lut, read: read_lut };

// ---- CheckMPE ---------------------------------------------------------------------------------------

/// C: `CreateSegmentedCurve`. Segment x0 `-1E22F` and x1 `1E22F` are f32 literals.
pub fn create_segmented_curve(ctx: &Context) -> ToneCurve {
    let mut p = [0.0f64; 10];
    p[0] = 1.0;
    let segs = [
        CurveSegment::Parametric { x0: -1e22f32, x1: 0.0, ty: 6, params: p },
        CurveSegment::Sampled { x0: 0.0, x1: 1.0, points: vec![0.0, 1.0] },
        CurveSegment::Parametric { x0: 1.0, x1: 1e22f32, ty: 6, params: p },
    ];
    ToneCurve::build_segmented(ctx, &segs).expect("cmsBuildSegmentedToneCurve")
}

/// C: `CheckMPE` Pass 1. LabV2ToV4, LabV4ToV2, identity float CLUT, three segmented curves.
fn write_mpe(h: &Harness, p: &mut Profile, tag: TagSig) -> TestResult {
    let e = |e: lcms_core::Error| e.to_string();
    let mut lut = Pipeline::new(3, 3).map_err(e)?;
    lut.insert_stage(StageLoc::Begin, Stage::alloc_lab_v2_to_v4().map_err(e)?).map_err(e)?;
    lut.insert_stage(StageLoc::End, Stage::alloc_lab_v4_to_v2().map_err(e)?).map_err(e)?;
    let table = identity_clut_float_table();
    lut.insert_stage(StageLoc::End, Stage::alloc_clut_float(&h.ctx, 2, 3, 3, Some(&table)).map_err(e)?)
        .map_err(e)?;
    let g = create_segmented_curve(&h.ctx);
    let curves = [g.clone(), g.clone(), g];
    lut.insert_stage(StageLoc::End, Stage::alloc_tone_curves(&h.ctx, 3, Some(&curves)).map_err(e)?).map_err(e)?;
    write(p, tag, TagValue::Lut(lut))
}

/// C: `CheckMPE` Pass 2.
fn read_mpe(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Lut(l) = &*v else { return Err("not a LUT".into()) };
    if check_float_lut(l) {
        Ok(())
    } else {
        Err("MPE is not identity".into())
    }
}

const MPE_TAGS: &[TagSig] = &[
    TagSig::D_TO_B0,
    TagSig::D_TO_B1,
    TagSig::D_TO_B2,
    TagSig::D_TO_B3,
    TagSig::B_TO_D0,
    TagSig::B_TO_D1,
    TagSig::B_TO_D2,
    TagSig::B_TO_D3,
];
const MPE: Group = Group { title: "Tags holding MPE", tags: MPE_TAGS, write: write_mpe, read: read_mpe };

// ---- CheckUcrBg, CheckCRDinfo -----------------------------------------------------------------------

/// C: `CheckUcrBg` Pass 1.
fn write_ucr_bg(h: &Harness, p: &mut Profile, tag: TagSig) -> TestResult {
    let mut desc = Mlu::alloc(1);
    if !desc.set_ascii(b"", b"", b"test UCR/BG") {
        return Err("cmsMLUsetASCII failed".into());
    }
    let ucr = ToneCurve::build_gamma(&h.ctx, 2.4).map_err(|e| e.to_string())?;
    let bg = ToneCurve::build_gamma(&h.ctx, -2.2).map_err(|e| e.to_string())?;
    write(p, tag, TagValue::UcrBg(UcrBg { ucr, bg, desc }))
}

/// C: `CheckUcrBg` Pass 2. Only the description is verified.
fn read_ucr_bg(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::UcrBg(u) = &*v else { return Err("not UcrBg".into()) };
    if ascii(&u.desc, b"", b"") != b"test UCR/BG" {
        return Err("bad UCR/BG description".into());
    }
    Ok(())
}

const UCR_BG: Group =
    Group { title: "Tags holding UCR/BG", tags: &[TagSig::UCR_BG], write: write_ucr_bg, read: read_ucr_bg };

const CRD_STRINGS: &[(&[u8], &str)] = &[
    (b"nm", "test postscript"),
    (b"#0", "perceptual"),
    (b"#1", "relative_colorimetric"),
    (b"#2", "saturation"),
    (b"#3", "absolute_colorimetric"),
];

/// C: `CheckCRDinfo` Pass 1.
fn write_crd_info(_h: &Harness, p: &mut Profile, tag: TagSig) -> TestResult {
    let mut m = Mlu::alloc(5);
    for (country, s) in CRD_STRINGS {
        if !m.set_wide(b"PS", country, &wide(s)) {
            return Err("cmsMLUsetWide failed".into());
        }
    }
    write(p, tag, TagValue::CrdInfo(m))
}

/// C: `CheckCRDinfo` Pass 2.
fn read_crd_info(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::CrdInfo(m) = &*v else { return Err("not CrdInfo".into()) };
    for (country, s) in CRD_STRINGS {
        if ascii(m, b"PS", country) != s.as_bytes() {
            return Err(format!("CRD info {s:?} mismatch"));
        }
    }
    Ok(())
}

const CRD_INFO: Group =
    Group { title: "Tags holding CRD info", tags: &[TagSig::CRD_INFO], write: write_crd_info, read: read_crd_info };

// ---- Profile sequence -------------------------------------------------------------------------------

/// C: `SetOneStr`.
pub fn set_one_str(s1: &str, s2: &str) -> Mlu {
    let mut m = Mlu::alloc(0);
    assert!(m.set_wide(b"en", b"US", &wide(s1)));
    assert!(m.set_wide(b"es", b"ES", &wide(s2)));
    m
}

fn one_str(n: usize) -> Mlu {
    set_one_str(&format!("Hello, world {n}"), &format!("Hola, mundo {n}"))
}

/// C: `CheckOneStr`.
fn check_one_str(m: &Mlu, n: usize) -> bool {
    ascii(m, b"en", b"US") == format!("Hello, world {n}").as_bytes()
        && ascii(m, b"es", b"ES") == format!("Hola, mundo {n}").as_bytes()
}

const SEQ_ATTRS: [u64; 3] = [TRANSPARENCY | MATTE, REFLECTIVE | MATTE, TRANSPARENCY | GLOSSY];

/// C: `CheckProfileSequenceTag` Pass 1. No `CMS_DONT_USE_INT64` branch (attributes are `u64`).
fn write_profile_sequence(_h: &Harness, p: &mut Profile, tag: TagSig) -> TestResult {
    let mut s = Seq::alloc(3).ok_or("cmsAllocProfileSequenceDescription failed")?;
    for i in 0..3 {
        s.seq[i].manufacturer = one_str(i);
        s.seq[i].model = one_str(i);
        s.seq[i].attributes = SEQ_ATTRS[i];
    }
    write(p, tag, TagValue::ProfileSeq(s))
}

/// C: `CheckProfileSequenceTag` Pass 2.
fn read_profile_sequence(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::ProfileSeq(s) = &*v else { return Err("not a profile sequence".into()) };
    if s.seq.len() != 3 {
        return Err("sequence length".into());
    }
    for i in 0..3 {
        if s.seq[i].attributes != SEQ_ATTRS[i] {
            return Err(format!("attributes {i}"));
        }
    }
    for i in 0..3 {
        if !check_one_str(&s.seq[i].manufacturer, i) || !check_one_str(&s.seq[i].model, i) {
            return Err(format!("manufacturer/model strings {i}"));
        }
    }
    Ok(())
}

const PSEQ: Group = Group {
    title: "Tags holding profile sequence description",
    tags: &[TagSig::PROFILE_SEQUENCE_DESC],
    write: write_profile_sequence,
    read: read_profile_sequence,
};

const SEQ_IDS: [&[u8; 16]; 3] = [b"0123456789ABCDEF", b"1111111111111111", b"2222222222222222"];

/// C: `CheckProfileSequenceIDTag` Pass 1.
fn write_profile_sequence_id(_h: &Harness, p: &mut Profile, tag: TagSig) -> TestResult {
    let mut s = Seq::alloc(3).ok_or("cmsAllocProfileSequenceDescription failed")?;
    for i in 0..3 {
        s.seq[i].profile_id = ProfileId(*SEQ_IDS[i]);
        s.seq[i].description = one_str(i);
    }
    write(p, tag, TagValue::ProfileSeq(s))
}

/// C: `CheckProfileSequenceIDTag` Pass 2.
fn read_profile_sequence_id(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::ProfileSeq(s) = &*v else { return Err("not a profile sequence".into()) };
    if s.seq.len() != 3 {
        return Err("sequence length".into());
    }
    for i in 0..3 {
        if s.seq[i].profile_id.0 != *SEQ_IDS[i] {
            return Err(format!("profile id {i}"));
        }
    }
    for i in 0..3 {
        if !check_one_str(&s.seq[i].description, i) {
            return Err(format!("description {i}"));
        }
    }
    Ok(())
}

const PSEQ_ID: Group = Group {
    title: "Tags holding profile sequence identifiers",
    tags: &[TagSig::PROFILE_SEQUENCE_ID],
    write: write_profile_sequence_id,
    read: read_profile_sequence_id,
};

// ---- Viewing conditions, VCGT -----------------------------------------------------------------------

/// C: `CheckICCViewingConditions` Pass 1.
fn write_viewing(_h: &Harness, p: &mut Profile, tag: TagSig) -> TestResult {
    write(
        p,
        tag,
        TagValue::ViewingConditions(ViewingConditions {
            illuminant_type: 1,
            illuminant_xyz: CieXyz { X: 0.1, Y: 0.2, Z: 0.3 },
            surround_xyz: CieXyz { X: 0.4, Y: 0.5, Z: 0.6 },
        }),
    )
}

/// C: `CheckICCViewingConditions` Pass 2. Tolerance 0.001.
fn read_viewing(h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::ViewingConditions(v) = &*v else { return Err("not viewing conditions".into()) };
    if v.illuminant_type != 1 {
        return Err("IlluminantType".into());
    }
    h.is_good_val("IlluminantXYZ.X", v.illuminant_xyz.X, 0.1, 0.001)?;
    h.is_good_val("IlluminantXYZ.Y", v.illuminant_xyz.Y, 0.2, 0.001)?;
    h.is_good_val("IlluminantXYZ.Z", v.illuminant_xyz.Z, 0.3, 0.001)?;
    h.is_good_val("SurroundXYZ.X", v.surround_xyz.X, 0.4, 0.001)?;
    h.is_good_val("SurroundXYZ.Y", v.surround_xyz.Y, 0.5, 0.001)?;
    h.is_good_val("SurroundXYZ.Z", v.surround_xyz.Z, 0.6, 0.001)?;
    Ok(())
}

const VIEWING: Group = Group {
    title: "Tags holding viewing conditions",
    tags: &[TagSig::VIEWING_CONDITIONS],
    write: write_viewing,
    read: read_viewing,
};

/// C: `CheckVCGT` Pass 1. Gammas 1.1, 2.2, 3.4.
fn write_vcgt(h: &Harness, p: &mut Profile, tag: TagSig) -> TestResult {
    let b = |g| ToneCurve::build_gamma(&h.ctx, g).map_err(|e| e.to_string());
    write(p, tag, TagValue::Vcgt([b(1.1)?, b(2.2)?, b(3.4)?]))
}

/// C: `CheckVCGT` Pass 2. `cmsEstimateGamma(curve, 0.01)` within 0.001.
fn read_vcgt(h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Vcgt(c) = &*v else { return Err("not VCGT".into()) };
    h.is_good_val("VCGT R", c[0].estimate_gamma(0.01), 1.1, 0.001)?;
    h.is_good_val("VCGT G", c[1].estimate_gamma(0.01), 2.2, 0.001)?;
    h.is_good_val("VCGT B", c[2].estimate_gamma(0.01), 3.4, 0.001)?;
    Ok(())
}

const VCGT: Group = Group { title: "Tags holding VCGT", tags: &[TagSig::VCGT], write: write_vcgt, read: read_vcgt };

// ---- Dictionaries -----------------------------------------------------------------------------------

/// C: `CheckDictionary16` Pass 1 (unused in the C driver, shares the `meta` tag with `CheckDictionary24`).
fn write_dict16(_h: &Harness, p: &mut Profile, tag: TagSig) -> TestResult {
    let mut d = Dict::alloc();
    d.add_entry(&wide("Name0"), None, None, None);
    d.add_entry(&wide("Name1"), Some(&[]), None, None);
    d.add_entry(&wide("Name"), Some(&wide("String")), None, None);
    d.add_entry(&wide("Name2"), Some(&wide("12")), None, None);
    write(p, tag, TagValue::Dict(d))
}

/// C: `CheckDictionary16` Pass 2. List order is the reverse of insertion order.
fn read_dict16(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Dict(d) = &*v else { return Err("not a dictionary".into()) };
    let e: Vec<_> = d.iter().collect();
    if e.len() != 4 {
        return Err(format!("{} entries", e.len()));
    }
    if e[0].name != wide("Name2") || e[0].value.as_deref() != Some(&wide("12")[..]) {
        return Err("entry 0".into());
    }
    if e[1].name != wide("Name") || e[1].value.as_deref() != Some(&wide("String")[..]) {
        return Err("entry 1".into());
    }
    if e[2].name != wide("Name1") || !matches!(e[2].value.as_deref(), Some(v) if v.is_empty()) {
        return Err("entry 2 (empty, non-NULL value)".into());
    }
    if e[3].name != wide("Name0") || e[3].value.is_some() {
        return Err("entry 3 (NULL value)".into());
    }
    Ok(())
}

/// C: `CheckDictionary24` Pass 1.
fn write_dict24(_h: &Harness, p: &mut Profile, tag: TagSig) -> TestResult {
    let mut d = Dict::alloc();
    let mut dn = Mlu::alloc(0);
    for (l, c, s) in [
        (b"en", b"US", "Hello, world"),
        (b"es", b"ES", "Hola, mundo"),
        (b"fr", b"FR", "Bonjour, le monde"),
        (b"ca", b"CA", "Hola, mon"),
    ] {
        assert!(dn.set_wide(l, c, &wide(s)));
    }
    d.add_entry(&wide("Name"), Some(&wide("String")), Some(&dn), None);
    d.add_entry(&wide("Name2"), Some(&wide("12")), None, None);
    write(p, tag, TagValue::Dict(d))
}

/// C: `CheckDictionary24` Pass 2. C accumulates string mismatches in `rc` and then fails with `Fail()` but still
/// returns 1; here every mismatch fails the check, which is what the C message intends.
fn read_dict24(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Dict(d) = &*v else { return Err("not a dictionary".into()) };
    let e: Vec<_> = d.iter().collect();
    if e.len() < 2 {
        return Err("too few entries".into());
    }
    if e[0].name != wide("Name2") || e[0].value.as_deref() != Some(&wide("12")[..]) {
        return Err("entry 0".into());
    }
    if e[1].name != wide("Name") || e[1].value.as_deref() != Some(&wide("String")[..]) {
        return Err("entry 1".into());
    }
    let dn = e[1].display_name.as_ref().ok_or("missing DisplayName")?;
    for (l, c, s) in [
        (b"en", b"US", "Hello, world"),
        (b"es", b"ES", "Hola, mundo"),
        (b"fr", b"FR", "Bonjour, le monde"),
        (b"ca", b"CA", "Hola, mon"),
    ] {
        let got = ascii(dn, l, c);
        if got != s.as_bytes() {
            return Err(format!("Unexpected string '{}'", String::from_utf8_lossy(&got)));
        }
    }
    Ok(())
}

const DICT24: Group = Group { title: "Tags holding dictionary", tags: &[TagSig::META], write: write_dict24, read: read_dict24 };
const DICT16: Group = Group { title: "Tags holding dictionary (v16)", tags: &[TagSig::META], write: write_dict16, read: read_dict16 };

// ---- Drivers ----------------------------------------------------------------------------------------

/// Order in `CheckProfileCreation` (dictionary excluded: `CheckDictionary24` only, via `DICT24`).
const GROUPS: &[Group] = &[LUT, CRD_INFO, UCR_BG, MPE, PSEQ, PSEQ_ID, VIEWING, VCGT, DICT24];

fn run_group(g: &Group) {
    check(g.title, |h| {
        let mut p = new_profile(h);
        for &t in g.tags {
            (g.write)(h, &mut p, t)?;
        }
        let q = reopen(h, &p)?;
        for &t in g.tags {
            (g.read)(h, &q, t)?;
        }
        Ok(())
    });
}

#[test]
fn lut_tags() {
    run_group(&LUT);
}

#[test]
fn mpe_tags() {
    run_group(&MPE);
}

#[test]
fn ucr_bg_tag() {
    run_group(&UCR_BG);
}

#[test]
fn crd_info_tag() {
    run_group(&CRD_INFO);
}

#[test]
fn profile_sequence_tag() {
    run_group(&PSEQ);
}

#[test]
fn profile_sequence_id_tag() {
    run_group(&PSEQ_ID);
}

#[test]
fn viewing_conditions_tag() {
    run_group(&VIEWING);
}

#[test]
fn vcgt_tag() {
    run_group(&VCGT);
}

#[test]
fn dictionary24_tag() {
    run_group(&DICT24);
}

/// `CheckDictionary16` is unused by the C driver. C `cmsReadTag` returns NULL for that dictionary (the empty
/// non-NULL value of "Name1"; confirmed by `lcms-diff/tests/testbed_tags_complex.rs`), so the C check could never
/// pass. Rust matches: the write succeeds and the read-back fails. `read_dict16` is kept to document the expected
/// shape (reverse order, NULL vs empty) should the C behaviour ever change.
#[test]
fn dictionary16_tag() {
    check("Dictionary16 write", |h| {
        let mut p = new_profile(h);
        (DICT16.write)(h, &mut p, TagSig::META)?;
        let q = reopen(h, &p)?;
        let _ = DICT16.read;
        if read(&q, TagSig::META).is_ok() {
            return Err("C returns NULL for this dictionary; Rust read must fail too".into());
        }
        // The failed read is signalled through the log sink; that is the behaviour under test.
        h.sink.take();
        Ok(())
    });
}

/// C: the complex-tag part of `CheckProfileCreation`: every group in one profile, one save and reopen.
#[test]
fn all_complex_tags_in_one_profile() {
    check("Complex tags in one profile", |h| {
        let mut p = new_profile(h);
        for g in GROUPS {
            for &t in g.tags {
                (g.write)(h, &mut p, t)?;
            }
        }
        let q = reopen(h, &p)?;
        for g in GROUPS {
            h.sub_test(g.title);
            for &t in g.tags {
                (g.read)(h, &q, t)?;
            }
        }
        Ok(())
    });
}

/// `CreateSegmentedCurve` is an identity (sampled {0,1} on [0,1], linear outside).
#[test]
fn segmented_curve_is_identity() {
    let h = Harness::new();
    let c = create_segmented_curve(&h.ctx);
    for j in (0..=65535u32).step_by(257) {
        let x = j as f32 / 65535.0;
        assert!((c.eval_f32(x) - x).abs() < 1e-5, "x={x}");
    }
}

/// `CheckOneStr` rejects a wrong index.
#[test]
fn one_str_helpers() {
    let m = one_str(2);
    assert!(check_one_str(&m, 2));
    assert!(!check_one_str(&m, 1));
}

/// Pass 2 fails on a profile lacking the tag.
#[test]
fn missing_tag_fails_pass_two() {
    check("Missing tag", |h| {
        let p = new_profile(h);
        if read_vcgt(h, &p, TagSig::VCGT).is_ok() {
            return Err("reading an absent tag must fail".into());
        }
        Ok(())
    });
}
