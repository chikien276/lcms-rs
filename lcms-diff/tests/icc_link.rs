//! Differential tests for the icc-link unit (`lcms_core::intents::link`) against `_cmsLinkProfiles` /
//! `_cmsDefaultICCintents` of the C reference (src/cmscnvrt.c).
//!
//! Profiles are built on the Rust side (virtual profiles plus a random-LUT CMYK output profile), saved, and
//! opened by both libraries. Chains are compared by NULL-ness, stage types/channels and 16 bit / float
//! evaluation. Black point compensation is exercised with BPC off only: `bp-detect` is not ported yet, and V4
//! perceptual/saturation (forced BPC) is avoided; see the ignored BPC test.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::intents::link::{default_icc_intents, link_profiles};
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig, FLAGS_NONEGATIVES};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::DateTime;
use lcms_core::virt::{rgb, simple};
use lcms_diff as _;
use proptest::prelude::*;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsPipelineFree(p: H);
    fn cmsPipelineStageCount(p: H) -> u32;
    fn cmsPipelineGetPtrToFirstStage(p: H) -> H;
    fn cmsPipelineInputChannels(p: H) -> u32;
    fn cmsPipelineOutputChannels(p: H) -> u32;
    fn cmsStageNext(s: H) -> H;
    fn cmsStageType(s: H) -> u32;
    fn cmsStageInputChannels(s: H) -> u32;
    fn cmsStageOutputChannels(s: H) -> u32;
    fn cmsPipelineEval16(i: *const u16, o: *mut u16, p: H);
    fn cmsPipelineEvalFloat(i: *const f32, o: *mut f32, p: H);
    fn _cmsLinkProfiles(ctx: H, n: u32, intents: *mut u32, profiles: *mut H, bpc: *mut i32, adapt: *mut f64, flags: u32) -> H;
    fn _cmsDefaultICCintents(ctx: H, n: u32, intents: *mut u32, profiles: *mut H, bpc: *mut i32, adapt: *mut f64, flags: u32) -> H;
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

fn compare(name: &str, r: Result<Pipeline, lcms_core::error::Error>, c: H, seed: u64) -> Result<(), TestCaseError> {
    if c.is_null() {
        prop_assert!(r.is_err(), "{name}: C NULL but Rust built a pipeline");
        return Ok(());
    }
    prop_assert!(r.is_ok(), "{name}: Rust {:?} but C built a pipeline", r.as_ref().err());
    let r = r.unwrap();
    unsafe {
        prop_assert_eq!(r.stage_count(), cmsPipelineStageCount(c), "{}: stage count", name);
        prop_assert_eq!(r.input_channels(), cmsPipelineInputChannels(c));
        prop_assert_eq!(r.output_channels(), cmsPipelineOutputChannels(c));
        let mut s = cmsPipelineGetPtrToFirstStage(c);
        for st in r.stages() {
            prop_assert!(!s.is_null());
            prop_assert_eq!(st.stage_type().0, cmsStageType(s), "{}: stage type", name);
            prop_assert_eq!(st.input_channels(), cmsStageInputChannels(s));
            prop_assert_eq!(st.output_channels(), cmsStageOutputChannels(s));
            s = cmsStageNext(s);
        }
        prop_assert!(s.is_null());

        let nin = r.input_channels() as usize;
        let nout = r.output_channels() as usize;
        let mut rng = Rng(seed | 1);
        for k in 0..120u32 {
            let mut inp = [0u16; 16];
            let mut fi = [0f32; 16];
            for i in 0..nin {
                inp[i] = match k {
                    0 => 0,
                    1 => 0xFFFF,
                    _ => rng.next() as u16,
                };
                fi[i] = (rng.next() % 12000) as f32 / 10000.0 - 0.1;
            }
            let mut ro = [0u16; 16];
            let mut co = [0u16; 16];
            r.eval16(&inp[..nin], &mut ro[..nout]);
            cmsPipelineEval16(inp.as_ptr(), co.as_mut_ptr(), c);
            lcms_diff::cmp::bits_eq(&ro[..nout], &co[..nout])
                .map_err(|e| TestCaseError::fail(format!("{name} eval16 {:?}: {e}", &inp[..nin])))?;
            let mut rf = [0f32; 16];
            let mut cf = [0f32; 16];
            r.eval_f32(&fi[..nin], &mut rf[..nout]);
            cmsPipelineEvalFloat(fi.as_ptr(), cf.as_mut_ptr(), c);
            lcms_diff::cmp::bits_eq(&rf[..nout], &cf[..nout])
                .map_err(|e| TestCaseError::fail(format!("{name} evalf {:?}: {e}", &fi[..nin])))?;
        }
        cmsPipelineFree(c);
    }
    Ok(())
}

/// Runs one chain through both linkers (public `_cmsLinkProfiles` and `_cmsDefaultICCintents`).
fn run_chain(kinds: &[usize], intents: &[u32], bpc: &[bool], adapt: &[f64], flags: u32, seed: u64) -> Result<(), TestCaseError> {
    let ctx = Context::new();
    let bytes: Vec<Vec<u8>> = kinds.iter().map(|&k| build(k)).collect();
    let rp: Vec<Profile> = bytes.iter().map(|b| Profile::open_mem(&ctx, b).unwrap()).collect();
    let rr: Vec<&Profile> = rp.iter().collect();
    let mut ch: Vec<H> = bytes
        .iter()
        .map(|b| unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), b.as_ptr(), b.len() as u32) })
        .collect();
    let name = kinds.iter().map(|&k| NAMES[k]).collect::<Vec<_>>().join(">");
    let name = format!("{name} {intents:?} bpc={bpc:?} ad={adapt:?} fl={flags:#x}");
    let n = kinds.len() as u32;
    let mut ci = intents.to_vec();
    let mut cb: Vec<i32> = bpc.iter().map(|&b| b as i32).collect();
    let mut ca = adapt.to_vec();
    unsafe {
        let c = _cmsLinkProfiles(core::ptr::null_mut(), n, ci.as_mut_ptr(), ch.as_mut_ptr(), cb.as_mut_ptr(), ca.as_mut_ptr(), flags);
        compare(&format!("link {name}"), link_profiles(&ctx, intents, &rr, bpc, adapt, flags), c, seed)?;
        let c = _cmsDefaultICCintents(core::ptr::null_mut(), n, ci.as_mut_ptr(), ch.as_mut_ptr(), cb.as_mut_ptr(), ca.as_mut_ptr(), flags);
        compare(&format!("default {name}"), default_icc_intents(&ctx, intents, &rr, bpc, adapt, flags), c, seed)?;
        for h in ch {
            cmsCloseProfile(h);
        }
    }
    Ok(())
}

fn chain_strat() -> impl Strategy<Value = (Vec<usize>, Vec<u32>, Vec<f64>, u32, u64)> {
    (1usize..5).prop_flat_map(|n| {
        (
            proptest::collection::vec(0..KINDS, n),
            proptest::collection::vec(0u32..4, n),
            proptest::collection::vec(prop_oneof![Just(1.0f64), Just(0.0), Just(0.5), Just(0.7)], n),
            prop_oneof![Just(0u32), Just(FLAGS_NONEGATIVES)],
            any::<u64>(),
        )
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]
    #[test]
    fn chains_match_c((kinds, mut intents, adapt, flags, seed) in chain_strat()) {
        // Avoid forced BPC (V4 perceptual/saturation) until bp-detect is ported.
        for i in 0..kinds.len() {
            if is_v4(kinds[i]) && (intents[i] == 0 || intents[i] == 2) {
                intents[i] = 1;
            }
        }
        let bpc = vec![false; kinds.len()];
        run_chain(&kinds, &intents, &bpc, &adapt, flags, seed)?;
    }
}

#[test]
fn classic_chains_all_intents() {
    for intent in 0..4u32 {
        for &(a, b) in &[(0usize, 0usize), (0, 2), (2, 0), (0, 6), (6, 0), (6, 7), (0, 3), (3, 0), (0, 5), (5, 0), (0, 4)] {
            let ints = [if is_v4(a) || is_v4(b) { 1 } else { intent }; 2];
            run_chain(&[a, b], &ints, &[false; 2], &[1.0; 2], 0, 5).unwrap();
        }
    }
    // sanity: the plain chains really link (a both-sides failure would pass `compare`)
    let ctx = Context::new();
    let (b0, b6) = (build(0), build(6));
    let (p0, p6) = (Profile::open_mem(&ctx, &b0).unwrap(), Profile::open_mem(&ctx, &b6).unwrap());
    assert_eq!(link_profiles(&ctx, &[1, 1], &[&p0, &p6], &[false; 2], &[1.0; 2], 0).unwrap().output_channels(), 4);
    assert_eq!(link_profiles(&ctx, &[1, 1], &[&p6, &p0], &[false; 2], &[1.0; 2], 0).unwrap().output_channels(), 3);
    // abstract in the middle, devicelink at both ends
    run_chain(&[0, 3, 0], &[1; 3], &[false; 3], &[1.0; 3], 0, 1).unwrap();
    run_chain(&[8, 0], &[1; 2], &[false; 2], &[1.0; 2], 0, 1).unwrap();
    run_chain(&[0, 8], &[1; 2], &[false; 2], &[1.0; 2], 0, 1).unwrap();
}

#[test]
fn error_paths() {
    // colour space mismatch (gray into an RGB-in chain after Lab output is fine; RGB>CMYK-in is not)
    run_chain(&[0, 0, 6], &[1; 3], &[false; 3], &[1.0; 3], 0, 1).unwrap();
    run_chain(&[6, 2, 6], &[1; 3], &[false; 3], &[1.0; 3], 0, 1).unwrap();
    // unsupported intent 4 (not in the default table): Rust and C both fail
    let ctx = Context::new();
    let bytes = build(0);
    let p = Profile::open_mem(&ctx, &bytes).unwrap();
    assert!(link_profiles(&ctx, &[4], &[&p], &[false], &[1.0], 0).is_err());
    assert!(link_profiles(&ctx, &[], &[], &[], &[], 0).is_err());
    let many: Vec<&Profile> = (0..256).map(|_| &p).collect();
    assert!(link_profiles(&ctx, &vec![1; 256], &many, &vec![false; 256], &vec![1.0; 256], 0).is_err());
    unsafe {
        let mut h = cmsOpenProfileFromMemTHR(core::ptr::null_mut(), bytes.as_ptr(), bytes.len() as u32);
        let (mut i, mut b, mut a) = (4u32, 0i32, 1.0f64);
        assert!(_cmsLinkProfiles(core::ptr::null_mut(), 1, &mut i, &mut h, &mut b, &mut a, 0).is_null());
        assert!(_cmsLinkProfiles(core::ptr::null_mut(), 0, &mut i, &mut h, &mut b, &mut a, 0).is_null());
        cmsCloseProfile(h);
    }
}

#[test]
#[ignore = "STUB(bp-detect): BPC needs cmsDetectBlackPoint"]
fn bpc_chains() {
    for &(a, b) in &[(0usize, 0usize), (0, 6), (6, 0), (1, 1), (4, 1)] {
        for intent in [0u32, 1, 2] {
            run_chain(&[a, b], &[intent; 2], &[true; 2], &[1.0; 2], 0, 3).unwrap();
        }
    }
}
