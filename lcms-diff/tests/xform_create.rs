//! Differential tests for the xform-create unit (`Transform::new`, `new_multiprofile`, `new_extended`,
//! `new_proofing`) against cmsCreateTransformTHR / cmsCreateMultiprofileTransformTHR /
//! cmsCreateExtendedTransform / cmsCreateProofingTransformTHR of the C reference (src/cmsxform.c).
//!
//! Profiles are built on the Rust side, saved and opened by both libraries. Compared: success vs failure,
//! formats, pipeline stage count, and the output bytes of a random pixel buffer (bit-exact).
//! Not covered: gamut-check transforms (STUB(gmt-gamut-check)) and BPC (STUB(bp-detect)).
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::*;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::DateTime;
use lcms_core::virt::{rgb, simple};
use lcms_core::xform::Transform;
use lcms_diff as _;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsCreateExtendedTransform(
        ctx: H, n: u32, ps: *mut H, bpc: *mut i32, intents: *mut u32, adapt: *mut f64, gamut: H, pos: u32,
        inf: u32, outf: u32, flags: u32,
    ) -> H;
    fn cmsCreateTransformTHR(ctx: H, i: H, inf: u32, o: H, outf: u32, intent: u32, flags: u32) -> H;
    fn cmsCreateMultiprofileTransformTHR(ctx: H, ps: *mut H, n: u32, inf: u32, outf: u32, intent: u32, flags: u32) -> H;
    fn cmsCreateProofingTransformTHR(ctx: H, i: H, inf: u32, o: H, outf: u32, p: H, intent: u32, pintent: u32, flags: u32) -> H;
    fn cmsDeleteTransform(t: H);
    fn cmsDoTransform(t: H, i: *const u8, o: *mut u8, n: u32);
    fn cmsGetTransformInputFormat(t: H) -> u32;
    fn cmsGetTransformOutputFormat(t: H) -> u32;
    fn cmsGetTransformPipeline(t: H) -> H;
    fn cmsPipelineStageCount(p: H) -> u32;
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

const KINDS: usize = 9;
const NAMES: [&str; KINDS] =
    ["srgb2", "srgb4", "gray", "lab2", "lab4", "xyz", "cmyk", "cmyk-b", "rgb-link"];

fn is_v4(kind: usize) -> bool {
    matches!(kind, 1 | 4 | 5)
}

fn clut_lut(ctx: &Context, n_in: u32, n_out: u32, seed: u64) -> Pipeline {
    let mut r = Rng(seed | 1);
    let mut lut = Pipeline::new(n_in, n_out).unwrap();
    let grid = if n_in >= 4 { 3 } else { 5 };
    let size = (grid as usize).pow(n_in) * n_out as usize;
    let tab: Vec<u16> = (0..size).map(|_| r.next() as u16).collect();
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_in).unwrap()).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, grid, n_in, n_out, Some(&tab)).unwrap()).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_out).unwrap()).unwrap();
    lut
}

fn build(kind: usize) -> Vec<u8> {
    let ctx = Context::new();
    let ck = FixedClock(DateTime::default());
    let mut p = match kind {
        0 | 1 => {
            let mut p = rgb::create_srgb_profile_with_clock(&ctx, &ck).unwrap();
            if kind == 0 {
                p.set_version(2.1);
            }
            p
        }
        2 => {
            let g = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
            let mut p = simple::create_gray_profile_with_clock(&ctx, &ck, None, Some(&g)).unwrap();
            p.set_version(2.1);
            p
        }
        3 => simple::create_lab2_profile_with_clock(&ctx, &ck, None).unwrap(),
        4 => simple::create_lab4_profile_with_clock(&ctx, &ck, None).unwrap(),
        5 => simple::create_xyz_profile_with_clock(&ctx, &ck).unwrap(),
        6 | 7 => {
            let mut p = Profile::placeholder_with_clock(&ctx, &ck);
            p.set_version(2.1);
            p.set_device_class(ProfileClassSig::OUTPUT);
            p.set_color_space(ColorSpaceSig::CMYK);
            p.set_pcs(ColorSpaceSig::LAB);
            let seed = if kind == 6 { 11 } else { 99 };
            for (i, (a, b)) in [
                (TagSig::A_TO_B0, TagSig::B_TO_A0),
                (TagSig::A_TO_B1, TagSig::B_TO_A1),
                (TagSig::A_TO_B2, TagSig::B_TO_A2),
            ]
            .iter()
            .enumerate()
            {
                p.write_tag(*a, Some(TagValue::Lut(clut_lut(&ctx, 4, 3, seed + i as u64)))).unwrap();
                p.write_tag(*b, Some(TagValue::Lut(clut_lut(&ctx, 3, 4, seed + 7 + i as u64)))).unwrap();
            }
            p
        }
        _ => {
            let g = [
                ToneCurve::build_gamma(&ctx, 1.0).unwrap(),
                ToneCurve::build_gamma(&ctx, 2.0).unwrap(),
                ToneCurve::build_gamma(&ctx, 0.5).unwrap(),
            ];
            let mut p = simple::create_linearization_device_link_with_clock(&ctx, &ck, ColorSpaceSig::RGB, &g).unwrap();
            p.set_version(2.1);
            p
        }
    };
    let _ = &mut p;
    p.save_to_vec(&ck).unwrap()
}


fn pix_bytes(f: PixelFormat) -> usize {
    let b = if f.bytes() == 0 { 8 } else { f.bytes() as usize };
    (f.channels() + f.extra()) as usize * b
}

fn open_c(b: &[u8]) -> H {
    let h = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), b.as_ptr(), b.len() as u32) };
    assert!(!h.is_null());
    h
}

/// Random input for a format: valid floats for float/double formats, random bytes otherwise.
fn input_for(f: PixelFormat, n: usize, seed: u64) -> Vec<u8> {
    let mut r = Rng(seed | 1);
    let pb = pix_bytes(f);
    let mut v = vec![0u8; pb * n];
    let is_float = f.is_float();
    if is_float {
        let ch = (f.channels() + f.extra()) as usize;
        for i in 0..n * ch {
            let x = (r.next() % 10001) as f64 / 10000.0;
            if f.bytes() == 0 {
                v[i * 8..i * 8 + 8].copy_from_slice(&x.to_ne_bytes());
            } else {
                v[i * 4..i * 4 + 4].copy_from_slice(&(x as f32).to_ne_bytes());
            }
        }
    } else {
        for b in v.iter_mut() {
            *b = r.next() as u8;
        }
    }
    v
}

struct Case {
    kinds: Vec<usize>,
    in_fmt: PixelFormat,
    out_fmt: PixelFormat,
    intent: u32,
    flags: u32,
}

fn run_case(c: &Case, seed: u64) {
    let ctx = Context::new();
    let imgs: Vec<Vec<u8>> = c.kinds.iter().map(|k| build(*k)).collect();
    let rp: Vec<Profile> = imgs.iter().map(|b| Profile::open_mem(&ctx, b).unwrap()).collect();
    let rr: Vec<&Profile> = rp.iter().collect();
    let mut cp: Vec<H> = imgs.iter().map(|b| open_c(b)).collect();
    let r = Transform::new_multiprofile(&ctx, &rr, c.in_fmt, c.out_fmt, c.intent, c.flags);
    let ct = unsafe {
        cmsCreateMultiprofileTransformTHR(core::ptr::null_mut(), cp.as_mut_ptr(), cp.len() as u32, c.in_fmt.0, c.out_fmt.0, c.intent, c.flags)
    };
    let tag = format!("kinds={:?} in={:#x} out={:#x} intent={} flags={:#x}", c.kinds, c.in_fmt.0, c.out_fmt.0, c.intent, c.flags);
    assert_eq!(r.is_ok(), !ct.is_null(), "{tag}: success mismatch ({:?})", r.as_ref().err());
    if let Ok(t) = r {
        assert_eq!(t.input_format().0, unsafe { cmsGetTransformInputFormat(ct) }, "{tag}");
        assert_eq!(t.output_format().0, unsafe { cmsGetTransformOutputFormat(ct) }, "{tag}");
        let cl = unsafe { cmsGetTransformPipeline(ct) };
        match t.pipeline() {
            Some(l) => assert_eq!(l.stage_count(), unsafe { cmsPipelineStageCount(cl) }, "{tag}: stages"),
            None => assert!(cl.is_null()),
        }
        if c.flags & FLAGS_NULLTRANSFORM == 0 {
            let n = 37usize;
            let inp = input_for(c.in_fmt, n, seed);
            let mut ro = vec![0u8; pix_bytes(c.out_fmt) * n];
            let mut co = vec![0u8; ro.len()];
            t.apply(&inp, &mut ro, n as u32);
            unsafe { cmsDoTransform(ct, inp.as_ptr(), co.as_mut_ptr(), n as u32) };
            assert_eq!(ro, co, "{tag}: output bytes");
        }
    }
    if !ct.is_null() {
        unsafe { cmsDeleteTransform(ct) };
    }
    for h in cp {
        unsafe { cmsCloseProfile(h) };
    }
}

// Kinds: 0 srgb2, 1 srgb4, 2 gray, 3 lab2, 4 lab4, 5 xyz, 6 cmyk, 7 cmyk-b, 8 rgb-link.
// V4 perceptual/saturation forces BPC (STUB(bp-detect)), so v4 profiles use relative or absolute colorimetric.
#[test]
fn two_profile_matrix() {
    let cases: &[(usize, usize, PixelFormat, PixelFormat, u32)] = &[
        (0, 0, TYPE_RGB_8, TYPE_RGB_8, 0),
        (0, 0, TYPE_RGB_16, TYPE_RGB_16, 1),
        (1, 0, TYPE_RGB_16, TYPE_RGB_8, 1),
        (1, 1, TYPE_RGB_8, TYPE_RGB_16, 3),
        (0, 3, TYPE_RGB_16, TYPE_Lab_16, 1),
        (3, 0, TYPE_Lab_16, TYPE_RGB_8, 0),
        (4, 1, TYPE_Lab_16, TYPE_RGB_16, 1),
        (0, 5, TYPE_RGB_16, TYPE_XYZ_16, 1),
        (0, 6, TYPE_RGB_8, TYPE_CMYK_8, 1),
        (6, 0, TYPE_CMYK_16, TYPE_RGB_16, 0),
        (6, 7, TYPE_CMYK_8, TYPE_CMYK_8, 1),
        (2, 0, TYPE_GRAY_8, TYPE_RGB_8, 0),
        (0, 2, TYPE_RGB_8, TYPE_GRAY_8, 1),
        (2, 2, TYPE_GRAY_16, TYPE_GRAY_16, 0),
        (8, 0, TYPE_RGB_16, TYPE_RGB_8, 0),
        (0, 0, TYPE_RGB_FLT, TYPE_RGB_FLT, 1),
        (0, 0, TYPE_RGB_DBL, TYPE_RGB_8, 0),
        (0, 3, TYPE_RGB_FLT, TYPE_Lab_DBL, 1),
        (6, 0, TYPE_CMYK_FLT, TYPE_RGB_FLT, 0),
        (2, 0, TYPE_GRAY_FLT, TYPE_RGB_FLT, 0),
        // wrong formats / spaces
        (0, 0, TYPE_CMYK_8, TYPE_RGB_8, 0),
        (0, 0, TYPE_RGB_8, TYPE_GRAY_8, 0),
        (0, 6, TYPE_RGB_8, TYPE_RGB_8, 1),
        (0, 0, PixelFormat(0), PixelFormat(0), 0),
        (0, 0, PixelFormat(0), TYPE_RGB_8, 1),
    ];
    let flagsets = [
        0,
        FLAGS_NOCACHE,
        FLAGS_NOOPTIMIZE,
        FLAGS_NOCACHE | FLAGS_NOOPTIMIZE,
        FLAGS_NULLTRANSFORM,
        FLAGS_KEEP_SEQUENCE,
        FLAGS_COPY_ALPHA,
        FLAGS_HIGHRESPRECALC,
        FLAGS_LOWRESPRECALC,
        FLAGS_NONEGATIVES,
        FLAGS_GAMUTCHECK, // no gamut profile in the multiprofile API: cleared
    ];
    let mut seed = 1;
    for (a, b, fi, fo, intent) in cases {
        for fl in flagsets {
            seed += 1;
            run_case(&Case { kinds: vec![*a, *b], in_fmt: *fi, out_fmt: *fo, intent: *intent, flags: fl }, seed);
        }
    }
}

#[test]
fn multi_profile_chains() {
    let chains: &[(&[usize], PixelFormat, PixelFormat)] = &[
        (&[0, 0, 0], TYPE_RGB_16, TYPE_RGB_16),
        (&[0, 3, 0], TYPE_RGB_8, TYPE_RGB_8),
        (&[0, 6, 6, 0], TYPE_RGB_16, TYPE_RGB_16),
        (&[0, 7, 6, 1], TYPE_RGB_16, TYPE_RGB_8),
        (&[0, 4, 5, 0, 1], TYPE_RGB_16, TYPE_RGB_16),
        (&[6, 3, 7], TYPE_CMYK_8, TYPE_CMYK_16),
        (&[0], TYPE_RGB_8, TYPE_Lab_16),
        (&[3], TYPE_Lab_16, TYPE_RGB_8),
        (&[0], TYPE_RGB_8, TYPE_RGB_8),
    ];
    let mut seed = 100;
    for (k, fi, fo) in chains {
        for intent in [0u32, 1, 3] {
            for fl in [0, FLAGS_NOOPTIMIZE, FLAGS_KEEP_SEQUENCE | FLAGS_NOCACHE] {
                seed += 1;
                // intent 0 / 3 with v4 profiles hits STUB(bp-detect); the chains only hold v2 profiles for those.
                let has_v4 = k.iter().any(|x| is_v4(*x));
                let intent = if has_v4 && intent != 1 { 1 } else { intent };
                run_case(&Case { kinds: k.to_vec(), in_fmt: *fi, out_fmt: *fo, intent, flags: fl }, seed);
            }
        }
    }
}

#[test]
fn single_profile_via_new_matches_c() {
    let ctx = Context::new();
    let img = build(8);
    let rp = Profile::open_mem(&ctx, &img).unwrap();
    let cp = open_c(&img);
    let r = Transform::new(&ctx, &rp, TYPE_RGB_16, None, TYPE_RGB_8, 0, 0).unwrap();
    let ct = unsafe { cmsCreateTransformTHR(core::ptr::null_mut(), cp, TYPE_RGB_16.0, core::ptr::null_mut(), TYPE_RGB_8.0, 0, 0) };
    assert!(!ct.is_null());
    let inp = input_for(TYPE_RGB_16, 50, 5);
    let mut ro = vec![0u8; 150];
    let mut co = vec![0u8; 150];
    r.apply(&inp, &mut ro, 50);
    unsafe { cmsDoTransform(ct, inp.as_ptr(), co.as_mut_ptr(), 50) };
    assert_eq!(ro, co);
    unsafe { cmsDeleteTransform(ct) };
    unsafe { cmsCloseProfile(cp) };
}

#[test]
fn bad_profile_counts_and_arrays() {
    let ctx = Context::new();
    let img = build(0);
    let p = Profile::open_mem(&ctx, &img).unwrap();
    assert!(Transform::new_multiprofile(&ctx, &[], TYPE_RGB_8, TYPE_RGB_8, 0, 0).is_err());
    let many: Vec<&Profile> = (0..256).map(|_| &p).collect();
    assert!(Transform::new_multiprofile(&ctx, &many, TYPE_RGB_8, TYPE_RGB_8, 0, 0).is_err());
    // extended: gamut position out of range with GAMUTCHECK and a gamut profile (C: Range error)
    let ps = [&p, &p];
    let e = Transform::new_extended(&ctx, &ps, &[false; 2], &[1; 2], &[1.0; 2], Some(&p), 2, TYPE_RGB_8, TYPE_RGB_8, FLAGS_GAMUTCHECK);
    assert!(e.is_err());
    let e = Transform::new_extended(&ctx, &ps, &[false; 2], &[1; 2], &[1.0; 2], Some(&p), 0, TYPE_RGB_8, TYPE_RGB_8, FLAGS_GAMUTCHECK);
    assert!(e.is_err());
    // C
    let mut cp = [open_c(&img), open_c(&img)];
    let mut bpc = [0i32; 2];
    let mut it = [1u32; 2];
    let mut ad = [1.0f64; 2];
    for pos in [0u32, 2] {
        let ct = unsafe {
            cmsCreateExtendedTransform(core::ptr::null_mut(), 2, cp.as_mut_ptr(), bpc.as_mut_ptr(), it.as_mut_ptr(), ad.as_mut_ptr(), cp[0], pos, TYPE_RGB_8.0, TYPE_RGB_8.0, FLAGS_GAMUTCHECK)
        };
        assert!(ct.is_null());
    }
    for h in cp {
        unsafe { cmsCloseProfile(h) };
    }
}

#[test]
fn extended_with_per_profile_arrays_matches_c() {
    let ctx = Context::new();
    let imgs = [build(0), build(3), build(0)];
    let rp: Vec<Profile> = imgs.iter().map(|b| Profile::open_mem(&ctx, b).unwrap()).collect();
    let rr: Vec<&Profile> = rp.iter().collect();
    let mut cp: Vec<H> = imgs.iter().map(|b| open_c(b)).collect();
    let mut bpc = [0i32; 3];
    let mut it = [1u32, 1, 3];
    let mut ad = [1.0f64, 0.5, 0.25];
    let r = Transform::new_extended(&ctx, &rr, &[false; 3], &it, &ad, None, 0, TYPE_RGB_16, TYPE_RGB_16, 0).unwrap();
    let ct = unsafe {
        cmsCreateExtendedTransform(core::ptr::null_mut(), 3, cp.as_mut_ptr(), bpc.as_mut_ptr(), it.as_mut_ptr(), ad.as_mut_ptr(), core::ptr::null_mut(), 0, TYPE_RGB_16.0, TYPE_RGB_16.0, 0)
    };
    assert!(!ct.is_null());
    let inp = input_for(TYPE_RGB_16, 64, 9);
    let mut ro = vec![0u8; inp.len()];
    let mut co = vec![0u8; inp.len()];
    r.apply(&inp, &mut ro, 64);
    unsafe { cmsDoTransform(ct, inp.as_ptr(), co.as_mut_ptr(), 64) };
    assert_eq!(ro, co);
    unsafe { cmsDeleteTransform(ct) };
    for h in cp {
        unsafe { cmsCloseProfile(h) };
    }
}

#[test]
fn proofing_without_softproof_flags_is_plain_transform() {
    let ctx = Context::new();
    let imgs = [build(0), build(0), build(6)];
    let rp: Vec<Profile> = imgs.iter().map(|b| Profile::open_mem(&ctx, b).unwrap()).collect();
    let cp: Vec<H> = imgs.iter().map(|b| open_c(b)).collect();
    // input, output, proofing; the proofing intent is ignored in this fallback (as in C)
    let r = Transform::new_proofing(&ctx, &rp[0], TYPE_RGB_8, &rp[1], TYPE_RGB_8, &rp[2], 0, 3, 0).unwrap();
    let ct = unsafe {
        cmsCreateProofingTransformTHR(core::ptr::null_mut(), cp[0], TYPE_RGB_8.0, cp[1], TYPE_RGB_8.0, cp[2], 0, 3, 0)
    };
    assert!(!ct.is_null());
    let inp = input_for(TYPE_RGB_8, 64, 3);
    let mut ro = vec![0u8; inp.len()];
    let mut co = vec![0u8; inp.len()];
    r.apply(&inp, &mut ro, 64);
    unsafe { cmsDoTransform(ct, inp.as_ptr(), co.as_mut_ptr(), 64) };
    assert_eq!(ro, co);
    unsafe { cmsDeleteTransform(ct) };
    for h in cp {
        unsafe { cmsCloseProfile(h) };
    }
}

#[test]
fn softproofing_chain_matches_c() {
    let ctx = Context::new();
    let imgs = [build(0), build(0), build(6)];
    let rp: Vec<Profile> = imgs.iter().map(|b| Profile::open_mem(&ctx, b).unwrap()).collect();
    let cp: Vec<H> = imgs.iter().map(|b| open_c(b)).collect();
    for fl in [FLAGS_SOFTPROOFING, FLAGS_SOFTPROOFING | FLAGS_NOCACHE] {
        let r = Transform::new_proofing(&ctx, &rp[0], TYPE_RGB_8, &rp[1], TYPE_RGB_8, &rp[2], 1, 1, fl).unwrap();
        let ct = unsafe {
            cmsCreateProofingTransformTHR(core::ptr::null_mut(), cp[0], TYPE_RGB_8.0, cp[1], TYPE_RGB_8.0, cp[2], 1, 1, fl)
        };
        assert!(!ct.is_null());
        let inp = input_for(TYPE_RGB_8, 200, 4);
        let mut ro = vec![0u8; inp.len()];
        let mut co = vec![0u8; inp.len()];
        r.apply(&inp, &mut ro, 200);
        unsafe { cmsDoTransform(ct, inp.as_ptr(), co.as_mut_ptr(), 200) };
        assert_eq!(ro, co);
        unsafe { cmsDeleteTransform(ct) };
    }
    for h in cp {
        unsafe { cmsCloseProfile(h) };
    }
}
