//! Differential tests: ink-limiting devicelink and BCHSW abstract profile (cmsvirt.c) against the Rust port.
//! Unit: virt-sampled-clut. Profile bytes compared with the creation date zeroed.
use core::ffi::c_void;

use lcms_core::context::Context;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::sig::ColorSpaceSig;
use lcms_core::types::{CieXyz, DateTime};
use lcms_core::virt::sampled::*;
use lcms_diff::ffi::*;
use proptest::prelude::*;

type H = *mut c_void;

extern "C" {
    fn cmsCreateInkLimitingDeviceLinkTHR(ctx: *mut c_void, cs: u32, limit: f64) -> H;
    fn cmsCreateBCHSWabstractProfileTHR(ctx: *mut c_void, n: u32, b: f64, c: f64, h: f64, s: f64, ts: u32, td: u32) -> H;
    fn cmsWhitePointFromTemp(out: *mut f64, t: f64) -> i32;
    fn ref_InkLimitingSampler(i: *const u16, o: *mut u16, limit: f64) -> i32;
    fn ref_bchswSampler(i: *const u16, o: *mut u16, b: f64, c: f64, h: f64, s: f64, adj: i32, ws: *const f64, wd: *const f64) -> i32;
}

fn norm(mut v: Vec<u8>) -> Vec<u8> {
    v[24..36].fill(0);
    v
}

fn rs_bytes(p: &Profile) -> Vec<u8> {
    norm(p.save_to_vec(&FixedClock(DateTime::default())).unwrap())
}

fn c_bytes(h: H) -> Vec<u8> {
    let v = norm(save_profile_to_vec(h));
    unsafe { cmsCloseProfile(h) };
    v
}

#[test]
fn ink_sampler_matches_c() {
    let ctx_limits = [1.0, 50.0, 100.0, 200.0, 300.0, 400.0, 0.5, 399.9];
    let vals = [0u16, 1, 100, 1000, 16384, 32768, 50000, 65535];
    for &lim in &ctx_limits {
        for &a in &vals { for &b in &vals { for &c in &vals { for &k in &vals {
            let i = [a, b, c, k];
            let mut co = [0u16; 4];
            let mut ro = [0u16; 4];
            unsafe { ref_InkLimitingSampler(i.as_ptr(), co.as_mut_ptr(), lim) };
            ink_limiting_sampler(&i, &mut ro, lim);
            assert_eq!(co, ro, "{i:?} lim {lim}");
        }}}}
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn ink_sampler_random(i in prop::array::uniform4(any::<u16>()), lim in 0.0f64..500.0) {
        let mut co = [0u16; 4];
        let mut ro = [0u16; 4];
        unsafe { ref_InkLimitingSampler(i.as_ptr(), co.as_mut_ptr(), lim) };
        ink_limiting_sampler(&i, &mut ro, lim);
        prop_assert_eq!(co, ro);
    }
}

#[test]
fn ink_profile_bytes_identical() {
    let ctx = Context::default();
    for lim in [100.0, 1.0, 400.0, 250.5, 0.0, -5.0, 1000.0, 399.99] {
        let h = unsafe { cmsCreateInkLimitingDeviceLinkTHR(std::ptr::null_mut(), ColorSpaceSig::CMYK.0, lim) };
        assert!(!h.is_null());
        let cb = c_bytes(h);
        let p = create_ink_limiting_device_link(&ctx, ColorSpaceSig::CMYK, lim).unwrap();
        assert_eq!(cb, rs_bytes(&p), "limit {lim}");
    }
}

#[test]
fn ink_rejects_non_cmyk_like_c() {
    let ctx = Context::default();
    for cs in [ColorSpaceSig::RGB, ColorSpaceSig::GRAY, ColorSpaceSig::LAB, ColorSpaceSig::XYZ] {
        let h = unsafe { cmsCreateInkLimitingDeviceLinkTHR(std::ptr::null_mut(), cs.0, 100.0) };
        assert!(h.is_null());
        assert!(create_ink_limiting_device_link(&ctx, cs, 100.0).is_err());
    }
}

fn wp(t: u32) -> CieXyz {
    let mut a = [0f64; 3];
    assert_ne!(unsafe { cmsWhitePointFromTemp(a.as_mut_ptr(), t as f64) }, 0);
    let xyy = lcms_core::types::CieXyY { x: a[0], y: a[1], Y: a[2] };
    lcms_core::pcs::lab::xyy_to_xyz(&xyy)
}

#[test]
fn bchsw_sampler_matches_c() {
    let (ws, wd) = (wp(5000), wp(6500));
    let vals = [0u16, 1, 500, 8192, 20000, 32768, 40000, 65280, 65535];
    for adj in [false, true] {
        for &(b, c, h, s) in &[(0.0, 1.0, 0.0, 0.0), (5.0, 1.2, 30.0, 10.0), (-10.0, 0.8, -45.0, -5.0), (120.0, 3.0, 400.0, 200.0)] {
            for &x in &vals { for &y in &vals { for &z in &vals {
                let i = [x, y, z];
                let mut co = [0u16; 3];
                let mut ro = [0u16; 3];
                let wsa = [ws.X, ws.Y, ws.Z];
                let wda = [wd.X, wd.Y, wd.Z];
                unsafe { ref_bchswSampler(i.as_ptr(), co.as_mut_ptr(), b, c, h, s, adj as i32, wsa.as_ptr(), wda.as_ptr()) };
                let ba = BchswAdjusts { brightness: b, contrast: c, hue: h, saturation: s, adjust_wp: adj, wp_src: ws, wp_dest: wd };
                bchsw_sampler(&i, &mut ro, &ba);
                assert_eq!(co, ro, "{i:?} adj {adj} {b} {c} {h} {s}");
            }}}
        }
    }
}

#[test]
fn bchsw_profile_bytes_identical() {
    let ctx = Context::default();
    let cases = [
        (9u32, 0.0, 1.0, 0.0, 0.0, 5000u32, 5000u32),
        (11, 5.0, 1.1, 20.0, 8.0, 5000, 6500),
        (17, -3.0, 0.9, -15.0, -2.0, 6500, 4000),
        (2, 0.0, 1.0, 0.0, 0.0, 4000, 25000),
        (33, 10.0, 1.5, 90.0, 30.0, 7000, 7001),
    ];
    for (n, b, c, h, s, ts, td) in cases {
        let hp = unsafe { cmsCreateBCHSWabstractProfileTHR(std::ptr::null_mut(), n, b, c, h, s, ts, td) };
        assert!(!hp.is_null());
        let cb = c_bytes(hp);
        let p = create_bchsw_abstract_profile(&ctx, n, b, c, h, s, ts, td).unwrap();
        assert_eq!(cb, rs_bytes(&p), "case {n} {b} {c} {h} {s} {ts} {td}");
    }
}

#[test]
fn bchsw_bad_temperature_is_err() {
    let ctx = Context::default();
    assert!(create_bchsw_abstract_profile(&ctx, 9, 0.0, 1.0, 0.0, 0.0, 3000, 5000).is_err());
    assert!(create_bchsw_abstract_profile(&ctx, 9, 0.0, 1.0, 0.0, 0.0, 5000, 30000).is_err());
}
