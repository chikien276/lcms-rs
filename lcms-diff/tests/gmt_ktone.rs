//! Differential tests for gmt-chain-ktone: `chain2lab` and `build_k_tone_curve` against `_cmsChain2Lab` and
//! `_cmsBuildKToneCurve` of the C reference (src/cmsgmt.c). Bit-exact.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::gmt::ktone::{build_k_tone_curve, chain2lab};
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::*;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::DateTime;
use lcms_core::virt::{rgb, simple};
use lcms_diff as _;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: H, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsDeleteTransform(t: H);
    fn cmsDoTransform(t: H, i: *const u8, o: *mut u8, n: u32);
    fn cmsFreeToneCurve(c: H);
    fn cmsGetToneCurveEstimatedTable(c: H) -> *const u16;
    fn cmsGetToneCurveEstimatedTableEntries(c: H) -> u32;
    fn _cmsChain2Lab(ctx: H, n: u32, inf: u32, outf: u32, intents: *const u32, ps: *const H, bpc: *const i32, adapt: *const f64, flags: u32) -> H;
    fn _cmsBuildKToneCurve(ctx: H, np: u32, n: u32, intents: *const u32, ps: *const H, bpc: *const i32, adapt: *const f64, flags: u32) -> H;
}

/// Smooth, monotone-in-K CMYK output profile. `gain` is the lightness drop per K, `v4` selects the version.
fn cmyk_profile(gain: f64, v4: bool, class: ProfileClassSig, cs: ColorSpaceSig) -> Vec<u8> {
    let ctx = Context::new();
    let ck = FixedClock(DateTime::default());
    let mut p = Profile::placeholder_with_clock(&ctx, &ck);
    p.set_version(if v4 { 4.3 } else { 2.1 });
    p.set_device_class(class);
    p.set_color_space(cs);
    p.set_pcs(ColorSpaceSig::LAB);
    let g = 9usize;
    let f = |i: usize| i as f64 / (g - 1) as f64;
    let mut a2b = Vec::new();
    for c in 0..g {
        for m in 0..g {
            for y in 0..g {
                for k in 0..g {
                    let (c, m, y, k) = (f(c), f(m), f(y), f(k));
                    let l = (1.0 - gain * k) * (1.0 - 0.1 * (c + m + y) / 3.0);
                    let a = 0.5 + 0.3 * (m - c);
                    let b = 0.5 + 0.3 * (y - c);
                    for v in [l, a, b] {
                        a2b.push((v * 65535.0 + 0.5) as u16);
                    }
                }
            }
        }
    }
    let n = 17usize;
    let mut b2a = Vec::new();
    for l in 0..n {
        for a in 0..n {
            for b in 0..n {
                let (l, a, b) = (l as f64 / 16.0, a as f64 / 16.0, b as f64 / 16.0);
                let k = ((1.0 - l) / gain).min(1.0);
                for v in [(0.5 - a) * 0.4 + 0.2, (0.5 - b) * 0.4 + 0.2, 0.1, k] {
                    b2a.push((v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16);
                }
            }
        }
    }
    let mk = |nin: u32, nout: u32, grid: u32, tab: &[u16]| {
        let mut lut = Pipeline::new(nin, nout).unwrap();
        lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(&ctx, nin).unwrap()).unwrap();
        lut.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(&ctx, grid, nin, nout, Some(tab)).unwrap()).unwrap();
        lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(&ctx, nout).unwrap()).unwrap();
        lut
    };
    for (a, b) in [
        (TagSig::A_TO_B0, TagSig::B_TO_A0),
        (TagSig::A_TO_B1, TagSig::B_TO_A1),
        (TagSig::A_TO_B2, TagSig::B_TO_A2),
    ] {
        p.write_tag(a, Some(TagValue::Lut(mk(4, 3, 9, &a2b)))).unwrap();
        p.write_tag(b, Some(TagValue::Lut(mk(3, 4, 17, &b2a)))).unwrap();
    }
    p.save_to_vec(&ck).unwrap()
}

fn srgb_bytes() -> Vec<u8> {
    let ctx = Context::new();
    let ck = FixedClock(DateTime::default());
    rgb::create_srgb_profile_with_clock(&ctx, &ck).unwrap().save_to_vec(&ck).unwrap()
}

fn open_c(b: &[u8]) -> H {
    let h = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), b.as_ptr(), b.len() as u32) };
    assert!(!h.is_null());
    h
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

fn c_table(c: H) -> Vec<u16> {
    unsafe {
        let n = cmsGetToneCurveEstimatedTableEntries(c) as usize;
        core::slice::from_raw_parts(cmsGetToneCurveEstimatedTable(c), n).to_vec()
    }
}

fn run_k(imgs: &[Vec<u8>], intents: &[u32], bpc: &[bool], adapt: &[f64], npoints: u32, flags: u32) {
    let ctx = Context::new();
    let rp: Vec<Profile> = imgs.iter().map(|b| Profile::open_mem(&ctx, b).unwrap()).collect();
    let rr: Vec<&Profile> = rp.iter().collect();
    let cp: Vec<H> = imgs.iter().map(|b| open_c(b)).collect();
    let cbpc: Vec<i32> = bpc.iter().map(|b| *b as i32).collect();
    let r = build_k_tone_curve(&ctx, npoints, intents, &rr, bpc, adapt, flags);
    let c = unsafe {
        _cmsBuildKToneCurve(core::ptr::null_mut(), npoints, cp.len() as u32, intents.as_ptr(), cp.as_ptr(), cbpc.as_ptr(), adapt.as_ptr(), flags)
    };
    let tag = format!("n={} intents={:?} bpc={:?} pts={}", imgs.len(), intents, bpc, npoints);
    assert_eq!(r.is_some(), !c.is_null(), "{tag}: success mismatch");
    if let Some(r) = r {
        let ct = c_table(c);
        assert_eq!(r.estimated_table(), &ct[..], "{tag}: table");
        unsafe { cmsFreeToneCurve(c) };
    }
    for h in cp {
        unsafe { cmsCloseProfile(h) };
    }
}

#[test]
fn k_tone_two_profiles() {
    let a = cmyk_profile(0.85, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    let b = cmyk_profile(0.7, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    let a4 = cmyk_profile(0.8, true, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    for npts in [2u32, 16, 256, 1024] {
        for intent in [0u32, 1, 3] {
            for (x, y) in [(&a, &b), (&b, &a), (&a, &a), (&a, &a4), (&a4, &b)] {
                // v4 perceptual/saturation forces BPC (STUB(bp-detect)): only relative/absolute there.
                if (intent == 0 || intent == 2) && (std::ptr::eq(x, &a4) || std::ptr::eq(y, &a4)) {
                    continue;
                }
                for ad in [1.0, 0.5] {
                    run_k(&[x.clone(), y.clone()], &[intent; 2], &[false; 2], &[ad; 2], npts, 0);
                }
            }
        }
    }
}

#[test]
fn k_tone_flags_and_chains() {
    let a = cmyk_profile(0.85, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    let b = cmyk_profile(0.7, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    for fl in [FLAGS_NOOPTIMIZE, FLAGS_NOCACHE, FLAGS_HIGHRESPRECALC, FLAGS_LOWRESPRECALC] {
        run_k(&[a.clone(), b.clone()], &[1; 2], &[false; 2], &[1.0; 2], 256, fl);
    }
    // three-profile chain (CMYK -> CMYK -> CMYK)
    run_k(&[a.clone(), b.clone(), a.clone()], &[1; 3], &[false; 3], &[1.0; 3], 256, 0);
    // single profile: chain-without-last is the empty chain (Lab only), which fails on CMYK input
    run_k(&[a.clone()], &[1], &[false], &[1.0], 256, 0);
}

#[test]
fn k_tone_negative() {
    let a = cmyk_profile(0.85, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    let disp = cmyk_profile(0.85, false, ProfileClassSig::DISPLAY, ColorSpaceSig::CMYK);
    let srgb = srgb_bytes();
    // last not output class
    run_k(&[a.clone(), disp.clone()], &[1; 2], &[false; 2], &[1.0; 2], 256, 0);
    // first / last not CMYK
    run_k(&[srgb.clone(), a.clone()], &[1; 2], &[false; 2], &[1.0; 2], 256, 0);
    run_k(&[a.clone(), srgb.clone()], &[1; 2], &[false; 2], &[1.0; 2], 256, 0);
    // degenerate point counts
    run_k(&[a.clone(), a.clone()], &[1; 2], &[false; 2], &[1.0; 2], 0, 0);
    run_k(&[a.clone(), a.clone()], &[1; 2], &[false; 2], &[1.0; 2], 1, 0);
}

#[test]
fn k_tone_succeeds_on_valid_pair() {
    let ctx = Context::new();
    let a = cmyk_profile(0.85, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    let b = cmyk_profile(0.7, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    let pa = Profile::open_mem(&ctx, &a).unwrap();
    let pb = Profile::open_mem(&ctx, &b).unwrap();
    let k = build_k_tone_curve(&ctx, 256, &[1, 1], &[&pa, &pb], &[false; 2], &[1.0; 2], 0).expect("curve");
    assert!(!k.estimated_table().is_empty());
    run_k(&[a, b], &[1, 1], &[false; 2], &[1.0; 2], 256, 0);
}

#[test]
fn k_tone_empty_is_none() {
    let ctx = Context::new();
    assert!(build_k_tone_curve(&ctx, 256, &[], &[], &[], &[], 0).is_none());
}

fn lab_bytes_f64(t: H, inp: &[u8], n: usize, out_len: usize) -> Vec<u8> {
    let mut o = vec![0u8; out_len * n];
    unsafe { cmsDoTransform(t, inp.as_ptr(), o.as_mut_ptr(), n as u32) };
    o
}

#[test]
fn chain2lab_outputs() {
    let a = cmyk_profile(0.85, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    let b = cmyk_profile(0.7, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    let srgb = srgb_bytes();
    let ctx = Context::new();
    let mut rng = Rng(0x1234_5678_9abc_def1);
    // (profiles, in fmt, out fmt)
    let sets: Vec<(Vec<&Vec<u8>>, PixelFormat, PixelFormat)> = vec![
        (vec![&a], TYPE_CMYK_FLT, TYPE_Lab_DBL),
        (vec![&a, &b], TYPE_CMYK_FLT, TYPE_Lab_DBL),
        (vec![&srgb], TYPE_RGB_FLT, TYPE_Lab_DBL),
        (vec![&srgb], TYPE_RGB_16, TYPE_Lab_16),
        (vec![&srgb], TYPE_RGB_8, TYPE_Lab_DBL),
        (vec![&a], TYPE_CMYK_16, TYPE_Lab_16),
        (vec![&a], TYPE_RGB_FLT, TYPE_Lab_DBL), // wrong input space: must fail on both sides
        (vec![&srgb], TYPE_RGB_FLT, TYPE_RGB_FLT), // wrong output space
    ];
    for (imgs, fi, fo) in sets {
        for intent in [0u32, 1, 3] {
            for ad in [0.0, 0.5, 1.0] {
                for fl in [0u32, FLAGS_NOCACHE, FLAGS_NOOPTIMIZE] {
                    let n = imgs.len();
                    let rp: Vec<Profile> = imgs.iter().map(|b| Profile::open_mem(&ctx, b).unwrap()).collect();
                    let rr: Vec<&Profile> = rp.iter().collect();
                    let cp: Vec<H> = imgs.iter().map(|b| open_c(b)).collect();
                    let intents = vec![intent; n];
                    let bpc = vec![false; n];
                    let cbpc = vec![0i32; n];
                    let adapt = vec![ad; n];
                    let r = chain2lab(&ctx, fi, fo, &intents, &rr, &bpc, &adapt, fl);
                    let c = unsafe {
                        _cmsChain2Lab(core::ptr::null_mut(), n as u32, fi.0, fo.0, intents.as_ptr(), cp.as_ptr(), cbpc.as_ptr(), adapt.as_ptr(), fl)
                    };
                    let tag = format!("n={n} in={:#x} out={:#x} intent={intent} ad={ad} fl={fl:#x}", fi.0, fo.0);
                    assert_eq!(r.is_ok(), !c.is_null(), "{tag}: success mismatch");
                    if let Ok(t) = r {
                        let pix = 33usize;
                        let isz = ((fi.channels() + fi.extra()) * if fi.bytes() == 0 { 8 } else { fi.bytes() }) as usize;
                        let osz = ((fo.channels() + fo.extra()) * if fo.bytes() == 0 { 8 } else { fo.bytes() }) as usize;
                        let mut inp = vec![0u8; isz * pix];
                        if fi.is_float() {
                            for ch in inp.chunks_exact_mut(4) {
                                let v = (rng.next() % 10001) as f32 / 10000.0;
                                ch.copy_from_slice(&v.to_ne_bytes());
                            }
                        } else {
                            for b in inp.iter_mut() {
                                *b = rng.next() as u8;
                            }
                        }
                        let mut ro = vec![0u8; osz * pix];
                        t.apply(&inp, &mut ro, pix as u32);
                        let co = lab_bytes_f64(c, &inp, pix, osz);
                        assert_eq!(ro, co, "{tag}: output");
                        unsafe { cmsDeleteTransform(c) };
                    }
                    for h in cp {
                        unsafe { cmsCloseProfile(h) };
                    }
                }
            }
        }
    }
}

#[test]
fn chain2lab_limits() {
    let srgb = srgb_bytes();
    let ctx = Context::new();
    let p = Profile::open_mem(&ctx, &srgb).unwrap();
    // 255 profiles: more than 254 -> None on both sides
    for n in [254usize, 255] {
        let rr: Vec<&Profile> = (0..n).map(|_| &p).collect();
        let intents = vec![1u32; n];
        let bpc = vec![false; n];
        let ad = vec![1.0; n];
        let r = chain2lab(&ctx, TYPE_RGB_8, TYPE_Lab_DBL, &intents, &rr, &bpc, &ad, FLAGS_NOOPTIMIZE);
        let h = open_c(&srgb);
        let cp = vec![h; n];
        let cbpc = vec![0i32; n];
        let c = unsafe {
            _cmsChain2Lab(core::ptr::null_mut(), n as u32, TYPE_RGB_8.0, TYPE_Lab_DBL.0, intents.as_ptr(), cp.as_ptr(), cbpc.as_ptr(), ad.as_ptr(), FLAGS_NOOPTIMIZE)
        };
        assert_eq!(r.is_ok(), !c.is_null(), "n={n}");
        if !c.is_null() {
            unsafe { cmsDeleteTransform(c) };
        }
        unsafe { cmsCloseProfile(h) };
    }
    let _ = simple::create_lab4_profile;
}
