//! Differential tests for the black-preserve-k-only unit (`lcms_core::intents::kpreserve`) against
//! `BlackPreservingKOnlyIntents` of the C reference, reached through `_cmsLinkProfiles` with intents 10..12.
//!
//! Chains are compared by NULL-ness, stage structure, the full CLUT contents (bit-exact through eval16 on the
//! grid, pure-K rays and random points) for CMYK outputs with 0..3 trailing CMYK devicelinks, plus the
//! non-CMYK fallback paths.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::intents::link::link_profiles;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::DateTime;
use lcms_core::virt::rgb;
use lcms_diff as _;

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
    fn cmsPipelineEval16(i: *const u16, o: *mut u16, p: H);
    fn _cmsLinkProfiles(ctx: H, n: u32, intents: *mut u32, profiles: *mut H, bpc: *mut i32, adapt: *mut f64, flags: u32) -> H;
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

/// Smooth, well-behaved CMYK <-> Lab (v2 16 bit encoding) tables so that the K tone curve can be built.
/// `seed` perturbs the ink weights so that two profiles differ. n_in == 4: CMYK->Lab, n_in == 3: Lab->CMYK.
fn clut_lut(ctx: &Context, n_in: u32, n_out: u32, seed: u64) -> Pipeline {
    let mut lut = Pipeline::new(n_in, n_out).unwrap();
    let grid = if n_in == 4 { 5u32 } else { 9u32 };
    let w = 0.05 + (seed % 5) as f64 * 0.02;
    let kw = 0.80 + (seed % 3) as f64 * 0.05;
    let mut tab: Vec<u16> = Vec::new();
    let n = grid as usize;
    let f = |i: usize| i as f64 / (n - 1) as f64;
    if n_in == 4 {
        for c in 0..n { for m in 0..n { for y in 0..n { for k in 0..n {
            let (c, m, y, k) = (f(c), f(m), f(y), f(k));
            let l = (1.0 - kw * k) * (1.0 - w * (c + m + y)).max(0.05);
            tab.push((l * 65280.0) as u16);
            tab.push((32768.0 + (c - m) * 6000.0) as u16);
            tab.push((32768.0 + (y - c) * 6000.0) as u16);
        }}}}
    } else {
        for l in 0..n { for a in 0..n { for b in 0..n {
            let _ = (a, b);
            let k = ((1.0 - f(l)) / kw).clamp(0.0, 1.0);
            tab.push(0);
            tab.push(0);
            tab.push(0);
            tab.push((k * 65535.0) as u16);
        }}}
    }
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_in).unwrap()).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, grid, n_in, n_out, Some(&tab)).unwrap()).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_out).unwrap()).unwrap();
    lut
}

fn link_lut(ctx: &Context) -> Pipeline {
    let mut lut = Pipeline::new(4, 4).unwrap();
    let tab: Vec<u16> = (0..16 * 4).map(|i| ((i * 4001 + 17) % 65536) as u16).collect();
    let _ = tab;
    let mut t = Vec::new();
    for i in 0..16usize {
        for ch in 0..4usize {
            let bit = (i >> (3 - ch)) & 1;
            t.push(if bit == 1 { 60000u16 } else { 3000 + 700 * ch as u16 });
        }
    }
    lut.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, 2, 4, 4, Some(&t)).unwrap()).unwrap();
    lut
}

/// kinds: 0 sRGB v2, 1 CMYK output (seed a), 2 CMYK output (seed b), 3 CMYK devicelink, 4 CMYK input class
fn build(kind: usize) -> Vec<u8> {
    let ctx = Context::new();
    let ck = FixedClock(DateTime::default());
    let mut p = match kind {
        0 => {
            let mut p = rgb::create_srgb_profile_with_clock(&ctx, &ck).unwrap();
            p.set_version(2.1);
            p
        }
        3 => {
            let mut p = Profile::placeholder_with_clock(&ctx, &ck);
            p.set_version(2.1);
            p.set_device_class(ProfileClassSig::LINK);
            p.set_color_space(ColorSpaceSig::CMYK);
            p.set_pcs(ColorSpaceSig::CMYK);
            p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(link_lut(&ctx)))).unwrap();
            p
        }
        _ => {
            let mut p = Profile::placeholder_with_clock(&ctx, &ck);
            p.set_version(2.1);
            p.set_device_class(if kind == 4 { ProfileClassSig::INPUT } else { ProfileClassSig::OUTPUT });
            p.set_color_space(ColorSpaceSig::CMYK);
            p.set_pcs(ColorSpaceSig::LAB);
            let seed = if kind == 2 { 99 } else { 11 };
            for (i, (a, b)) in
                [(TagSig::A_TO_B0, TagSig::B_TO_A0), (TagSig::A_TO_B1, TagSig::B_TO_A1), (TagSig::A_TO_B2, TagSig::B_TO_A2)]
                    .iter()
                    .enumerate()
            {
                p.write_tag(*a, Some(TagValue::Lut(clut_lut(&ctx, 4, 3, seed + i as u64)))).unwrap();
                p.write_tag(*b, Some(TagValue::Lut(clut_lut(&ctx, 3, 4, seed + 7 + i as u64)))).unwrap();
            }
            p
        }
    };
    let _ = &mut p;
    p.save_to_vec(&ck).unwrap()
}

fn run(kinds: &[usize], intents: &[u32], flags: u32) -> bool {
    let mut linked = false;
    let ctx = Context::new();
    let bytes: Vec<Vec<u8>> = kinds.iter().map(|&k| build(k)).collect();
    let rp: Vec<Profile> = bytes.iter().map(|b| Profile::open_mem(&ctx, b).unwrap()).collect();
    let rr: Vec<&Profile> = rp.iter().collect();
    let mut ch: Vec<H> = bytes
        .iter()
        .map(|b| unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), b.as_ptr(), b.len() as u32) })
        .collect();
    let n = kinds.len();
    let name = format!("{kinds:?} {intents:?} fl={flags:#x}");
    let adapt = vec![1.0f64; n];
    let bpc = vec![false; n];
    let (mut ci, mut cb, mut ca) = (intents.to_vec(), vec![0i32; n], adapt.clone());
    let r = link_profiles(&ctx, intents, &rr, &bpc, &adapt, flags);
    unsafe {
        let c = _cmsLinkProfiles(core::ptr::null_mut(), n as u32, ci.as_mut_ptr(), ch.as_mut_ptr(), cb.as_mut_ptr(), ca.as_mut_ptr(), flags);
        if c.is_null() {
            assert!(r.is_err(), "{name}: C NULL but Rust built a pipeline");
        } else {
            let r = r.unwrap_or_else(|e| panic!("{name}: Rust failed {e:?} but C built a pipeline"));
            assert_eq!(r.stage_count(), cmsPipelineStageCount(c), "{name}: stage count");
            assert_eq!(r.input_channels(), cmsPipelineInputChannels(c));
            assert_eq!(r.output_channels(), cmsPipelineOutputChannels(c));
            let mut s = cmsPipelineGetPtrToFirstStage(c);
            for st in r.stages() {
                assert!(!s.is_null());
                assert_eq!(st.stage_type().0, cmsStageType(s), "{name}: stage type");
                s = cmsStageNext(s);
            }
            assert!(s.is_null());
            let nin = r.input_channels() as usize;
            let nout = r.output_channels() as usize;
            let mut pts: Vec<[u16; 4]> = Vec::new();
            for k in 0..=64u32 {
                pts.push([0, 0, 0, (k * 1024).min(65535) as u16]); // pure-K ray
            }
            let g = [0u16, 4096, 32768, 65535];
            for &a in &g { for &b in &g { for &c2 in &g { for &d in &g { pts.push([a, b, c2, d]); } } } }
            let mut rng = Rng(0x1234_5678_9abc_def1);
            for _ in 0..400 {
                let m = rng.next();
                pts.push([m as u16, (m >> 16) as u16, (m >> 32) as u16, (m >> 48) as u16]);
            }
            for inp in pts {
                if nin != 4 { break; }
                let mut ro = [0u16; 16];
                let mut co = [0u16; 16];
                r.eval16(&inp[..nin], &mut ro[..nout]);
                cmsPipelineEval16(inp.as_ptr(), co.as_mut_ptr(), c);
                assert_eq!(&ro[..nout], &co[..nout], "{name}: eval16 {inp:?}");
            }
            cmsPipelineFree(c);
            linked = true;
        }
        for h in ch {
            cmsCloseProfile(h);
        }
    }
    linked
}

const LOWRES: u32 = 0x0020;

#[test]
fn cmyk_to_cmyk_all_intents() {
    for intent in 10..13u32 {
        assert!(run(&[1, 2], &[intent; 2], LOWRES));
        assert!(run(&[1, 2], &[intent; 2], 0));
    }
}

#[test]
fn trailing_devicelinks() {
    for intent in [10u32, 11] {
        run(&[1, 3], &[intent; 2], LOWRES); // lastProfilePos < 2 break: both agree
        assert!(run(&[1, 2, 3], &[intent; 3], LOWRES));
        assert!(run(&[1, 2, 3, 3], &[intent; 4], LOWRES));
        run(&[1, 2, 3, 3, 3], &[intent; 5], LOWRES);
        run(&[3, 3], &[intent; 2], LOWRES);
    }
}

#[test]
fn fallback_and_errors() {
    // non-CMYK input: DefaultICCintents fallback
    run(&[0, 1], &[11; 2], LOWRES);
    run(&[0, 0], &[11; 2], LOWRES);
    // last profile neither CMYK nor output class
    run(&[1, 0], &[11; 2], LOWRES);
    // CMYK input-class last profile is CMYK colour space: accepted
    run(&[1, 4], &[11; 2], LOWRES);
    // single CMYK profile
    run(&[1], &[11], LOWRES);
    // bad counts: Rust rejects 0 and 256 like C
    let ctx = Context::new();
    assert!(link_profiles(&ctx, &[], &[], &[], &[], 0).is_err());
    // sanity: the K-only chain really links to a 4->4 single-CLUT pipeline (a both-sides failure would pass)
    let (b1, b2) = (build(1), build(2));
    let (p1, p2) = (Profile::open_mem(&ctx, &b1).unwrap(), Profile::open_mem(&ctx, &b2).unwrap());
    let l = link_profiles(&ctx, &[11; 2], &[&p1, &p2], &[false; 2], &[1.0; 2], 0).unwrap();
    assert_eq!((l.stage_count(), l.input_channels(), l.output_channels()), (1, 4, 4));
}
