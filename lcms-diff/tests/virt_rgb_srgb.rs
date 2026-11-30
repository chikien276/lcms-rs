//! Differential tests: cmsCreateRGBProfileTHR / cmsCreate_sRGBProfileTHR vs the Rust port. Unit: virt-rgb-srgb.
//! Serialized bytes are compared with the creation date (header bytes 24..36) zeroed.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::types::{CieXyY, CieXyYTriple, DateTime};
use lcms_core::virt::rgb::*;
use lcms_diff::ffi::*;

type H = *mut c_void;

extern "C" {
    fn cmsCreateRGBProfileTHR(
        ctx: *mut c_void,
        wp: *const f64,
        prim: *const f64,
        tf: *const *mut c_void,
    ) -> H;
    fn cmsCreate_sRGBProfileTHR(ctx: *mut c_void) -> H;
    fn cmsBuildTabulatedToneCurve16(ctx: *mut c_void, n: u32, v: *const u16) -> *mut c_void;
}

fn norm(mut v: Vec<u8>) -> Vec<u8> {
    v[24..36].fill(0);
    v
}

fn rs_bytes(p: &Profile) -> Vec<u8> {
    norm(p.save_to_vec(&FixedClock(DateTime::default())).unwrap())
}

#[test]
fn srgb_bytes_identical() {
    let c = unsafe { cmsCreate_sRGBProfileTHR(std::ptr::null_mut()) };
    assert!(!c.is_null());
    let cb = norm(save_profile_to_vec(c));
    unsafe { cmsCloseProfile(c) };
    let ctx = Context::default();
    let p = create_srgb_profile(&ctx).unwrap();
    assert_eq!(cb, rs_bytes(&p));
}

#[test]
fn srgb_gamma_params_bit_exact() {
    let ctx = Context::default();
    let g = build_srgb_gamma(&ctx).unwrap();
    let params = [2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045];
    let c = unsafe { cmsBuildParametricToneCurve(std::ptr::null_mut(), 4, params.as_ptr()) };
    for i in 0..=65535u16 {
        assert_eq!(g.eval16(i), unsafe { cmsEvalToneCurve16(c, i) });
    }
    unsafe { cmsFreeToneCurve(c) };
}

struct Case {
    wp: Option<CieXyY>,
    prim: Option<CieXyYTriple>,
    /// 0 = none, 1 = one shared curve, 2 = three distinct curves (gamma 1.8, 2.2, 2.4), 3 = two equal values but distinct objects
    trc: u8,
}

fn xy(x: f64, y: f64) -> CieXyY {
    CieXyY { x, y, Y: 1.0 }
}

fn rec709() -> CieXyYTriple {
    CieXyYTriple { Red: xy(0.64, 0.33), Green: xy(0.30, 0.60), Blue: xy(0.15, 0.06) }
}

fn run(case: &Case) {
    let ctx = Context::default();
    // C curves
    let cc: Vec<*mut c_void> = match case.trc {
        0 => vec![],
        1 => {
            let g = unsafe { cmsBuildGamma(std::ptr::null_mut(), 2.2) };
            vec![g, g, g]
        }
        2 => [1.8, 2.2, 2.4].iter().map(|&g| unsafe { cmsBuildGamma(std::ptr::null_mut(), g) }).collect(),
        _ => {
            let t: Vec<u16> = (0..64).map(|i| (i * 1040) as u16).collect();
            let a = unsafe { cmsBuildTabulatedToneCurve16(std::ptr::null_mut(), 64, t.as_ptr()) };
            let b = unsafe { cmsBuildTabulatedToneCurve16(std::ptr::null_mut(), 64, t.as_ptr()) };
            vec![a, a, b]
        }
    };
    let wp_f = case.wp.map(|p| [p.x, p.y, p.Y]);
    let pr_f = case.prim.map(|t| [t.Red.x, t.Red.y, t.Red.Y, t.Green.x, t.Green.y, t.Green.Y, t.Blue.x, t.Blue.y, t.Blue.Y]);
    let h = unsafe {
        cmsCreateRGBProfileTHR(
            std::ptr::null_mut(),
            wp_f.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            pr_f.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()),
            if cc.is_empty() { std::ptr::null() } else { cc.as_ptr() },
        )
    };
    // Rust curves
    let rc: Vec<ToneCurve> = match case.trc {
        0 => vec![],
        1 => vec![ToneCurve::build_gamma(&ctx, 2.2).unwrap()],
        2 => [1.8, 2.2, 2.4].iter().map(|&g| ToneCurve::build_gamma(&ctx, g).unwrap()).collect(),
        _ => {
            let t: Vec<u16> = (0..64).map(|i| (i * 1040) as u16).collect();
            vec![ToneCurve::build_tabulated16(&ctx, &t).unwrap(), ToneCurve::build_tabulated16(&ctx, &t).unwrap()]
        }
    };
    let tf: Option<[&ToneCurve; 3]> = match case.trc {
        0 => None,
        1 => Some([&rc[0], &rc[0], &rc[0]]),
        2 => Some([&rc[0], &rc[1], &rc[2]]),
        _ => Some([&rc[0], &rc[0], &rc[1]]),
    };
    let r = create_rgb_profile(&ctx, case.wp.as_ref(), case.prim.as_ref(), tf);
    if h.is_null() {
        assert!(r.is_err(), "C failed, Rust succeeded");
    } else {
        let cb = norm(save_profile_to_vec(h));
        assert_eq!(cb, rs_bytes(&r.expect("Rust failed")));
        unsafe { cmsCloseProfile(h) };
    }
    let mut seen = Vec::new();
    for g in cc {
        if !seen.contains(&g) {
            seen.push(g);
            unsafe { cmsFreeToneCurve(g) };
        }
    }
}

#[test]
fn rgb_profile_combinations() {
    let d65 = xy(0.3127, 0.3290);
    let d50 = xy(0.3457, 0.3585);
    let d55 = xy(0.3324, 0.3474);
    let custom = CieXyYTriple { Red: xy(0.68, 0.32), Green: xy(0.265, 0.69), Blue: xy(0.15, 0.06) };
    let singular = CieXyYTriple { Red: xy(0.3, 0.3), Green: xy(0.3, 0.3), Blue: xy(0.3, 0.3) };
    for wp in [None, Some(d65), Some(d50), Some(d55)] {
        for prim in [None, Some(rec709()), Some(custom), Some(singular)] {
            for trc in 0..4u8 {
                run(&Case { wp, prim, trc });
            }
        }
    }
}

#[test]
fn rgb_profile_roundtrip_reopen() {
    let ctx = Context::default();
    let p = create_srgb_profile(&ctx).unwrap();
    let bytes = p.save_to_vec(&FixedClock(DateTime::default())).unwrap();
    let q = Profile::open_mem(&ctx, &bytes).unwrap();
    assert!((q.version() - 4.4).abs() < 1e-9);
}
