//! Differential tests for the complex tag round trips of `testbed/testcms2.c` (unit `test-tags-complex`).
//!
//! The Rust side is `lcms-core/tests/tags_complex.rs`. Each case replays the Pass 1 writes of one C check
//! (`CheckLUT`, `CheckMPE`, `CheckUcrBg`, `CheckCRDinfo`, `CheckProfileSequenceTag`, `CheckProfileSequenceIDTag`,
//! `CheckICCViewingConditions`, `CheckVCGT`, `CheckDictionary24`, `CheckDictionary16`) against the C library
//! and the Rust port, then compares the saved bytes (creation date normalised), the raw tag bytes, and the
//! cooked values read back from the reopened profile (pipelines are evaluated over all 65535 grey inputs).
use core::ffi::{c_char, c_void};
use lcms_core::context::Context;
use lcms_core::gamma::{CurveSegment, ToneCurve};
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::named::{Dict, Mlu, Seq};
use lcms_core::profile::Profile;
use lcms_core::sig::TagSig;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyz, DateTime, ProfileId, UcrBg, ViewingConditions};
use lcms_diff::ffi::save_profile_to_vec;

type H = *mut c_void;
const NULL: *mut c_void = std::ptr::null_mut();

#[repr(C)]
#[derive(Clone, Copy)]
struct CSeg {
    x0: f32,
    x1: f32,
    ty: i32,
    params: [f64; 10],
    n_grid: u32,
    sampled: *mut f32,
}

#[repr(C)]
struct CViewing {
    illuminant: [f64; 3],
    surround: [f64; 3],
    illuminant_type: u32,
}

#[repr(C)]
struct CUcrBg {
    ucr: *mut c_void,
    bg: *mut c_void,
    desc: *mut c_void,
}

#[repr(C)]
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

#[repr(C)]
struct CSeq {
    n: u32,
    ctx: *mut c_void,
    seq: *mut CPseqDesc,
}

#[repr(C)]
struct CDictEntry {
    next: *const CDictEntry,
    display_name: *const c_void,
    display_value: *const c_void,
    name: *const i32,
    value: *const i32,
}

extern "C" {
    fn cmsCreateProfilePlaceholder(ctx: H) -> H;
    fn cmsSetProfileVersion(h: H, v: f64);
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsOpenProfileFromMemTHR(ctx: H, p: *const u8, n: u32) -> H;
    fn cmsWriteTag(h: H, sig: u32, data: *const c_void) -> i32;
    fn cmsReadTag(h: H, sig: u32) -> *const c_void;
    fn cmsReadRawTag(h: H, sig: u32, data: *mut u8, n: u32) -> u32;
    fn cmsBuildGamma(ctx: H, g: f64) -> H;
    fn cmsBuildSegmentedToneCurve(ctx: H, n: u32, s: *const CSeg) -> H;
    fn cmsFreeToneCurve(c: H);
    fn cmsEstimateGamma(c: *const c_void, precision: f64) -> f64;
    fn cmsEvalToneCurve16(c: *const c_void, v: u16) -> u16;
    fn cmsMLUalloc(ctx: H, n: u32) -> H;
    fn cmsMLUsetASCII(m: H, lang: *const c_char, country: *const c_char, s: *const c_char) -> i32;
    fn cmsMLUsetWide(m: H, lang: *const c_char, country: *const c_char, s: *const i32) -> i32;
    fn cmsMLUgetASCII(m: *const c_void, lang: *const c_char, country: *const c_char, buf: *mut c_char, n: u32) -> u32;
    fn cmsMLUfree(m: H);
    fn cmsPipelineAlloc(ctx: H, i: u32, o: u32) -> H;
    fn cmsPipelineFree(p: H);
    fn cmsPipelineInsertStage(p: H, loc: u32, s: H) -> i32;
    fn cmsPipelineEval16(i: *const u16, o: *mut u16, p: *const c_void);
    fn cmsPipelineEvalFloat(i: *const f32, o: *mut f32, p: *const c_void);
    fn _cmsStageAllocIdentityCurves(ctx: H, n: u32) -> H;
    fn _cmsStageAllocIdentityCLut(ctx: H, n: u32) -> H;
    fn _cmsStageAllocLabV2ToV4(ctx: H) -> H;
    fn _cmsStageAllocLabV4ToV2(ctx: H) -> H;
    fn cmsStageAllocCLutFloat(ctx: H, n: u32, i: u32, o: u32, t: *const f32) -> H;
    fn cmsStageAllocToneCurves(ctx: H, n: u32, c: *const H) -> H;
    fn cmsAllocProfileSequenceDescription(ctx: H, n: u32) -> *mut CSeq;
    fn cmsFreeProfileSequenceDescription(s: *mut CSeq);
    fn cmsDictAlloc(ctx: H) -> H;
    fn cmsDictFree(d: H);
    fn cmsDictAddEntry(d: H, name: *const i32, value: *const i32, dn: *const c_void, dv: *const c_void) -> i32;
    fn cmsDictGetEntryList(d: H) -> *const CDictEntry;
}

fn clock() -> FixedClock {
    FixedClock(DateTime::default())
}

fn norm(mut v: Vec<u8>) -> Vec<u8> {
    if v.len() >= 36 {
        v[24..36].fill(0);
    }
    v
}

fn wide(s: &str) -> Vec<i32> {
    let mut v: Vec<i32> = s.chars().map(|c| c as i32).collect();
    v.push(0);
    v
}

fn cc(b: &'static [u8]) -> *const c_char {
    assert_eq!(*b.last().unwrap(), 0);
    b.as_ptr().cast()
}

fn c_ascii(m: *const c_void, lang: &[u8], country: &[u8]) -> Vec<u8> {
    let mut l = [0u8; 3];
    let mut c = [0u8; 3];
    l[..lang.len()].copy_from_slice(lang);
    c[..country.len()].copy_from_slice(country);
    let mut buf = [0 as c_char; 256];
    unsafe { cmsMLUgetASCII(m, l.as_ptr().cast(), c.as_ptr().cast(), buf.as_mut_ptr(), 256) };
    let b: Vec<u8> = buf.iter().map(|&x| x as u8).collect();
    let n = b.iter().position(|&x| x == 0).unwrap_or(256);
    b[..n].to_vec()
}

fn r_ascii(m: &Mlu, lang: &[u8], country: &[u8]) -> Vec<u8> {
    let mut buf = [0u8; 256];
    m.get_ascii(lang, country, Some(&mut buf));
    let n = buf.iter().position(|&x| x == 0).unwrap_or(256);
    buf[..n].to_vec()
}

fn c_raw(h: H, sig: TagSig) -> Option<Vec<u8>> {
    let n = unsafe { cmsReadRawTag(h, sig.0, std::ptr::null_mut(), 0) };
    if n == 0 {
        return None;
    }
    let mut v = vec![0u8; n as usize];
    assert_eq!(unsafe { cmsReadRawTag(h, sig.0, v.as_mut_ptr(), n) }, n);
    Some(v)
}

fn r_raw(p: &Profile, sig: TagSig) -> Option<Vec<u8>> {
    match p.read_raw_tag(sig) {
        Ok(Some(v)) if !v.is_empty() => Some(v),
        _ => None,
    }
}

const IDENT_TABLE: [f32; 24] = [
    0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0, 1.0,
    1.0, 1.0,
];

fn c_segmented_curve() -> H {
    let mut p = [0.0f64; 10];
    p[0] = 1.0;
    let mut sampled = [0.0f32, 1.0];
    let segs = [
        CSeg { x0: -1e22f32, x1: 0.0, ty: 6, params: p, n_grid: 0, sampled: std::ptr::null_mut() },
        CSeg { x0: 0.0, x1: 1.0, ty: 0, params: [0.0; 10], n_grid: 2, sampled: sampled.as_mut_ptr() },
        CSeg { x0: 1.0, x1: 1e22f32, ty: 6, params: p, n_grid: 0, sampled: std::ptr::null_mut() },
    ];
    let c = unsafe { cmsBuildSegmentedToneCurve(NULL, 3, segs.as_ptr()) };
    assert!(!c.is_null());
    c
}

fn r_segmented_curve(ctx: &Context) -> ToneCurve {
    let mut p = [0.0f64; 10];
    p[0] = 1.0;
    ToneCurve::build_segmented(
        ctx,
        &[
            CurveSegment::Parametric { x0: -1e22f32, x1: 0.0, ty: 6, params: p },
            CurveSegment::Sampled { x0: 0.0, x1: 1.0, points: vec![0.0, 1.0] },
            CurveSegment::Parametric { x0: 1.0, x1: 1e22f32, ty: 6, params: p },
        ],
    )
    .unwrap()
}

fn c_one_str(n: usize) -> H {
    unsafe {
        let m = cmsMLUalloc(NULL, 0);
        cmsMLUsetWide(m, cc(b"en\0"), cc(b"US\0"), wide(&format!("Hello, world {n}")).as_ptr());
        cmsMLUsetWide(m, cc(b"es\0"), cc(b"ES\0"), wide(&format!("Hola, mundo {n}")).as_ptr());
        m
    }
}

fn r_one_str(n: usize) -> Mlu {
    let mut m = Mlu::alloc(0);
    assert!(m.set_wide(b"en", b"US", &wide(&format!("Hello, world {n}"))));
    assert!(m.set_wide(b"es", b"ES", &wide(&format!("Hola, mundo {n}"))));
    m
}

const ATTRS: [u64; 3] = [1 | 2, 0 | 2, 1 | 0];
const IDS: [&[u8; 16]; 3] = [b"0123456789ABCDEF", b"1111111111111111", b"2222222222222222"];

/// One case: the tags it writes and the C and Rust Pass 1 writers.
struct Case {
    name: &'static str,
    tags: Vec<TagSig>,
    c_write: fn(H, TagSig),
    r_write: fn(&Context, &mut Profile, TagSig),
}

fn put(p: &mut Profile, sig: TagSig, v: TagValue) {
    p.write_tag(sig, Some(v)).expect("Rust write_tag");
}

fn cw(h: H, sig: TagSig, data: *const c_void) {
    assert_eq!(unsafe { cmsWriteTag(h, sig.0, data) }, 1, "C cmsWriteTag({:08x})", sig.0);
}

fn c_lut(h: H, sig: TagSig) {
    unsafe {
        let l = cmsPipelineAlloc(NULL, 3, 3);
        cmsPipelineInsertStage(l, 0, _cmsStageAllocIdentityCurves(NULL, 3));
        cmsPipelineInsertStage(l, 1, _cmsStageAllocIdentityCLut(NULL, 3));
        cmsPipelineInsertStage(l, 1, _cmsStageAllocIdentityCurves(NULL, 3));
        cw(h, sig, l);
        cmsPipelineFree(l);
    }
}

fn r_lut(ctx: &Context, p: &mut Profile, sig: TagSig) {
    let mut l = Pipeline::new(3, 3).unwrap();
    l.insert_stage(StageLoc::Begin, Stage::alloc_identity_curves(ctx, 3).unwrap()).unwrap();
    l.insert_stage(StageLoc::End, Stage::alloc_identity_clut(ctx, 3).unwrap()).unwrap();
    l.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, 3).unwrap()).unwrap();
    put(p, sig, TagValue::Lut(l));
}

fn c_mpe(h: H, sig: TagSig) {
    unsafe {
        let l = cmsPipelineAlloc(NULL, 3, 3);
        cmsPipelineInsertStage(l, 0, _cmsStageAllocLabV2ToV4(NULL));
        cmsPipelineInsertStage(l, 1, _cmsStageAllocLabV4ToV2(NULL));
        cmsPipelineInsertStage(l, 1, cmsStageAllocCLutFloat(NULL, 2, 3, 3, IDENT_TABLE.as_ptr()));
        let g = c_segmented_curve();
        let gs = [g, g, g];
        cmsPipelineInsertStage(l, 1, cmsStageAllocToneCurves(NULL, 3, gs.as_ptr()));
        cmsFreeToneCurve(g);
        cw(h, sig, l);
        cmsPipelineFree(l);
    }
}

fn r_mpe(ctx: &Context, p: &mut Profile, sig: TagSig) {
    let mut l = Pipeline::new(3, 3).unwrap();
    l.insert_stage(StageLoc::Begin, Stage::alloc_lab_v2_to_v4().unwrap()).unwrap();
    l.insert_stage(StageLoc::End, Stage::alloc_lab_v4_to_v2().unwrap()).unwrap();
    l.insert_stage(StageLoc::End, Stage::alloc_clut_float(ctx, 2, 3, 3, Some(&IDENT_TABLE)).unwrap()).unwrap();
    let g = r_segmented_curve(ctx);
    let gs = [g.clone(), g.clone(), g];
    l.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 3, Some(&gs)).unwrap()).unwrap();
    put(p, sig, TagValue::Lut(l));
}

fn c_ucr(h: H, sig: TagSig) {
    unsafe {
        let m = CUcrBg { ucr: cmsBuildGamma(NULL, 2.4), bg: cmsBuildGamma(NULL, -2.2), desc: cmsMLUalloc(NULL, 1) };
        cmsMLUsetASCII(m.desc, cc(b"\0\0\0"), cc(b"\0\0\0"), cc(b"test UCR/BG\0"));
        cw(h, sig, (&m as *const CUcrBg).cast());
        cmsMLUfree(m.desc);
        cmsFreeToneCurve(m.bg);
        cmsFreeToneCurve(m.ucr);
    }
}

fn r_ucr(ctx: &Context, p: &mut Profile, sig: TagSig) {
    let mut desc = Mlu::alloc(1);
    assert!(desc.set_ascii(b"", b"", b"test UCR/BG"));
    let ucr = ToneCurve::build_gamma(ctx, 2.4).unwrap();
    let bg = ToneCurve::build_gamma(ctx, -2.2).unwrap();
    put(p, sig, TagValue::UcrBg(UcrBg { ucr, bg, desc }));
}

const CRD: &[(&[u8], &str)] = &[
    (b"nm\0", "test postscript"),
    (b"#0\0", "perceptual"),
    (b"#1\0", "relative_colorimetric"),
    (b"#2\0", "saturation"),
    (b"#3\0", "absolute_colorimetric"),
];

fn c_crd(h: H, sig: TagSig) {
    unsafe {
        let m = cmsMLUalloc(NULL, 5);
        for (c, s) in CRD {
            cmsMLUsetWide(m, cc(b"PS\0"), c.as_ptr().cast(), wide(s).as_ptr());
        }
        cw(h, sig, m);
        cmsMLUfree(m);
    }
}

fn r_crd(_: &Context, p: &mut Profile, sig: TagSig) {
    let mut m = Mlu::alloc(5);
    for (c, s) in CRD {
        assert!(m.set_wide(b"PS", &c[..2], &wide(s)));
    }
    put(p, sig, TagValue::CrdInfo(m));
}

fn c_pseq(h: H, sig: TagSig) {
    unsafe {
        let s = cmsAllocProfileSequenceDescription(NULL, 3);
        assert!(!s.is_null());
        for i in 0..3 {
            let d = &mut *(*s).seq.add(i);
            d.manufacturer = c_one_str(i);
            d.model = c_one_str(i);
            d.attributes = ATTRS[i];
        }
        cw(h, sig, s.cast());
        cmsFreeProfileSequenceDescription(s);
    }
}

fn r_pseq(_: &Context, p: &mut Profile, sig: TagSig) {
    let mut s = Seq::alloc(3).unwrap();
    for i in 0..3 {
        s.seq[i].manufacturer = r_one_str(i);
        s.seq[i].model = r_one_str(i);
        s.seq[i].attributes = ATTRS[i];
    }
    put(p, sig, TagValue::ProfileSeq(s));
}

fn c_pseq_id(h: H, sig: TagSig) {
    unsafe {
        let s = cmsAllocProfileSequenceDescription(NULL, 3);
        assert!(!s.is_null());
        for i in 0..3 {
            let d = &mut *(*s).seq.add(i);
            d.profile_id = *IDS[i];
            d.description = c_one_str(i);
        }
        cw(h, sig, s.cast());
        cmsFreeProfileSequenceDescription(s);
    }
}

fn r_pseq_id(_: &Context, p: &mut Profile, sig: TagSig) {
    let mut s = Seq::alloc(3).unwrap();
    for i in 0..3 {
        s.seq[i].profile_id = ProfileId(*IDS[i]);
        s.seq[i].description = r_one_str(i);
    }
    put(p, sig, TagValue::ProfileSeq(s));
}

fn c_viewing(h: H, sig: TagSig) {
    let v = CViewing { illuminant: [0.1, 0.2, 0.3], surround: [0.4, 0.5, 0.6], illuminant_type: 1 };
    cw(h, sig, (&v as *const CViewing).cast());
}

fn r_viewing(_: &Context, p: &mut Profile, sig: TagSig) {
    put(
        p,
        sig,
        TagValue::ViewingConditions(ViewingConditions {
            illuminant_type: 1,
            illuminant_xyz: CieXyz { X: 0.1, Y: 0.2, Z: 0.3 },
            surround_xyz: CieXyz { X: 0.4, Y: 0.5, Z: 0.6 },
        }),
    );
}

fn c_vcgt(h: H, sig: TagSig) {
    unsafe {
        let c = [cmsBuildGamma(NULL, 1.1), cmsBuildGamma(NULL, 2.2), cmsBuildGamma(NULL, 3.4)];
        cw(h, sig, c.as_ptr().cast());
        for x in c {
            cmsFreeToneCurve(x);
        }
    }
}

fn r_vcgt(ctx: &Context, p: &mut Profile, sig: TagSig) {
    let b = |g| ToneCurve::build_gamma(ctx, g).unwrap();
    put(p, sig, TagValue::Vcgt([b(1.1), b(2.2), b(3.4)]));
}

fn c_dict24(h: H, sig: TagSig) {
    unsafe {
        let d = cmsDictAlloc(NULL);
        let dn = cmsMLUalloc(NULL, 0);
        for (l, c, s) in [
            (b"en\0", b"US\0", "Hello, world"),
            (b"es\0", b"ES\0", "Hola, mundo"),
            (b"fr\0", b"FR\0", "Bonjour, le monde"),
            (b"ca\0", b"CA\0", "Hola, mon"),
        ] {
            cmsMLUsetWide(dn, cc(l), cc(c), wide(s).as_ptr());
        }
        cmsDictAddEntry(d, wide("Name").as_ptr(), wide("String").as_ptr(), dn, std::ptr::null());
        cmsMLUfree(dn);
        cmsDictAddEntry(d, wide("Name2").as_ptr(), wide("12").as_ptr(), std::ptr::null(), std::ptr::null());
        cw(h, sig, d);
        cmsDictFree(d);
    }
}

fn r_dict24(_: &Context, p: &mut Profile, sig: TagSig) {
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
    put(p, sig, TagValue::Dict(d));
}

fn c_dict16(h: H, sig: TagSig) {
    unsafe {
        let d = cmsDictAlloc(NULL);
        let n = std::ptr::null();
        cmsDictAddEntry(d, wide("Name0").as_ptr(), std::ptr::null(), n, n);
        cmsDictAddEntry(d, wide("Name1").as_ptr(), wide("").as_ptr(), n, n);
        cmsDictAddEntry(d, wide("Name").as_ptr(), wide("String").as_ptr(), n, n);
        cmsDictAddEntry(d, wide("Name2").as_ptr(), wide("12").as_ptr(), n, n);
        cw(h, sig, d);
        cmsDictFree(d);
    }
}

fn r_dict16(_: &Context, p: &mut Profile, sig: TagSig) {
    let mut d = Dict::alloc();
    d.add_entry(&wide("Name0"), None, None, None);
    d.add_entry(&wide("Name1"), Some(&[]), None, None);
    d.add_entry(&wide("Name"), Some(&wide("String")), None, None);
    d.add_entry(&wide("Name2"), Some(&wide("12")), None, None);
    put(p, sig, TagValue::Dict(d));
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "LUT",
            tags: vec![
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
            ],
            c_write: c_lut,
            r_write: r_lut,
        },
        Case {
            name: "MPE",
            tags: vec![
                TagSig::D_TO_B0,
                TagSig::D_TO_B1,
                TagSig::D_TO_B2,
                TagSig::D_TO_B3,
                TagSig::B_TO_D0,
                TagSig::B_TO_D1,
                TagSig::B_TO_D2,
                TagSig::B_TO_D3,
            ],
            c_write: c_mpe,
            r_write: r_mpe,
        },
        Case { name: "UcrBg", tags: vec![TagSig::UCR_BG], c_write: c_ucr, r_write: r_ucr },
        Case { name: "CRDinfo", tags: vec![TagSig::CRD_INFO], c_write: c_crd, r_write: r_crd },
        Case { name: "ProfileSequence", tags: vec![TagSig::PROFILE_SEQUENCE_DESC], c_write: c_pseq, r_write: r_pseq },
        Case { name: "ProfileSequenceId", tags: vec![TagSig::PROFILE_SEQUENCE_ID], c_write: c_pseq_id, r_write: r_pseq_id },
        Case { name: "Viewing", tags: vec![TagSig::VIEWING_CONDITIONS], c_write: c_viewing, r_write: r_viewing },
        Case { name: "VCGT", tags: vec![TagSig::VCGT], c_write: c_vcgt, r_write: r_vcgt },
        Case { name: "Dictionary24", tags: vec![TagSig::META], c_write: c_dict24, r_write: r_dict24 },
        Case { name: "Dictionary16", tags: vec![TagSig::META], c_write: c_dict16, r_write: r_dict16 },
    ]
}

fn eval_compare(c: *const c_void, l: &Pipeline, name: &str) {
    for j in 0..65535u32 {
        let inw = [j as u16; 3];
        let mut co = [0u16; 3];
        let mut ro = [0u16; 3];
        unsafe { cmsPipelineEval16(inw.as_ptr(), co.as_mut_ptr(), c) };
        l.eval16(&inw, &mut ro);
        assert_eq!(co, ro, "{name} eval16 at {j}");
        let inf = [j as f32 / 65535.0f32; 3];
        let mut cf = [0f32; 3];
        let mut rf = [0f32; 3];
        unsafe { cmsPipelineEvalFloat(inf.as_ptr(), cf.as_mut_ptr(), c) };
        l.eval_f32(&inf, &mut rf);
        let cb = cf.map(f32::to_bits);
        let rb = rf.map(f32::to_bits);
        assert_eq!(cb, rb, "{name} evalfloat at {j}");
    }
}

fn wcs(p: *const i32) -> Option<Vec<i32>> {
    if p.is_null() {
        return None;
    }
    let mut v = vec![];
    let mut i = 0;
    // SAFETY: C wide strings from the library are NUL terminated.
    unsafe {
        while *p.add(i) != 0 {
            v.push(*p.add(i));
            i += 1;
        }
    }
    Some(v)
}

fn mlu_pairs() -> [(&'static [u8], &'static [u8]); 9] {
    [
        (b"", b""),
        (b"en", b"US"),
        (b"es", b"ES"),
        (b"fr", b"FR"),
        (b"ca", b"CA"),
        (b"PS", b"nm"),
        (b"PS", b"#0"),
        (b"PS", b"#3"),
        (b"xx", b"YY"),
    ]
}

fn compare_mlu(c: *const c_void, r: &Mlu, what: &str) {
    for (l, k) in mlu_pairs() {
        assert_eq!(c_ascii(c, l, k), r_ascii(r, l, k), "{what} {:?}/{:?}", l, k);
    }
}

fn compare_cooked(h: H, p: &Profile, sig: TagSig) {
    let c = unsafe { cmsReadTag(h, sig.0) };
    let r = p.read_tag(sig).ok().flatten();
    assert_eq!(c.is_null(), r.is_none(), "presence of {:08x}", sig.0);
    let Some(rv) = r else { return };
    match &*rv {
        TagValue::Lut(l) => eval_compare(c, l, &format!("{:08x}", sig.0)),
        TagValue::UcrBg(u) => unsafe {
            let cu = &*(c as *const CUcrBg);
            compare_mlu(cu.desc, &u.desc, "ucr desc");
            for j in (0..=65535u32).step_by(7) {
                assert_eq!(cmsEvalToneCurve16(cu.ucr, j as u16), u.ucr.eval16(j as u16), "ucr {j}");
                assert_eq!(cmsEvalToneCurve16(cu.bg, j as u16), u.bg.eval16(j as u16), "bg {j}");
            }
        },
        TagValue::CrdInfo(m) => compare_mlu(c, m, "crd"),
        TagValue::ProfileSeq(s) => unsafe {
            let cs = &*(c as *const CSeq);
            assert_eq!(cs.n as usize, s.seq.len());
            for i in 0..cs.n as usize {
                let cd = &*cs.seq.add(i);
                let rd = &s.seq[i];
                assert_eq!(cd.device_mfg, rd.device_mfg);
                assert_eq!(cd.device_model, rd.device_model);
                assert_eq!(cd.attributes, rd.attributes);
                assert_eq!(cd.technology, rd.technology.0);
                assert_eq!(cd.profile_id, rd.profile_id.0);
                compare_mlu(cd.manufacturer, &rd.manufacturer, "mfg");
                compare_mlu(cd.model, &rd.model, "model");
                compare_mlu(cd.description, &rd.description, "desc");
            }
        },
        TagValue::ViewingConditions(v) => {
            let cv = unsafe { &*(c as *const CViewing) };
            let bits = |a: &[f64]| a.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
            assert_eq!(bits(&cv.illuminant), bits(&[v.illuminant_xyz.X, v.illuminant_xyz.Y, v.illuminant_xyz.Z]));
            assert_eq!(bits(&cv.surround), bits(&[v.surround_xyz.X, v.surround_xyz.Y, v.surround_xyz.Z]));
            assert_eq!(cv.illuminant_type, v.illuminant_type);
        }
        TagValue::Vcgt(rc) => {
            let cc = unsafe { std::slice::from_raw_parts(c as *const *const c_void, 3) };
            for i in 0..3 {
                let ce = unsafe { cmsEstimateGamma(cc[i], 0.01) };
                assert_eq!(ce.to_bits(), rc[i].estimate_gamma(0.01).to_bits(), "estimate gamma {i}");
                for j in (0..=65535u32).step_by(5) {
                    assert_eq!(unsafe { cmsEvalToneCurve16(cc[i], j as u16) }, rc[i].eval16(j as u16));
                }
            }
        }
        TagValue::Dict(d) => unsafe {
            let mut e = cmsDictGetEntryList(c as H);
            for re in d.iter() {
                assert!(!e.is_null(), "C dictionary shorter");
                let ce = &*e;
                assert_eq!(wcs(ce.name).unwrap(), re.name);
                assert_eq!(wcs(ce.value), re.value);
                assert_eq!(ce.display_name.is_null(), re.display_name.is_none());
                if let Some(dn) = &re.display_name {
                    compare_mlu(ce.display_name, dn, "display name");
                }
                assert_eq!(ce.display_value.is_null(), re.display_value.is_none());
                e = ce.next;
            }
            assert!(e.is_null(), "C dictionary longer");
        },
        _ => panic!("no comparison for {:08x}", sig.0),
    }
}

fn run_case(case: &Case) {
    let ctx = Context::new();
    let c = unsafe {
        let h = cmsCreateProfilePlaceholder(NULL);
        cmsSetProfileVersion(h, 4.3);
        h
    };
    let mut r = Profile::placeholder_with_clock(&ctx, &clock());
    r.set_version(4.3);
    for &t in &case.tags {
        (case.c_write)(c, t);
        (case.r_write)(&ctx, &mut r, t);
    }
    let c_bytes = save_profile_to_vec(c);
    let r_bytes = r.save_to_vec(&clock()).expect("Rust save");
    assert!(r_bytes.len() > 132 + 12 * case.tags.len(), "{}: saved profile too small", case.name);
    assert_eq!(norm(c_bytes.clone()), norm(r_bytes.clone()), "{}: saved bytes", case.name);

    // Pass 2 on both sides, each reading the same bytes.
    let ch = unsafe { cmsOpenProfileFromMemTHR(NULL, r_bytes.as_ptr(), r_bytes.len() as u32) };
    assert!(!ch.is_null());
    let rp = Profile::open_mem(&ctx, &r_bytes).expect("Rust reopen");
    for &t in &case.tags {
        assert_eq!(c_raw(ch, t), r_raw(&rp, t), "{}: raw {:08x}", case.name, t.0);
        compare_cooked(ch, &rp, t);
    }
    unsafe {
        cmsCloseProfile(ch);
        cmsCloseProfile(c);
    }
}

#[test]
fn lut_matches_c() {
    run_case(&cases()[0]);
}

#[test]
fn mpe_matches_c() {
    run_case(&cases()[1]);
}

#[test]
fn ucr_bg_matches_c() {
    run_case(&cases()[2]);
}

#[test]
fn crd_info_matches_c() {
    run_case(&cases()[3]);
}

#[test]
fn profile_sequence_matches_c() {
    run_case(&cases()[4]);
}

#[test]
fn profile_sequence_id_matches_c() {
    run_case(&cases()[5]);
}

#[test]
fn viewing_conditions_matches_c() {
    run_case(&cases()[6]);
}

#[test]
fn vcgt_matches_c() {
    run_case(&cases()[7]);
}

#[test]
fn dictionary24_matches_c() {
    run_case(&cases()[8]);
}

/// `CheckDictionary16` is unused in the C driver. Bytes must still match, and both sides must agree on whether
/// the read-back succeeds.
#[test]
fn dictionary16_matches_c() {
    let case = &cases()[9];
    run_case(case);
    // C `cmsReadTag` returns NULL for this dictionary (empty non-NULL value), which is why the testbed driver has
    // `CheckDictionary16` commented out. Rust must agree (run_case compared presence).
    let c = unsafe { cmsCreateProfilePlaceholder(NULL) };
    unsafe { cmsSetProfileVersion(c, 4.3) };
    c_dict16(c, TagSig::META);
    let bytes = save_profile_to_vec(c);
    let ch = unsafe { cmsOpenProfileFromMemTHR(NULL, bytes.as_ptr(), bytes.len() as u32) };
    assert!(unsafe { cmsReadTag(ch, TagSig::META.0) }.is_null());
    unsafe {
        cmsCloseProfile(ch);
        cmsCloseProfile(c);
    }
}
