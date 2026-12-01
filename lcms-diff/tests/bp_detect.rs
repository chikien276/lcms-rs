//! Differential tests for the bp-detect unit: cmsDetectBlackPoint and cmsDetectDestinationBlackPoint
//! (src/cmssamp.c) against `lcms_core::samp::detect`. All float comparisons are bit-exact.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::*;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyz, DateTime};
use lcms_core::virt::{rgb, simple};
use lcms_core::samp::detect::*;
use lcms_diff as _;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsDetectBlackPoint(out: *mut f64, h: H, intent: u32, flags: u32) -> i32;
    fn cmsDetectDestinationBlackPoint(out: *mut f64, h: H, intent: u32, flags: u32) -> i32;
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

fn bits(v: [f64; 3]) -> [u64; 3] {
    [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()]
}
fn xyz(v: &CieXyz) -> [f64; 3] {
    [v.X, v.Y, v.Z]
}
// ---- profile-based tests ----

fn clut_lut(ctx: &Context, n_in: u32, n_out: u32, seed: u64, scale: u64) -> Pipeline {
    let mut r = Rng(seed | 1);
    let mut lut = Pipeline::new(n_in, n_out).unwrap();
    let grid = if n_in >= 4 { 3 } else { 5 };
    let size = (grid as usize).pow(n_in) * n_out as usize;
    let tab: Vec<u16> = (0..size).map(|_| ((r.next() % 65536) * scale / 100) as u16).collect();
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_in).unwrap()).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, grid, n_in, n_out, Some(&tab)).unwrap()).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_out).unwrap()).unwrap();
    lut
}

const KINDS: usize = 12;

fn build(kind: usize) -> Vec<u8> {
    let ctx = Context::new();
    let ck = FixedClock(DateTime::default());
    let p = match kind {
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
        6..=9 => {
            // CMYK output profiles. 8: v4. 9: input class (not output).
            let mut p = Profile::placeholder_with_clock(&ctx, &ck);
            p.set_version(if kind == 8 { 4.3 } else { 2.1 });
            p.set_device_class(if kind == 9 { ProfileClassSig::INPUT } else { ProfileClassSig::OUTPUT });
            p.set_color_space(ColorSpaceSig::CMYK);
            p.set_pcs(ColorSpaceSig::LAB);
            let seed = 11 + kind as u64;
            let scale = if kind == 7 { 40 } else { 100 };
            for (i, (a, b)) in [
                (TagSig::A_TO_B0, TagSig::B_TO_A0),
                (TagSig::A_TO_B1, TagSig::B_TO_A1),
                (TagSig::A_TO_B2, TagSig::B_TO_A2),
            ]
            .iter()
            .enumerate()
            {
                p.write_tag(*a, Some(TagValue::Lut(clut_lut(&ctx, 4, 3, seed + i as u64, scale)))).unwrap();
                p.write_tag(*b, Some(TagValue::Lut(clut_lut(&ctx, 3, 4, seed + 7 + i as u64, 100)))).unwrap();
            }
            p
        }
        11 => {
            let mut p = Profile::placeholder_with_clock(&ctx, &ck);
            p.set_version(2.1);
            p.set_device_class(ProfileClassSig::OUTPUT);
            p.set_color_space(ColorSpaceSig::RGB);
            p.set_pcs(ColorSpaceSig::LAB);
            for (a, b) in [(TagSig::A_TO_B0, TagSig::B_TO_A0), (TagSig::A_TO_B1, TagSig::B_TO_A1)] {
                p.write_tag(a, Some(TagValue::Lut(clut_lut(&ctx, 3, 3, 5, 100)))).unwrap();
                p.write_tag(b, Some(TagValue::Lut(clut_lut(&ctx, 3, 3, 6, 100)))).unwrap();
            }
            p
        }
        _ => {
            // RGB profile with only AToB0 (no B2A, perceptual only)
            let mut p = Profile::placeholder_with_clock(&ctx, &ck);
            p.set_version(2.1);
            p.set_device_class(ProfileClassSig::INPUT);
            p.set_color_space(ColorSpaceSig::RGB);
            p.set_pcs(ColorSpaceSig::LAB);
            p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(clut_lut(&ctx, 3, 3, 77, 100)))).unwrap();
            p
        }
    };
    p.save_to_vec(&ck).unwrap()
}

fn open_c(b: &[u8]) -> H {
    let h = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), b.as_ptr(), b.len() as u32) };
    assert!(!h.is_null());
    h
}

/// Transform creation forces BPC for v4 profiles with perceptual/saturation intent, which calls
/// cmsDetectBlackPoint (STUB(bp-detect) on the Rust side until that unit lands). Those combinations are
/// skipped in the round-trip tests; they become reachable once bp-detect is ported.

const INTENTS: [u32; 6] = [0, 1, 2, 3, 4, 99];


fn compare(dest: bool) -> u32 {
    let ctx = Context::new();
    let mut oks = 0;
    for kind in 0..KINDS {
        let img = build(kind);
        let rp = Profile::open_mem(&ctx, &img).unwrap();
        let cp = open_c(&img);
        for intent in INTENTS {
            for flags in [0u32, 0x2000] {
                let mut out = [7.0f64; 3];
                let (rok, rbp, cok) = if dest {
                    let c = unsafe { cmsDetectDestinationBlackPoint(out.as_mut_ptr(), cp, intent, flags) } != 0;
                    let (r, b) = detect_destination_black_point(&rp, intent, flags);
                    (r, b, c)
                } else {
                    let c = unsafe { cmsDetectBlackPoint(out.as_mut_ptr(), cp, intent, flags) } != 0;
                    let (r, b) = detect_black_point(&rp, intent, flags);
                    (r, b, c)
                };
                assert_eq!(rok, cok, "dest={dest} kind {kind} intent {intent}");
                if rok || !dest {
                    assert_eq!(bits(xyz(&rbp)), bits(out), "dest={dest} kind {kind} intent {intent}: {rbp:?} vs {out:?}");
                }
                oks += rok as u32;
            }
        }
        unsafe { cmsCloseProfile(cp) };
    }
    oks
}

#[test]
fn detect_black_point_matches_c() {
    assert!(compare(false) > 20);
}

#[test]
fn detect_destination_black_point_matches_c() {
    assert!(compare(true) > 20);
}
