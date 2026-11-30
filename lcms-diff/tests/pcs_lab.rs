//! Differential tests: lcms_core::pcs::lab vs C cmspcs.c (public API, bit-exact).
use lcms_core::pcs::lab::*;
use lcms_core::types::{CieLab, CieXyY, CieXyz};
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

extern "C" {
    fn cmsXYZ2xyY(d: *mut CieXyY, s: *const CieXyz);
    fn cmsxyY2XYZ(d: *mut CieXyz, s: *const CieXyY);
    fn cmsXYZ2Lab(w: *const CieXyz, l: *mut CieLab, x: *const CieXyz);
    fn cmsLab2XYZ(w: *const CieXyz, x: *mut CieXyz, l: *const CieLab);
    fn cmsLabEncoded2FloatV2(l: *mut CieLab, w: *const u16);
    fn cmsLabEncoded2Float(l: *mut CieLab, w: *const u16);
    fn cmsFloat2LabEncodedV2(w: *mut u16, l: *const CieLab);
    fn cmsFloat2LabEncoded(w: *mut u16, l: *const CieLab);
    fn cmsFloat2XYZEncoded(w: *mut u16, x: *const CieXyz);
    fn cmsXYZEncoded2Float(x: *mut CieXyz, w: *const u16);
}

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}

/// Bit compare, NaN equal to NaN (payload ignored).
fn same(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
}
fn same_lab(a: &CieLab, b: &CieLab) -> bool {
    same(a.L, b.L) && same(a.a, b.a) && same(a.b, b.b)
}
fn same_xyz(a: &CieXyz, b: &CieXyz) -> bool {
    same(a.X, b.X) && same(a.Y, b.Y) && same(a.Z, b.Z)
}

fn any_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<u64>().prop_map(f64::from_bits),
        -200.0f64..200.0,
        -0.5f64..2.5,
        prop::sample::select(vec![
            0.0,
            -0.0,
            100.0,
            100.39215686274509,
            -128.0,
            127.0,
            127.99609375,
            127.00390625,
            1.999969482421875,
            2.0,
            24.0 / 116.0,
            (24.0f64 / 116.0).powi(3),
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            0.49999999999999994,
            1e-310,
        ]),
    ]
}

fn c_xyz2lab(w: Option<&CieXyz>, x: &CieXyz) -> CieLab {
    let mut l = CieLab::default();
    unsafe { cmsXYZ2Lab(w.map_or(core::ptr::null(), |p| p), &mut l, x) };
    l
}
fn c_lab2xyz(w: Option<&CieXyz>, l: &CieLab) -> CieXyz {
    let mut x = CieXyz::default();
    unsafe { cmsLab2XYZ(w.map_or(core::ptr::null(), |p| p), &mut x, l) };
    x
}

#[test]
fn decode_exhaustive() {
    for v in 0..=65535u16 {
        let w = [v, v, v];
        let mut c = CieLab::default();
        unsafe { cmsLabEncoded2FloatV2(&mut c, w.as_ptr()) };
        assert!(same_lab(&c, &lab_encoded_to_float_v2(&w)), "v2 v={v}");
        unsafe { cmsLabEncoded2Float(&mut c, w.as_ptr()) };
        assert!(same_lab(&c, &lab_encoded_to_float(&w)), "v4 v={v}");
        let mut x = CieXyz::default();
        unsafe { cmsXYZEncoded2Float(&mut x, w.as_ptr()) };
        assert!(same_xyz(&x, &xyz_encoded_to_float(&w)), "xyz v={v}");
    }
}

#[test]
fn roundtrip_exhaustive() {
    for v in 0..=65535u16 {
        let w = [v, v, v];
        let l4 = lab_encoded_to_float(&w);
        let l2 = lab_encoded_to_float_v2(&w);
        let x = xyz_encoded_to_float(&w);
        let (mut c4, mut c2, mut cx) = ([0u16; 3], [0u16; 3], [0u16; 3]);
        unsafe {
            cmsFloat2LabEncoded(c4.as_mut_ptr(), &l4);
            cmsFloat2LabEncodedV2(c2.as_mut_ptr(), &l2);
            cmsFloat2XYZEncoded(cx.as_mut_ptr(), &x);
        }
        assert_eq!(c4, float_to_lab_encoded(&l4), "v4 {v}");
        assert_eq!(c2, float_to_lab_encoded_v2(&l2), "v2 {v}");
        assert_eq!(cx, float_to_xyz_encoded(&x), "xyz {v}");
    }
}

#[test]
fn encode_sweep() {
    // fine sweep across the whole clamp/rounding domain, incl. half-way points
    let mut i = -1400i32;
    while i <= 1400 {
        let v = i as f64 / 10.0 * 0.999_97 + 0.00001 * (i as f64);
        for &(l, a, b) in &[(v, v, v), (v + 0.0007, -v, v * 0.5)] {
            let lab = CieLab { L: l, a, b };
            let (mut c4, mut c2) = ([0u16; 3], [0u16; 3]);
            unsafe {
                cmsFloat2LabEncoded(c4.as_mut_ptr(), &lab);
                cmsFloat2LabEncodedV2(c2.as_mut_ptr(), &lab);
            }
            assert_eq!(c4, float_to_lab_encoded(&lab), "{lab:?}");
            assert_eq!(c2, float_to_lab_encoded_v2(&lab), "{lab:?}");
        }
        i += 1;
    }
    for k in 0..=65535u32 {
        for (d, off) in [(655.35, 0.5), (652.8, 0.5), (257.0, 0.5), (256.0, 0.5)] {
            let base = (k as f64 + off) / d;
            for v in
                [base, f64::from_bits(base.to_bits() + 1), f64::from_bits(base.to_bits() - 1), base - 128.0]
            {
                let lab = CieLab { L: v, a: v, b: v };
                let (mut c4, mut c2) = ([0u16; 3], [0u16; 3]);
                unsafe {
                    cmsFloat2LabEncoded(c4.as_mut_ptr(), &lab);
                    cmsFloat2LabEncodedV2(c2.as_mut_ptr(), &lab);
                }
                assert_eq!(c4, float_to_lab_encoded(&lab), "{lab:?}");
                assert_eq!(c2, float_to_lab_encoded_v2(&lab), "{lab:?}");
            }
        }
    }
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn encode_lab(l in any_f64(), a in any_f64(), b in any_f64()) {
        let lab = CieLab { L: l, a, b };
        let (mut c4, mut c2) = ([0u16; 3], [0u16; 3]);
        unsafe {
            cmsFloat2LabEncoded(c4.as_mut_ptr(), &lab);
            cmsFloat2LabEncodedV2(c2.as_mut_ptr(), &lab);
        }
        prop_assert_eq!(c4, float_to_lab_encoded(&lab));
        prop_assert_eq!(c2, float_to_lab_encoded_v2(&lab));
    }

    #[test]
    fn encode_xyz(x in any_f64(), y in any_f64(), z in any_f64()) {
        let v = CieXyz { X: x, Y: y, Z: z };
        let mut c = [0u16; 3];
        unsafe { cmsFloat2XYZEncoded(c.as_mut_ptr(), &v) };
        prop_assert_eq!(c, float_to_xyz_encoded(&v));
    }

    #[test]
    fn xyz_lab(x in any_f64(), y in any_f64(), z in any_f64(), custom in any::<bool>()) {
        let v = CieXyz { X: x, Y: y, Z: z };
        let w = CieXyz { X: 0.9505, Y: 1.0, Z: 1.089 };
        let wp = if custom { Some(&w) } else { None };
        let c = c_xyz2lab(wp, &v);
        let r = xyz_to_lab(wp, &v);
        prop_assert!(same_lab(&c, &r), "{c:?} vs {r:?}");
        let lab = CieLab { L: x, a: y, b: z };
        let cx = c_lab2xyz(wp, &lab);
        let rx = lab_to_xyz(wp, &lab);
        prop_assert!(same_xyz(&cx, &rx), "{cx:?} vs {rx:?}");
    }

    #[test]
    fn xyz_lab_realistic(x in -0.2f64..2.0, y in -0.2f64..2.0, z in -0.2f64..2.0) {
        let v = CieXyz { X: x, Y: y, Z: z };
        prop_assert!(same_lab(&c_xyz2lab(None, &v), &xyz_to_lab(None, &v)));
        let lab = CieLab { L: x * 60.0, a: y * 100.0, b: z * 100.0 };
        prop_assert!(same_xyz(&c_lab2xyz(None, &lab), &lab_to_xyz(None, &lab)));
    }

    #[test]
    fn xyy(x in any_f64(), y in any_f64(), z in any_f64()) {
        let v = CieXyz { X: x, Y: y, Z: z };
        let mut c = CieXyY::default();
        unsafe { cmsXYZ2xyY(&mut c, &v) };
        let r = xyz_to_xyy(&v);
        prop_assert!(same(c.x, r.x) && same(c.y, r.y) && same(c.Y, r.Y));
        let s = CieXyY { x, y, Y: z };
        let mut cx = CieXyz::default();
        unsafe { cmsxyY2XYZ(&mut cx, &s) };
        prop_assert!(same_xyz(&cx, &xyy_to_xyz(&s)));
    }
}
