//! Differential tests for gmt-math-detect: cmsDesaturateLab, cmsDetectRGBProfileGamma, cmsDetectTAC
//! (src/cmsgmt.c) against `lcms_core::gmt::detect`. All comparisons are bit-exact.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::gmt::detect::{desaturate_lab, detect_rgb_profile_gamma, detect_tac};
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::*;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieLab, CieXyY, CieXyYTriple, DateTime};
use lcms_core::virt::{rgb, simple};
use lcms_diff as _;
use proptest::prelude::*;

type H = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CLab {
    l: f64,
    a: f64,
    b: f64,
}

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsDesaturateLab(lab: *mut CLab, amax: f64, amin: f64, bmax: f64, bmin: f64) -> i32;
    fn cmsDetectRGBProfileGamma(h: H, threshold: f64) -> f64;
    fn cmsDetectTAC(h: H) -> f64;
}

fn open_c(b: &[u8]) -> H {
    let h = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), b.as_ptr(), b.len() as u32) };
    assert!(!h.is_null());
    h
}

fn desat_both(l: f64, a: f64, b: f64, lim: [f64; 4]) {
    let mut r = CieLab { L: l, a, b };
    let rr = desaturate_lab(&mut r, lim[0], lim[1], lim[2], lim[3]);
    let mut c = CLab { l, a, b };
    let cr = unsafe { cmsDesaturateLab(&mut c, lim[0], lim[1], lim[2], lim[3]) } != 0;
    assert_eq!(rr, cr, "ret for {l} {a} {b} {lim:?}");
    assert_eq!(r.L.to_bits(), c.l.to_bits(), "L for {l} {a} {b} {lim:?}");
    assert_eq!(r.a.to_bits(), c.a.to_bits(), "a for {l} {a} {b} {lim:?}");
    assert_eq!(r.b.to_bits(), c.b.to_bits(), "b for {l} {a} {b} {lim:?}");
}

#[test]
fn desaturate_edges() {
    let lim = [127.0, -128.0, 127.0, -128.0];
    let vals = [-200.0, -128.0, -1.0, -0.0, 0.0, 1.0, 50.0, 127.0, 128.0, 300.0];
    for &l in &[-1.0, 0.0, 50.0, 100.0, 120.0] {
        for &a in &vals {
            for &b in &vals {
                desat_both(l, a, b, lim);
                desat_both(l, a, b, [50.0, -20.0, 30.0, -40.0]);
            }
        }
    }
    desat_both(f64::NAN, 1.0, 2.0, lim);
    desat_both(10.0, f64::NAN, 2.0, lim);
    desat_both(10.0, 200.0, f64::NAN, lim);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn desaturate_random(l in -20.0f64..130.0, a in -400.0f64..400.0, b in -400.0f64..400.0,
                         amax in 0.0f64..200.0, amin in -200.0f64..0.0, bmax in 0.0f64..200.0, bmin in -200.0f64..0.0) {
        desat_both(l, a, b, [amax, amin, bmax, bmin]);
    }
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

fn cmyk(seed: u64, class: ProfileClassSig) -> Profile {
    let ctx = Context::new();
    let ck = FixedClock(DateTime::default());
    let mut p = Profile::placeholder_with_clock(&ctx, &ck);
    p.set_version(2.1);
    p.set_device_class(class);
    p.set_color_space(ColorSpaceSig::CMYK);
    p.set_pcs(ColorSpaceSig::LAB);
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

fn gamma_rgb(g: [f64; 3], class: ProfileClassSig) -> Profile {
    let ctx = Context::new();
    let ck = FixedClock(DateTime::default());
    let c = [
        ToneCurve::build_gamma(&ctx, g[0]).unwrap(),
        ToneCurve::build_gamma(&ctx, g[1]).unwrap(),
        ToneCurve::build_gamma(&ctx, g[2]).unwrap(),
    ];
    let wp = CieXyY { x: 0.3127, y: 0.3290, Y: 1.0 };
    let pr = CieXyYTriple {
        Red: CieXyY { x: 0.64, y: 0.33, Y: 1.0 },
        Green: CieXyY { x: 0.30, y: 0.60, Y: 1.0 },
        Blue: CieXyY { x: 0.15, y: 0.06, Y: 1.0 },
    };
    let mut p = rgb::create_rgb_profile_with_clock(&ctx, &ck, Some(&wp), Some(&pr), Some([&c[0], &c[1], &c[2]])).unwrap();
    p.set_device_class(class);
    p
}

fn bytes(p: &Profile) -> Vec<u8> {
    p.save_to_vec(&FixedClock(DateTime::default())).unwrap()
}

fn check_gamma(p: &Profile, what: &str) {
    let b = bytes(p);
    let h = open_c(&b);
    let rp = Profile::open_mem(&Context::new(), &b).unwrap();
    for &th in &[0.01, 0.1, 0.5, 1e-6] {
        let c = unsafe { cmsDetectRGBProfileGamma(h, th) };
        let r = detect_rgb_profile_gamma(&rp, th);
        assert_eq!(r.to_bits(), c.to_bits(), "{what} th={th}: rust {r} c {c}");
    }
    unsafe { cmsCloseProfile(h) };
}

fn check_tac(p: &Profile, what: &str) {
    let b = bytes(p);
    let h = open_c(&b);
    let rp = Profile::open_mem(&Context::new(), &b).unwrap();
    let c = unsafe { cmsDetectTAC(h) };
    let r = detect_tac(&rp);
    assert_eq!(r.to_bits(), c.to_bits(), "{what}: rust {r} c {c}");
    unsafe { cmsCloseProfile(h) };
}

#[test]
fn rgb_gamma_detect() {
    let ctx = Context::new();
    for g in [1.0, 1.8, 2.2, 2.4, 0.5, 3.0] {
        check_gamma(&gamma_rgb([g; 3], ProfileClassSig::DISPLAY), &format!("gamma {g}"));
    }
    check_gamma(&gamma_rgb([1.0, 2.0, 0.5], ProfileClassSig::INPUT), "mixed");
    check_gamma(&gamma_rgb([2.2; 3], ProfileClassSig::OUTPUT), "output class");
    check_gamma(&gamma_rgb([2.2; 3], ProfileClassSig::COLOR_SPACE), "colorspace class");
    // unsupported device classes / color spaces
    check_gamma(&gamma_rgb([2.2; 3], ProfileClassSig::ABSTRACT), "abstract class");
    check_gamma(&gamma_rgb([2.2; 3], ProfileClassSig::LINK), "link class");
    check_gamma(&rgb::create_srgb_profile(&ctx).unwrap(), "srgb");
    check_gamma(&simple::create_lab4_profile(&ctx, None).unwrap(), "lab");
    check_gamma(&simple::create_xyz_profile(&ctx).unwrap(), "xyz");
    check_gamma(&cmyk(5, ProfileClassSig::OUTPUT), "cmyk");
    let g = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
    check_gamma(&simple::create_gray_profile(&ctx, None, Some(&g)).unwrap(), "gray");
}

// Needs cmsDetectBlackPoint: the Lab4 profile of the round trip is V4, so perceptual forces BPC.
#[test]
fn tac_detect() {
    for seed in [1u64, 11, 99, 12345, 777] {
        check_tac(&cmyk(seed, ProfileClassSig::OUTPUT), &format!("cmyk seed {seed}"));
    }
    // not an output profile -> 0
    check_tac(&cmyk(11, ProfileClassSig::INPUT), "cmyk input class");
    check_tac(&cmyk(11, ProfileClassSig::ABSTRACT), "cmyk abstract class");
    // output class with RGB device space (3 channels)
    check_tac(&gamma_rgb([2.2; 3], ProfileClassSig::OUTPUT), "rgb output");
    let ctx = Context::new();
    let g = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
    let mut gray = simple::create_gray_profile(&ctx, None, Some(&g)).unwrap();
    gray.set_device_class(ProfileClassSig::OUTPUT);
    check_tac(&gray, "gray output");
}
