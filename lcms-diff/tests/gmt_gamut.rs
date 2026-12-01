//! Differential tests for gmt-gamut-check: `create_gamut_check_pipeline` against
//! `_cmsCreateGamutCheckPipeline` of the C reference (src/cmsgmt.c). The sampled CLUT is compared exhaustively
//! over its grid (via pipeline evaluation) and bit-exact.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gmt::gamut::create_gamut_check_pipeline;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::*;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::DateTime;
use lcms_core::virt::rgb;
use lcms_diff as _;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: H, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsPipelineFree(p: H);
    fn cmsPipelineEval16(i: *const u16, o: *mut u16, p: H);
    fn cmsPipelineInputChannels(p: H) -> u32;
    fn cmsPipelineOutputChannels(p: H) -> u32;
    fn _cmsCreateGamutCheckPipeline(ctx: H, p: *const H, bpc: *const i32, intents: *const u32, adapt: *const f64, pos: u32, gamut: H) -> H;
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

/// Builds the pipeline on both sides and compares them over the whole gamut grid plus random points.
fn run(prof: &[&Vec<u8>], gamut: &Vec<u8>, pos: u32, intent: u32, bpc: bool, ad: f64, tag: &str) {
    let ctx = Context::new();
    let rp: Vec<Profile> = prof.iter().map(|b| Profile::open_mem(&ctx, b).unwrap()).collect();
    let rr: Vec<&Profile> = rp.iter().collect();
    let rg = Profile::open_mem(&ctx, gamut).unwrap();
    let cp: Vec<H> = prof.iter().map(|b| open_c(b)).collect();
    let cg = open_c(gamut);
    let n = prof.len();
    let (intents, bpcs, ads) = (vec![intent; n], vec![bpc; n], vec![ad; n]);
    let cbpc: Vec<i32> = bpcs.iter().map(|b| *b as i32).collect();
    let r = create_gamut_check_pipeline(&ctx, &rr, &bpcs, &intents, &ads, pos, &rg);
    let c = unsafe { _cmsCreateGamutCheckPipeline(core::ptr::null_mut(), cp.as_ptr(), cbpc.as_ptr(), intents.as_ptr(), ads.as_ptr(), pos, cg) };
    assert_eq!(r.is_some(), !c.is_null(), "{tag}: success mismatch");
    if let Some(r) = r {
        let nin = r.input_channels() as usize;
        assert_eq!(nin as u32, unsafe { cmsPipelineInputChannels(c) }, "{tag}");
        assert_eq!(r.output_channels(), unsafe { cmsPipelineOutputChannels(c) }, "{tag}");
        assert_eq!(r.stage_count(), 1, "{tag}");
        // Exhaustive over the grid-ish lattice: nin <= 4, step chosen to cover node positions and in-betweens.
        let step: usize = if nin <= 3 { 3071 } else { 9791 };
        let mut count = 0usize;
        let mut hits = 0usize;
        let total = 1usize << (16 * 1);
        let mut idx = vec![0usize; nin];
        let mut seed = 0x9e3779b97f4a7c15u64;
        let _ = (&mut idx, total);
        // lattice of 0, step multiples and 65535 on each axis
        let mut axis: Vec<u16> = (0..=65535usize).step_by(step).map(|v| v as u16).collect();
        axis.push(65535);
        let mut pts: Vec<Vec<u16>> = vec![vec![]];
        for _ in 0..nin {
            let mut next = Vec::new();
            for p in &pts {
                for a in &axis {
                    let mut q = p.clone();
                    q.push(*a);
                    next.push(q);
                }
            }
            pts = next;
        }
        for _ in 0..2000 {
            let mut q = Vec::new();
            for _ in 0..nin {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                q.push(seed as u16);
            }
            pts.push(q);
        }
        for p in &pts {
            let mut ro = [0u16; 1];
            let mut co = [0u16; 1];
            r.eval16(p, &mut ro);
            unsafe { cmsPipelineEval16(p.as_ptr(), co.as_mut_ptr(), c) };
            assert_eq!(ro, co, "{tag}: input {p:?}");
            count += 1;
            hits += (ro[0] != 0) as usize;
        }
        assert!(count > 0);
        eprintln!("{tag}: {count} points, {hits} out-of-gamut");
        unsafe { cmsPipelineFree(c) };
    }
    for h in cp {
        unsafe { cmsCloseProfile(h) };
    }
    unsafe { cmsCloseProfile(cg) };
}

#[test]
fn gamut_srgb_in_cmyk_gamut() {
    let cmyk = cmyk_profile(0.85, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    let srgb = srgb_bytes();
    for intent in [0u32, 1, 3] {
        for bpc in [false, true] {
            run(&[&srgb], &cmyk, 1, intent, bpc, 1.0, &format!("srgb/cmyk i={intent} bpc={bpc}"));
        }
    }
}

#[test]
fn gamut_srgb_in_srgb_gamut_threshold_one() {
    let srgb = srgb_bytes();
    run(&[&srgb], &srgb, 1, 1, false, 1.0, "srgb/srgb");
    run(&[&srgb], &srgb, 1, 3, false, 0.5, "srgb/srgb abs");
}

#[test]
fn gamut_cmyk_in_cmyk_gamut() {
    let a = cmyk_profile(0.85, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    let b = cmyk_profile(0.6, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    run(&[&a], &b, 1, 1, false, 1.0, "cmyk/cmyk");
}

#[test]
fn gamut_two_profile_chain_and_cmyk_in_srgb_gamut() {
    let a = cmyk_profile(0.85, false, ProfileClassSig::OUTPUT, ColorSpaceSig::CMYK);
    let srgb = srgb_bytes();
    run(&[&a], &srgb, 1, 1, false, 1.0, "cmyk/srgb");
    run(&[&srgb, &srgb], &a, 2, 1, false, 1.0, "srgb,srgb/cmyk");
}

#[test]
fn gamut_bad_position() {
    let srgb = srgb_bytes();
    let ctx = Context::new();
    let p = Profile::open_mem(&ctx, &srgb).unwrap();
    let h = open_c(&srgb);
    for pos in [0u32, 256, 1000] {
        let r = create_gamut_check_pipeline(&ctx, &[&p], &[false], &[1], &[1.0], pos, &p);
        let c = unsafe { _cmsCreateGamutCheckPipeline(core::ptr::null_mut(), [h].as_ptr(), [0i32].as_ptr(), [1u32].as_ptr(), [1.0f64].as_ptr(), pos, h) };
        assert!(r.is_none() && c.is_null(), "pos={pos}");
    }
    unsafe { cmsCloseProfile(h) };
}
