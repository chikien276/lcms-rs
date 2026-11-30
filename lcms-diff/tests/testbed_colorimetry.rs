//! Differential tests for the testbed colorimetry checks (unit `test-colorimetry`).
//!
//! Replays the loops of `CheckLab2LCh`, `CheckLab2XYZ`, `CheckLab2xyY`, `CheckLabV2encoding`,
//! `CheckLabV4encoding` and `CheckTemp2CHRM` on both implementations and compares every
//! intermediate and final value bit for bit.
use lcms_core::pcs::delta::{delta_e, lab_to_lch, lch_to_lab};
use lcms_core::pcs::lab::*;
use lcms_core::types::{CieLCh, CieLab, CieXyY, CieXyz};
use lcms_core::wtpnt::{temp_from_white_point, white_point_from_temp};
use lcms_diff as _;

extern "C" {
    fn cmsLab2LCh(l: *mut CieLCh, s: *const CieLab);
    fn cmsLCh2Lab(l: *mut CieLab, s: *const CieLCh);
    fn cmsDeltaE(a: *const CieLab, b: *const CieLab) -> f64;
    fn cmsXYZ2xyY(d: *mut CieXyY, s: *const CieXyz);
    fn cmsxyY2XYZ(d: *mut CieXyz, s: *const CieXyY);
    fn cmsXYZ2Lab(w: *const CieXyz, l: *mut CieLab, x: *const CieXyz);
    fn cmsLab2XYZ(w: *const CieXyz, x: *mut CieXyz, l: *const CieLab);
    fn cmsLabEncoded2FloatV2(l: *mut CieLab, w: *const u16);
    fn cmsLabEncoded2Float(l: *mut CieLab, w: *const u16);
    fn cmsFloat2LabEncodedV2(w: *mut u16, l: *const CieLab);
    fn cmsFloat2LabEncoded(w: *mut u16, l: *const CieLab);
    fn cmsWhitePointFromTemp(w: *mut CieXyY, t: f64) -> i32;
    fn cmsTempFromWhitePoint(t: *mut f64, w: *const CieXyY) -> i32;
}

fn same(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
}
fn same_lab(a: &CieLab, b: &CieLab) -> bool {
    same(a.L, b.L) && same(a.a, b.a) && same(a.b, b.b)
}
fn same_xyz(a: &CieXyz, b: &CieXyz) -> bool {
    same(a.X, b.X) && same(a.Y, b.Y) && same(a.Z, b.Z)
}
fn same_xyy(a: &CieXyY, b: &CieXyY) -> bool {
    same(a.x, b.x) && same(a.y, b.y) && same(a.Y, b.Y)
}

fn grid() -> impl Iterator<Item = CieLab> {
    (0..=100).step_by(10).flat_map(|l| {
        (-128..=128).step_by(8).flat_map(move |a| {
            (-128..=128).step_by(8).map(move |b| CieLab { L: l as f64, a: a as f64, b: b as f64 })
        })
    })
}

fn c_delta(a: &CieLab, b: &CieLab) -> f64 {
    unsafe { cmsDeltaE(a, b) }
}

#[test]
fn lab2lch_roundtrip_matches_c() {
    for lab in grid() {
        let rl = lab_to_lch(&lab);
        let rb = lch_to_lab(&rl);
        let (mut cl, mut cb) = (CieLCh::default(), CieLab::default());
        unsafe {
            cmsLab2LCh(&mut cl, &lab);
            cmsLCh2Lab(&mut cb, &cl);
        }
        assert!(same(rl.L, cl.L) && same(rl.C, cl.C) && same(rl.h, cl.h), "LCh {lab:?}");
        assert!(same_lab(&rb, &cb), "Lab {lab:?}");
        assert!(same(delta_e(&lab, &rb), c_delta(&lab, &cb)));
    }
}

#[test]
fn lab2xyz_and_xyy_roundtrip_matches_c() {
    for lab in grid() {
        let x = lab_to_xyz(None, &lab);
        let r1 = xyz_to_lab(None, &x);
        let ry = xyz_to_xyy(&x);
        let rx = xyy_to_xyz(&ry);
        let r2 = xyz_to_lab(None, &rx);

        let mut cx = CieXyz::default();
        let mut c1 = CieLab::default();
        let mut cy = CieXyY::default();
        let mut cx2 = CieXyz::default();
        let mut c2 = CieLab::default();
        unsafe {
            cmsLab2XYZ(core::ptr::null(), &mut cx, &lab);
            cmsXYZ2Lab(core::ptr::null(), &mut c1, &cx);
            cmsXYZ2xyY(&mut cy, &cx);
            cmsxyY2XYZ(&mut cx2, &cy);
            cmsXYZ2Lab(core::ptr::null(), &mut c2, &cx2);
        }
        assert!(same_xyz(&x, &cx), "XYZ {lab:?}");
        assert!(same_lab(&r1, &c1), "Lab2XYZ back {lab:?}");
        assert!(same_xyy(&ry, &cy), "xyY {lab:?}");
        assert!(same_xyz(&rx, &cx2), "XYZ from xyY {lab:?}");
        assert!(same_lab(&r2, &c2), "Lab via xyY {lab:?}");
        assert!(same(delta_e(&lab, &r2), c_delta(&lab, &c2)));
    }
}

#[test]
fn lab_encoding_roundtrips_match_c() {
    for j in 0..=65535u32 {
        let w = [j as u16; 3];
        let (mut c2, mut c4) = (CieLab::default(), CieLab::default());
        let (mut a2, mut a4) = ([0u16; 3], [0u16; 3]);
        unsafe {
            cmsLabEncoded2FloatV2(&mut c2, w.as_ptr());
            cmsFloat2LabEncodedV2(a2.as_mut_ptr(), &c2);
            cmsLabEncoded2Float(&mut c4, w.as_ptr());
            cmsFloat2LabEncoded(a4.as_mut_ptr(), &c4);
        }
        let r2 = lab_encoded_to_float_v2(&w);
        let r4 = lab_encoded_to_float(&w);
        assert!(same_lab(&r2, &c2), "v2 decode {j}");
        assert!(same_lab(&r4, &c4), "v4 decode {j}");
        assert_eq!(float_to_lab_encoded_v2(&r2), a2, "v2 encode {j}");
        assert_eq!(float_to_lab_encoded(&r4), a4, "v4 encode {j}");
    }
}

#[test]
fn temp_roundtrip_matches_c() {
    for j in 4000..25000 {
        let r = white_point_from_temp(j as f64).unwrap();
        let mut c = CieXyY::default();
        assert_ne!(unsafe { cmsWhitePointFromTemp(&mut c, j as f64) }, 0);
        assert!(same_xyy(&r, &c), "white point {j}");
        let rv = temp_from_white_point(&r);
        let mut cv = 0.0f64;
        let ok = unsafe { cmsTempFromWhitePoint(&mut cv, &c) };
        assert_eq!(rv.is_some(), ok != 0, "ok flag {j}");
        if let Some(rv) = rv {
            assert!(same(rv, cv), "temp {j}: {rv} vs {cv}");
        }
    }
}
