//! Differential tests: lcms_core::wtpnt vs cmswtpnt.c, bit-exact.
use lcms_core::types::{CieXyY, CieXyYTriple, CieXyz, Mat3, Vec3};
use lcms_core::wtpnt;
use lcms_diff as _;
use proptest::prelude::*;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Xyz {
    x: f64,
    y: f64,
    z: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct XyY {
    x: f64,
    y: f64,
    yy: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct XyYTriple {
    r: XyY,
    g: XyY,
    b: XyY,
}
type M = [[f64; 3]; 3];

extern "C" {
    fn cmsD50_XYZ() -> *const Xyz;
    fn cmsD50_xyY() -> *const XyY;
    fn cmsWhitePointFromTemp(wp: *mut XyY, t: f64) -> i32;
    fn cmsTempFromWhitePoint(t: *mut f64, wp: *const XyY) -> i32;
    fn _cmsAdaptationMatrix(r: *mut M, cone: *const M, from: *const Xyz, to: *const Xyz) -> i32;
    fn _cmsBuildRGB2XYZtransferMatrix(r: *mut M, wp: *const XyY, p: *const XyYTriple) -> i32;
    fn cmsAdaptToIlluminant(res: *mut Xyz, src: *const Xyz, ill: *const Xyz, v: *const Xyz) -> i32;
}

fn b(x: f64) -> u64 {
    if x.is_nan() {
        f64::NAN.to_bits()
    } else {
        x.to_bits()
    }
}
fn mb(m: &Mat3) -> Vec<u64> {
    m.0.iter().flat_map(|v| v.0.iter().map(|x| b(*x))).collect()
}
fn cmb(m: &M) -> Vec<u64> {
    m.iter().flatten().map(|x| b(*x)).collect()
}
fn rx(v: &Xyz) -> CieXyz {
    CieXyz { X: v.x, Y: v.y, Z: v.z }
}
fn cx(v: &CieXyz) -> Xyz {
    Xyz { x: v.X, y: v.Y, z: v.Z }
}
fn cy(v: &CieXyY) -> XyY {
    XyY { x: v.x, y: v.y, yy: v.Y }
}

fn f() -> impl Strategy<Value = f64> {
    prop_oneof![
        6 => 0.0f64..1.0,
        1 => -2.0f64..2.0,
        1 => prop::sample::select(vec![0.0, -0.0, 1.0, 0.5, f64::NAN, f64::INFINITY, 1e-12]),
    ]
}

#[test]
fn d50() {
    unsafe {
        let x = *cmsD50_XYZ();
        let r = wtpnt::d50_xyz();
        assert_eq!((b(x.x), b(x.y), b(x.z)), (b(r.X), b(r.Y), b(r.Z)));
        let x = *cmsD50_xyY();
        let r = wtpnt::d50_xyy();
        assert_eq!((b(x.x), b(x.y), b(x.yy)), (b(r.x), b(r.y), b(r.Y)));
    }
}

#[test]
fn temp_exhaustive_integers() {
    for t in 0..=30000 {
        let t = t as f64;
        let mut c = XyY::default();
        let ok = unsafe { cmsWhitePointFromTemp(&mut c, t) };
        match wtpnt::white_point_from_temp(t) {
            Ok(r) => {
                assert_eq!(ok, 1, "{t}");
                assert_eq!((b(c.x), b(c.y), b(c.yy)), (b(r.x), b(r.y), b(r.Y)), "{t}");
                let mut ct = 0.0;
                let ok2 = unsafe { cmsTempFromWhitePoint(&mut ct, &c) };
                match wtpnt::temp_from_white_point(&r) {
                    Some(rt) => {
                        assert_eq!(ok2, 1);
                        assert_eq!(b(ct), b(rt));
                    }
                    None => assert_eq!(ok2, 0),
                }
            }
            Err(_) => assert_eq!(ok, 0, "{t}"),
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100_000))]

    #[test]
    fn temp_float(t in prop_oneof![3900.0f64..25100.0, any::<u64>().prop_map(f64::from_bits)]) {
        let mut c = XyY::default();
        let ok = unsafe { cmsWhitePointFromTemp(&mut c, t) };
        match wtpnt::white_point_from_temp(t) {
            Ok(r) => {
                prop_assert_eq!(ok, 1);
                prop_assert_eq!((b(c.x), b(c.y), b(c.yy)), (b(r.x), b(r.y), b(r.Y)));
            }
            Err(_) => prop_assert_eq!(ok, 0),
        }
    }

    #[test]
    fn temp_from_wp(x in f(), y in f(), yy in f()) {
        let w = CieXyY { x, y, Y: yy };
        let mut ct = 0.0;
        let ok = unsafe { cmsTempFromWhitePoint(&mut ct, &cy(&w)) };
        match wtpnt::temp_from_white_point(&w) {
            Some(r) => { prop_assert_eq!(ok, 1); prop_assert_eq!(b(ct), b(r)); }
            None => prop_assert_eq!(ok, 0),
        }
    }

    #[test]
    fn adaptation(a in [f(), f(), f()], d in [f(), f(), f()], cone in proptest::option::of([[f(), f(), f()], [f(), f(), f()], [f(), f(), f()]])) {
        let from = CieXyz { X: a[0], Y: a[1], Z: a[2] };
        let to = CieXyz { X: d[0], Y: d[1], Z: d[2] };
        let cm = cone.map(|c| Mat3([Vec3(c[0]), Vec3(c[1]), Vec3(c[2])]));
        let mut r: M = [[0.0; 3]; 3];
        let ok = unsafe { _cmsAdaptationMatrix(&mut r, cone.as_ref().map_or(core::ptr::null(), |c| c as *const M), &cx(&from), &cx(&to)) };
        match wtpnt::adaptation_matrix(cm.as_ref(), &from, &to) {
            Some(m) => { prop_assert_eq!(ok, 1); prop_assert_eq!(mb(&m), cmb(&r)); }
            None => prop_assert_eq!(ok, 0),
        }
        // adapt to illuminant
        let v = CieXyz { X: d[2], Y: a[0], Z: a[1] };
        let mut res = Xyz::default();
        let ok = unsafe { cmsAdaptToIlluminant(&mut res, &cx(&from), &cx(&to), &cx(&v)) };
        match wtpnt::adapt_to_illuminant(&from, &to, &v) {
            Some(o) => { prop_assert_eq!(ok, 1); prop_assert_eq!(b(o.X), b(res.x)); prop_assert_eq!(b(o.Y), b(res.y)); prop_assert_eq!(b(o.Z), b(res.z)); let _ = rx(&res); }
            None => prop_assert_eq!(ok, 0),
        }
    }

    #[test]
    fn rgb2xyz(w in [f(), f()], p in [f(), f(), f(), f(), f(), f()]) {
        let wp = CieXyY { x: w[0], y: w[1], Y: 1.0 };
        let tr = CieXyYTriple {
            Red: CieXyY { x: p[0], y: p[1], Y: 1.0 },
            Green: CieXyY { x: p[2], y: p[3], Y: 1.0 },
            Blue: CieXyY { x: p[4], y: p[5], Y: 1.0 },
        };
        let ctr = XyYTriple { r: cy(&tr.Red), g: cy(&tr.Green), b: cy(&tr.Blue) };
        let mut r: M = [[0.0; 3]; 3];
        let ok = unsafe { _cmsBuildRGB2XYZtransferMatrix(&mut r, &cy(&wp), &ctr) };
        match wtpnt::build_rgb2xyz_transfer_matrix(&wp, &tr) {
            Some(m) => { prop_assert_eq!(ok, 1); prop_assert_eq!(mb(&m), cmb(&r)); }
            None => prop_assert_eq!(ok, 0),
        }
    }
}

#[test]
fn rgb2xyz_srgb() {
    let wp = wtpnt::white_point_from_temp(6504.0).unwrap();
    let tr = CieXyYTriple {
        Red: CieXyY { x: 0.64, y: 0.33, Y: 1.0 },
        Green: CieXyY { x: 0.30, y: 0.60, Y: 1.0 },
        Blue: CieXyY { x: 0.15, y: 0.06, Y: 1.0 },
    };
    let ctr = XyYTriple { r: cy(&tr.Red), g: cy(&tr.Green), b: cy(&tr.Blue) };
    let mut r: M = [[0.0; 3]; 3];
    assert_eq!(unsafe { _cmsBuildRGB2XYZtransferMatrix(&mut r, &cy(&wp), &ctr) }, 1);
    assert_eq!(mb(&wtpnt::build_rgb2xyz_transfer_matrix(&wp, &tr).unwrap()), cmb(&r));
}
