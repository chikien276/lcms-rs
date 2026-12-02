//! Bit-exact comparison of `lcms-core` built with `system-libm` against the STOCK C library: `src/*.c`
//! compiled exactly as upstream (no shims, no `ref_libm.h`), so its `pow`/`exp`/... calls hit the platform
//! libm. See `build.rs` (`build_stock`): the stock library's symbols are renamed `lcmsstock_<name>` so that
//! it can live in the same binary as the shimmed reference.
//!
//! Nothing here tolerates a mismatch: every comparison is on bits (NaN equals NaN only where noted).
//! Without the `system-libm` feature the file compiles to nothing (the libm crate legitimately differs from
//! the platform libm by an ulp now and then).
#![cfg(feature = "system-libm")]
extern crate lcms_diff; // propagates the native link of the C libraries
use core::ffi::c_void;
use lcms_core::cam02::{Cam02, Surround, ViewingConditions, D_CALCULATE};
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::gmt::detect::detect_rgb_profile_gamma;
use lcms_core::profile::Profile;
use lcms_core::samp::detect::{detect_black_point, detect_destination_black_point};
use lcms_core::types::{CieJCh, CieXyz};
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::create_lab4_profile;
use lcms_core::xform::Transform;

type H = *mut c_void;
const NULL: H = core::ptr::null_mut();

// Stock C entry points (renamed at build time with the `lcmsstock_` prefix).
extern "C" {
    #[link_name = "lcmsstock_cmsCreate_sRGBProfile"]
    fn cmsCreate_sRGBProfile() -> H;
    #[link_name = "lcmsstock_cmsCreateLab4Profile"]
    fn cmsCreateLab4Profile(wp: *const c_void) -> H;
    #[link_name = "lcmsstock_cmsOpenProfileFromMem"]
    fn cmsOpenProfileFromMem(p: *const u8, n: u32) -> H;
    #[link_name = "lcmsstock_cmsCloseProfile"]
    fn cmsCloseProfile(h: H) -> i32;
    #[link_name = "lcmsstock_cmsCreateTransform"]
    fn cmsCreateTransform(i: H, inf: u32, o: H, outf: u32, intent: u32, flags: u32) -> H;
    #[link_name = "lcmsstock_cmsDoTransform"]
    fn cmsDoTransform(t: H, i: *const u8, o: *mut u8, n: u32);
    #[link_name = "lcmsstock_cmsDeleteTransform"]
    fn cmsDeleteTransform(t: H);
    #[link_name = "lcmsstock_cmsBuildParametricToneCurve"]
    fn cmsBuildParametricToneCurve(ctx: H, ty: i32, p: *const f64) -> H;
    #[link_name = "lcmsstock_cmsEvalToneCurveFloat"]
    fn cmsEvalToneCurveFloat(c: H, v: f32) -> f32;
    #[link_name = "lcmsstock_cmsEvalToneCurve16"]
    fn cmsEvalToneCurve16(c: H, v: u16) -> u16;
    #[link_name = "lcmsstock_cmsFreeToneCurve"]
    fn cmsFreeToneCurve(c: H);
    #[link_name = "lcmsstock_cmsDetectRGBProfileGamma"]
    fn cmsDetectRGBProfileGamma(h: H, threshold: f64) -> f64;
    #[link_name = "lcmsstock_cmsDetectBlackPoint"]
    fn cmsDetectBlackPoint(out: *mut f64, h: H, intent: u32, flags: u32) -> i32;
    #[link_name = "lcmsstock_cmsDetectDestinationBlackPoint"]
    fn cmsDetectDestinationBlackPoint(out: *mut f64, h: H, intent: u32, flags: u32) -> i32;
    #[link_name = "lcmsstock_cmsCIECAM02Init"]
    fn cmsCIECAM02Init(ctx: H, vc: *const CViewing) -> H;
    #[link_name = "lcmsstock_cmsCIECAM02Done"]
    fn cmsCIECAM02Done(h: H);
    #[link_name = "lcmsstock_cmsCIECAM02Forward"]
    fn cmsCIECAM02Forward(h: H, i: *const [f64; 3], o: *mut [f64; 3]);
    #[link_name = "lcmsstock_cmsCIECAM02Reverse"]
    fn cmsCIECAM02Reverse(h: H, i: *const [f64; 3], o: *mut [f64; 3]);
}

#[repr(C)]
struct CViewing {
    white_point: [f64; 3],
    yb: f64,
    la: f64,
    surround: u32,
    d_value: f64,
}

// Fixtures embedded from the testbed (PLAN decision Q7).
static TEST4: &[u8] = include_bytes!("../../littlecms/testbed/test4.icc"); // v4.2 RGB, LUT based, PCS Lab
static CRAYONS: &[u8] = include_bytes!("../../littlecms/testbed/crayons.icc"); // v4 RGB
static TEST5: &[u8] = include_bytes!("../../littlecms/testbed/test5.icc"); // v2 RGB matrix/curves
static TEST3: &[u8] = include_bytes!("../../littlecms/testbed/test3.icc"); // v2 RGB, Lab PCS LUT

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn same64(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
}
fn same32(a: f32, b: f32) -> bool {
    (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
}

// ---------------------------------------------------------------- parametric curves

/// (type, parameter sets). Parameter counts are 1,3,4,5,7,4,5,5,1,1 for 1..8,108,109.
fn curve_cases() -> Vec<(i32, Vec<Vec<f64>>)> {
    let srgb4 = vec![2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045];
    vec![
        (1, vec![vec![2.2], vec![1.0], vec![0.45], vec![3.7], vec![1.8]]),
        (2, vec![vec![2.4, 1.0 / 1.055, 0.055 / 1.055], vec![2.2, 0.9, 0.05], vec![1.45, 1.1, 0.0]]),
        (3, vec![vec![2.4, 0.9479, 0.0521, 0.0774], vec![2.2, 0.9, 0.1, 0.02]]),
        (4, vec![srgb4.clone(), vec![2.2, 1.0, 0.0, 0.0, 0.0], vec![1.8, 0.95, 0.04, 0.2, 0.08]]),
        (5, vec![vec![2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045, 0.0, 0.0], vec![2.0, 0.9, 0.1, 0.3, 0.1, 0.02, 0.03]]),
        (6, vec![vec![2.2, 0.9, 0.1, 0.05], vec![1.0, 1.0, 0.0, 0.0], vec![3.0, 0.5, 0.2, 0.1]]),
        (7, vec![vec![1.5, 1.0, 0.5, 0.2, 0.1], vec![2.2, 0.8, 0.3, 0.1, 0.05]]),
        (8, vec![vec![1.1, 2.0, 0.3, 0.8, 0.1], vec![2.0, 1.5, 0.1, 0.9, 0.0]]),
        (108, vec![vec![0.5], vec![2.0], vec![4.5]]),
        (109, vec![vec![0.5], vec![1.2], vec![3.0]]),
    ]
}

#[test]
fn parametric_curves_match_stock_c() {
    let ctx = Context::new();
    let mut rng = Rng(0x1234_5678_9abc_def1);
    let mut floats: Vec<f32> = vec![-0.25, -0.0, 0.0, f32::MIN_POSITIVE, 1e-6, 0.0031308, 0.04045, 0.5, 0.999_999, 1.0, 1.25, 7.5];
    floats.extend((0..=1000).map(|i| i as f32 / 1000.0));
    floats.extend((0..4000).map(|_| rng.unit() * 1.5 - 0.1));
    let mut nonnull = 0;
    let mut cases = curve_cases();
    // Random parameter sets in the range of the shimmed proptest (gamma_parametric.rs).
    for (ty, sets) in cases.iter_mut() {
        let _ = ty;
        for _ in 0..60 {
            sets.push((0..10).map(|_| (rng.unit() as f64) * 10.0 - 5.0).collect());
        }
    }
    for (ty0, sets) in cases {
        for ty in [ty0, -ty0] {
            for p in &sets {
                let mut full = p.clone();
                full.resize(10, 0.0);
                let c = unsafe { cmsBuildParametricToneCurve(NULL, ty, full.as_ptr()) };
                let r = ToneCurve::build_parametric(&ctx, ty, &full);
                assert_eq!(c.is_null(), r.is_err(), "type {ty} {p:?}: null-ness differs");
                if c.is_null() {
                    continue;
                }
                nonnull += 1;
                let r = r.unwrap();
                for &x in &floats {
                    let (cv, rv) = (unsafe { cmsEvalToneCurveFloat(c, x) }, r.eval_f32(x));
                    assert!(same32(cv, rv), "type {ty} {p:?} f32 x={x}: stock {cv:e} rust {rv:e}");
                }
                for x in 0..=u16::MAX {
                    let (cv, rv) = (unsafe { cmsEvalToneCurve16(c, x) }, r.eval16(x));
                    assert_eq!(cv, rv, "type {ty} {p:?} u16 x={x}");
                }
                unsafe { cmsFreeToneCurve(c) };
            }
        }
    }
    assert!(nonnull >= 40, "only {nonnull} curves were comparable");
}

// ---------------------------------------------------------------- transforms

struct CProf(H);
impl CProf {
    fn mem(b: &[u8]) -> CProf {
        let h = unsafe { cmsOpenProfileFromMem(b.as_ptr(), b.len() as u32) };
        assert!(!h.is_null());
        CProf(h)
    }
    fn srgb() -> CProf {
        CProf(unsafe { cmsCreate_sRGBProfile() })
    }
    fn lab4() -> CProf {
        CProf(unsafe { cmsCreateLab4Profile(core::ptr::null()) })
    }
}
impl Drop for CProf {
    fn drop(&mut self) {
        unsafe { cmsCloseProfile(self.0) };
    }
}

#[derive(Clone, Copy)]
enum Pr {
    Srgb,
    Lab4,
    Mem(&'static [u8]),
}
fn c_prof(p: Pr) -> CProf {
    match p {
        Pr::Srgb => CProf::srgb(),
        Pr::Lab4 => CProf::lab4(),
        Pr::Mem(b) => CProf::mem(b),
    }
}
fn r_prof(ctx: &Context, p: Pr) -> Profile {
    match p {
        Pr::Srgb => create_srgb_profile(ctx).unwrap(),
        Pr::Lab4 => create_lab4_profile(ctx, None).unwrap(),
        Pr::Mem(b) => Profile::open_mem(ctx, b).unwrap(),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    U16,
    F32,
}
fn bytes_of(k: Kind, ch: usize, lab: bool, n: usize, rng: &mut Rng) -> Vec<u8> {
    let mut v = Vec::new();
    for i in 0..n * ch {
        let u = rng.unit();
        // Include exact corners every so often.
        let u = match (i / ch) % 11 {
            0 => 0.0,
            1 => 1.0,
            _ => u,
        };
        match (k, lab, i % ch) {
            (Kind::U16, false, _) => v.extend_from_slice(&((u * 65535.0) as u16).to_ne_bytes()),
            // 16-bit Lab v4 encoding: whole range is valid.
            (Kind::U16, true, _) => v.extend_from_slice(&((u * 65535.0) as u16).to_ne_bytes()),
            (Kind::F32, false, _) => v.extend_from_slice(&u.to_ne_bytes()),
            (Kind::F32, true, 0) => v.extend_from_slice(&(u * 100.0).to_ne_bytes()),
            (Kind::F32, true, _) => v.extend_from_slice(&((u - 0.5) * 255.0).to_ne_bytes()),
        }
    }
    v
}

/// Runs `a -> b` in both implementations on random pixels and compares the output bytes.
fn xform(a: Pr, a_lab: bool, b: Pr, b_lab: bool, k: Kind, intent: u32, flags: u32, seed: u64) {
    let (fi, fo) = match (k, a_lab, b_lab) {
        (Kind::U16, false, true) => (TYPE_RGB_16, TYPE_Lab_16),
        (Kind::U16, true, false) => (TYPE_Lab_16, TYPE_RGB_16),
        (Kind::U16, false, false) => (TYPE_RGB_16, TYPE_RGB_16),
        (Kind::F32, false, true) => (TYPE_RGB_FLT, TYPE_Lab_FLT),
        (Kind::F32, true, false) => (TYPE_Lab_FLT, TYPE_RGB_FLT),
        (Kind::F32, false, false) => (TYPE_RGB_FLT, TYPE_RGB_FLT),
        _ => unreachable!(),
    };
    let ctx = Context::new();
    let (rp_a, rp_b) = (r_prof(&ctx, a), r_prof(&ctx, b));
    let rx = Transform::new(&ctx, &rp_a, fi, Some(&rp_b), fo, intent, flags).unwrap();
    let (cp_a, cp_b) = (c_prof(a), c_prof(b));
    let cx = unsafe { cmsCreateTransform(cp_a.0, fi.0, cp_b.0, fo.0, intent, flags) };
    assert!(!cx.is_null());
    let n = 6000;
    let input = bytes_of(k, 3, a_lab, n, &mut Rng(seed));
    let width = if k == Kind::U16 { 6 } else { 12 };
    let mut ro = vec![0u8; n * width];
    let mut co = vec![0u8; n * width];
    rx.apply(&input, &mut ro, n as u32);
    unsafe { cmsDoTransform(cx, input.as_ptr(), co.as_mut_ptr(), n as u32) };
    unsafe { cmsDeleteTransform(cx) };
    if ro != co {
        let i = ro.iter().zip(&co).position(|(x, y)| x != y).unwrap();
        panic!(
            "transform mismatch (kind f32={}, intent {intent}, flags {flags:#x}) at byte {i} (pixel {}): rust {:02x?} stock {:02x?}",
            k == Kind::F32,
            i / width,
            &ro[i / width * width..][..width],
            &co[i / width * width..][..width]
        );
    }
}

const NOOPT: u32 = 0x0100;
const BPC: u32 = 0x2000;
const HIGHRES: u32 = 0x0400;

#[test]
fn srgb_lab_transforms_match_stock_c() {
    for (i, &k) in [Kind::U16, Kind::F32].iter().enumerate() {
        for &fl in &[0, NOOPT, HIGHRES, BPC] {
            for intent in 0..4 {
                let s = 1 + i as u64 * 100 + intent as u64;
                xform(Pr::Srgb, false, Pr::Lab4, true, k, intent, fl, s);
                xform(Pr::Lab4, true, Pr::Srgb, false, k, intent, fl, s + 50);
            }
        }
    }
}

#[test]
fn v4_lut_profile_transforms_match_stock_c() {
    for (name, prof) in [("test4", TEST4), ("crayons", CRAYONS), ("test5", TEST5), ("test3", TEST3)] {
        for &k in &[Kind::U16, Kind::F32] {
            for &fl in &[0, NOOPT, BPC, HIGHRES] {
                for intent in [0, 1, 3] {
                    let s = 7 + intent as u64;
                    let _ = name;
                    xform(Pr::Mem(prof), false, Pr::Lab4, true, k, intent, fl, s);
                    xform(Pr::Lab4, true, Pr::Mem(prof), false, k, intent, fl, s + 3);
                    xform(Pr::Mem(prof), false, Pr::Srgb, false, k, intent, fl, s + 5);
                    xform(Pr::Srgb, false, Pr::Mem(prof), false, k, intent, fl, s + 9);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- gamma / black point

#[test]
fn gamma_detection_matches_stock_c() {
    let ctx = Context::new();
    for p in [Pr::Srgb, Pr::Mem(TEST4), Pr::Mem(CRAYONS), Pr::Mem(TEST5), Pr::Mem(TEST3)] {
        let (rp, cp) = (r_prof(&ctx, p), c_prof(p));
        for th in [0.01, 0.1, 0.5, 1e-6] {
            let (r, c) = (detect_rgb_profile_gamma(&rp, th), unsafe { cmsDetectRGBProfileGamma(cp.0, th) });
            assert!(same64(r, c), "th={th}: rust {r:e} stock {c:e}");
        }
    }
}

#[test]
fn black_point_detection_matches_stock_c() {
    let ctx = Context::new();
    let mut compared = 0;
    for p in [Pr::Srgb, Pr::Lab4, Pr::Mem(TEST4), Pr::Mem(CRAYONS), Pr::Mem(TEST5), Pr::Mem(TEST3)] {
        let (rp, cp) = (r_prof(&ctx, p), c_prof(p));
        for intent in 0..4u32 {
            let mut o = [0f64; 3];
            let ok = unsafe { cmsDetectBlackPoint(o.as_mut_ptr(), cp.0, intent, 0) } != 0;
            let (rok, rb) = detect_black_point(&rp, intent, 0);
            assert_eq!(ok, rok, "bp ok intent {intent}");
            let r = [rb.X, rb.Y, rb.Z];
            for i in 0..3 {
                assert!(same64(r[i], o[i]), "bp intent {intent} [{i}]: rust {:e} stock {:e}", r[i], o[i]);
            }
            let mut o = [0f64; 3];
            let ok = unsafe { cmsDetectDestinationBlackPoint(o.as_mut_ptr(), cp.0, intent, 0) } != 0;
            let (rok, rb) = detect_destination_black_point(&rp, intent, 0);
            assert_eq!(ok, rok, "dest bp ok intent {intent}");
            let r = [rb.X, rb.Y, rb.Z];
            for i in 0..3 {
                assert!(same64(r[i], o[i]), "dest bp intent {intent} [{i}]: rust {:e} stock {:e}", r[i], o[i]);
            }
            compared += ok as u32;
        }
    }
    assert!(compared > 4);
}

// ---------------------------------------------------------------- CIECAM02

#[test]
fn ciecam02_matches_stock_c() {
    let wps = [[0.9642, 1.0, 0.8249], [0.9505, 1.0, 1.089], [1.0985, 1.0, 0.3558]];
    let mut rng = Rng(0xcafe_f00d_1234_5679);
    let mut n = 0;
    for wp in wps {
        for surround in 1..=4u32 {
            for (yb, la) in [(20.0, 20.0), (18.0, 64.0), (10.0, 400.0)] {
                for d in [D_CALCULATE, 0.0, 0.6, 1.0] {
                    let vc = CViewing { white_point: wp, yb, la, surround, d_value: d };
                    let ch = unsafe { cmsCIECAM02Init(NULL, &vc) };
                    assert!(!ch.is_null());
                    let m = Cam02::new(&ViewingConditions {
                        white_point: CieXyz { X: wp[0], Y: wp[1], Z: wp[2] },
                        yb,
                        la,
                        surround: Surround::from_u32(surround),
                        d_value: d,
                    });
                    for _ in 0..60 {
                        let xyz = [rng.unit() as f64 * 1.1, rng.unit() as f64, rng.unit() as f64 * 1.1];
                        let mut cj = [0f64; 3];
                        unsafe { cmsCIECAM02Forward(ch, &xyz, &mut cj) };
                        let rj = m.forward(CieXyz { X: xyz[0], Y: xyz[1], Z: xyz[2] });
                        for (a, b) in [(rj.J, cj[0]), (rj.C, cj[1]), (rj.h, cj[2])] {
                            assert!(same64(a, b), "forward {xyz:?} wp={wp:?} s={surround} la={la} d={d}: {a:e} vs {b:e}");
                        }
                        let jch = [rng.unit() as f64 * 100.0, rng.unit() as f64 * 80.0, rng.unit() as f64 * 360.0];
                        let mut cx = [0f64; 3];
                        unsafe { cmsCIECAM02Reverse(ch, &jch, &mut cx) };
                        let rx = m.reverse(CieJCh { J: jch[0], C: jch[1], h: jch[2] });
                        for (a, b) in [(rx.X, cx[0]), (rx.Y, cx[1]), (rx.Z, cx[2])] {
                            assert!(same64(a, b), "reverse {jch:?} wp={wp:?} s={surround} la={la} d={d}: {a:e} vs {b:e}");
                        }
                        n += 1;
                    }
                    unsafe { cmsCIECAM02Done(ch) };
                }
            }
        }
    }
    assert!(n > 1000);
}
