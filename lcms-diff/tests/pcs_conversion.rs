//! Differential tests for pcs-conversion (`lcms_core::intents::pcs`) against src/cmscnvrt.c, bit-exact.
//! The static C helpers are reached through `c/shim_cnvrt.c`. `ComputeConversion` runs on real C profiles; the
//! Rust side reads the profile data (white point, CHAD, black points) through the exported C readers.
#![allow(non_snake_case)]
use core::ffi::c_void;
use lcms_core::intents::pcs::*;
use lcms_core::lut::{Pipeline, StageData};
use lcms_core::sig::ColorSpaceSig;
use lcms_core::types::{CieXyz, Mat3, Vec3, D50_XYZ};
use lcms_core::wtpnt::adaptation_matrix;
use lcms_diff as _;
use proptest::prelude::*;

type M = [[f64; 3]; 3];
type V = [f64; 3];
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

extern "C" {
    fn ref_pcs_bpc(i: *const Xyz, o: *const Xyz, m: *mut M, off: *mut V);
    fn ref_pcs_chad2temp(m: *const M) -> f64;
    fn ref_pcs_temp2chad(m: *mut M, t: f64) -> i32;
    fn ref_pcs_abs_intent(s: f64, wi: *const Xyz, ci: *const M, wo: *const Xyz, co: *const M, m: *mut M) -> i32;
    fn ref_pcs_is_empty_layer(m: *mut M, off: *mut V) -> i32;
    fn ref_pcs_compute_conversion(i: u32, h: *const *mut c_void, intent: u32, bpc: i32, s: f64, m: *mut M, off: *mut V)
        -> i32;
    fn ref_pcs_add_conversion(i: u32, o: u32, m: *mut M, off: *mut V, types: *mut u32, md: *mut f64, od: *mut f64) -> i32;
    fn _cmsReadMediaWhitePoint(x: *mut Xyz, h: *mut c_void) -> i32;
    fn _cmsReadCHAD(m: *mut M, h: *mut c_void) -> i32;
    fn cmsDetectBlackPoint(x: *mut Xyz, h: *mut c_void, intent: u32, flags: u32) -> i32;
    fn cmsDetectDestinationBlackPoint(x: *mut Xyz, h: *mut c_void, intent: u32, flags: u32) -> i32;
    fn cmsCreateRGBProfile(wp: *const XyY, prim: *const XyYTriple, curves: *const *mut c_void) -> *mut c_void;
    fn cmsCreate_sRGBProfile() -> *mut c_void;
    fn cmsCreateLab4Profile(wp: *const XyY) -> *mut c_void;
    fn cmsCreateXYZProfile() -> *mut c_void;
    fn cmsCreateGrayProfile(wp: *const XyY, curve: *mut c_void) -> *mut c_void;
    fn cmsBuildGamma(ctx: *mut c_void, g: f64) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsSetProfileVersion(h: *mut c_void, v: f64);
    fn cmsCloseProfile(h: *mut c_void) -> i32;
}

fn to_m(m: &Mat3) -> M {
    [m.0[0].0, m.0[1].0, m.0[2].0]
}
fn from_m(m: &M) -> Mat3 {
    Mat3([Vec3(m[0]), Vec3(m[1]), Vec3(m[2])])
}
fn xyz(x: &CieXyz) -> Xyz {
    Xyz { x: x.X, y: x.Y, z: x.Z }
}
fn mb(m: &M) -> [u64; 9] {
    let mut r = [0; 9];
    for i in 0..9 {
        r[i] = m[i / 3][i % 3].to_bits();
    }
    r
}
fn vb(v: &V) -> [u64; 3] {
    [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()]
}

fn xyz_strat() -> impl Strategy<Value = CieXyz> {
    prop_oneof![
        (0.0f64..1.2, 0.0f64..1.2, 0.0f64..1.2).prop_map(|(x, y, z)| CieXyz { X: x, Y: y, Z: z }),
        (0.0f64..0.05, 0.0f64..0.05, 0.0f64..0.05).prop_map(|(x, y, z)| CieXyz { X: x, Y: y, Z: z }),
        Just(D50_XYZ),
        Just(CieXyz { X: 0.0, Y: 0.0, Z: 0.0 }),
        (-1e-9f64..1e-9, -1e-9f64..1e-9, -1e-9f64..1e-9).prop_map(|(x, y, z)| CieXyz {
            X: D50_XYZ.X + x,
            Y: D50_XYZ.Y + y,
            Z: D50_XYZ.Z + z
        }),
    ]
}

/// A chromatic adaptation matrix from a random white point to D50, plus a few special matrices.
fn chad_strat() -> impl Strategy<Value = Mat3> {
    prop_oneof![
        4 => (0.8f64..1.1, 0.8f64..1.1, 0.6f64..1.2).prop_filter_map("singular", |(x, y, z)| {
            adaptation_matrix(None, &CieXyz { X: x, Y: y, Z: z }, &D50_XYZ)
        }),
        1 => Just(Mat3::identity()),
        1 => Just(Mat3::default()),
        1 => (-2.0f64..2.0, -2.0f64..2.0, -2.0f64..2.0, -2.0f64..2.0, -2.0f64..2.0, -2.0f64..2.0, -2.0f64..2.0, -2.0f64..2.0, -2.0f64..2.0)
            .prop_map(|(a, b, c, d, e, f, g, h, i)| Mat3([Vec3([a, b, c]), Vec3([d, e, f]), Vec3([g, h, i])])),
    ]
}

/// D50..D75-ish white points and tinted ones, so that CHAD2Temp gets values on both sides of the valid range.
fn wp_strat() -> impl Strategy<Value = CieXyz> {
    prop_oneof![
        Just(D50_XYZ),
        (0.9f64..1.1).prop_map(|k| CieXyz { X: D50_XYZ.X * k, Y: D50_XYZ.Y, Z: D50_XYZ.Z / k }),
        (0.8f64..1.1, 0.9f64..1.0, 0.5f64..1.2).prop_map(|(x, y, z)| CieXyz { X: x, Y: y, Z: z }),
    ]
}

/// True when C would take the undefined path of `Temp2CHAD` (uninitialised chromaticity after a failed
/// `cmsWhitePointFromTemp`); the Rust port deliberately returns failure there (DIVERGENCE(pcs-conversion)).
fn c_reads_garbage(state: f64, ci: &Mat3, co: &Mat3) -> bool {
    if state == 0.0 || state == 1.0 {
        return false;
    }
    let (ts, td) = (chad2temp(ci), chad2temp(co));
    if ts < 0.0 || td < 0.0 {
        return false;
    }
    let t = (1.0 - state) * td + state * ts;
    !(t >= 4000.0 && t <= 25000.0)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn bpc(i in xyz_strat(), o in xyz_strat()) {
        let (m, off) = compute_black_point_compensation(&i, &o);
        let (ci, co) = (xyz(&i), xyz(&o));
        let mut cm: M = [[7.0; 3]; 3];
        let mut coff: V = [7.0; 3];
        unsafe { ref_pcs_bpc(&ci, &co, &mut cm, &mut coff) };
        prop_assert_eq!(mb(&to_m(&m)), mb(&cm));
        prop_assert_eq!(vb(&off.0), vb(&coff));
    }

    #[test]
    fn chad2temp_matches(c in chad_strat()) {
        let r = chad2temp(&c);
        let cm = to_m(&c);
        let cr = unsafe { ref_pcs_chad2temp(&cm) };
        prop_assert_eq!(r.to_bits(), cr.to_bits());
    }

    #[test]
    fn temp2chad_matches(t in prop_oneof![3500.0f64..26000.0, 4000.0f64..25000.0]) {
        let mut cm: M = [[0.0; 3]; 3];
        let ok = unsafe { ref_pcs_temp2chad(&mut cm, t) };
        let r = temp2chad(t);
        if ok == 0 {
            prop_assert!(r.is_none());
        } else {
            prop_assert_eq!(r.map(|m| mb(&to_m(&m))), Some(mb(&cm)));
        }
    }

    #[test]
    fn absolute_intent(
        state in prop_oneof![Just(0.0f64), Just(1.0), Just(0.25), Just(0.5), Just(0.999), 0.0f64..1.0],
        wi in wp_strat(), wo in wp_strat(), ci in chad_strat(), co in chad_strat(),
        same_chad in any::<bool>(), same_wp in any::<bool>()
    ) {
        let co = if same_chad { ci } else { co };
        let wo = if same_wp { wi } else { wo };
        if Mat3::inverse(&ci).is_some() && c_reads_garbage(state, &ci, &co) && !(Mat3::is_identity(&Mat3([
            Vec3([wi.X / wo.X, 0.0, 0.0]), Vec3([0.0, wi.Y / wo.Y, 0.0]), Vec3([0.0, 0.0, wi.Z / wo.Z])])) &&
            (chad2temp(&ci) - chad2temp(&co)).abs() < 0.01) {
            return Ok(());
        }
        let r = compute_absolute_intent(state, &wi, &ci, &wo, &co);
        let (cwi, cwo, cci, cco) = (xyz(&wi), xyz(&wo), to_m(&ci), to_m(&co));
        let mut cm: M = [[0.0; 3]; 3];
        let ok = unsafe { ref_pcs_abs_intent(state, &cwi, &cci, &cwo, &cco, &mut cm) };
        prop_assert_eq!(r.is_some(), ok != 0);
        if let Some(m) = r {
            prop_assert_eq!(mb(&to_m(&m)), mb(&cm));
        }
    }

    #[test]
    fn empty_layer(
        d in prop::collection::vec(prop_oneof![-0.0005f64..0.0005, -0.003f64..0.003, Just(0.0)], 12),
    ) {
        let mut cm: M = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        for i in 0..9 { cm[i / 3][i % 3] += d[i]; }
        let mut coff: V = [d[9], d[10], d[11]];
        let r = is_empty_layer(&from_m(&cm), &Vec3(coff));
        let c = unsafe { ref_pcs_is_empty_layer(&mut cm, &mut coff) };
        prop_assert_eq!(r, c != 0);
    }
}

#[test]
fn empty_layer_threshold_edges() {
    // total deviation around 0.002 in steps of 1 ulp-ish
    for k in [0.0019999f64, 0.00199999, 0.002, 0.0020001, 0.00200001, 0.0019999999999999, 0.0020000000000001] {
        let mut cm: M = [[1.0 + k, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let mut coff: V = [0.0; 3];
        let r = is_empty_layer(&from_m(&cm), &Vec3(coff));
        let c = unsafe { ref_pcs_is_empty_layer(&mut cm, &mut coff) };
        assert_eq!(r, c != 0, "k = {k}");
        let mut cm: M = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let mut coff: V = [0.0, k, 0.0];
        let r = is_empty_layer(&from_m(&cm), &Vec3(coff));
        let c = unsafe { ref_pcs_is_empty_layer(&mut cm, &mut coff) };
        assert_eq!(r, c != 0, "off k = {k}");
    }
}

const CS_LIST: [ColorSpaceSig; 5] =
    [ColorSpaceSig::XYZ, ColorSpaceSig::LAB, ColorSpaceSig::RGB, ColorSpaceSig::CMYK, ColorSpaceSig::GRAY];

#[test]
fn add_conversion_all_pairs() {
    let ms: Vec<(Mat3, Vec3)> = vec![
        (Mat3::identity(), Vec3([0.0; 3])),
        (Mat3([Vec3([1.2, 0.0, 0.0]), Vec3([0.0, 0.9, 0.0]), Vec3([0.0, 0.0, 0.8])]), Vec3([0.001, -0.002, 0.003])),
        (Mat3::identity(), Vec3([0.0005, 0.0, 0.0])),
        (Mat3([Vec3([1.0005, 0.0, 0.0]), Vec3([0.0, 1.0, 0.0]), Vec3([0.0, 0.0, 1.0])]), Vec3([0.0; 3])),
    ];
    for (m, off) in &ms {
        for &a in &CS_LIST {
            for &b in &CS_LIST {
                let mut p = Pipeline::new(3, 3).unwrap();
                let r = add_conversion(&mut p, a, b, m, off);
                let (mut cm, mut co) = (to_m(m), off.0);
                let mut types = [0u32; 4];
                let mut md = [0.0f64; 9];
                let mut od = [0.0f64; 3];
                let n = unsafe { ref_pcs_add_conversion(a.0, b.0, &mut cm, &mut co, types.as_mut_ptr(), md.as_mut_ptr(), od.as_mut_ptr()) };
                if n < 0 {
                    assert!(r.is_err(), "{a:?}->{b:?}");
                    continue;
                }
                assert!(r.is_ok(), "{a:?}->{b:?}");
                assert_eq!(p.stage_count() as i32, n, "{a:?}->{b:?}");
                for (k, s) in p.stages().iter().enumerate() {
                    assert_eq!(s.ty.0, types[k], "{a:?}->{b:?} stage {k}");
                    if let StageData::Matrix { coeffs, offset } = &s.data {
                        let rb: Vec<u64> = coeffs.iter().map(|x| x.to_bits()).collect();
                        let cb: Vec<u64> = md.iter().map(|x| x.to_bits()).collect();
                        assert_eq!(rb, cb);
                        let ro: Vec<u64> = offset.as_ref().unwrap().iter().map(|x| x.to_bits()).collect();
                        let co: Vec<u64> = od.iter().map(|x| x.to_bits()).collect();
                        assert_eq!(ro, co);
                    }
                }
            }
        }
    }
}

/// `ConversionProfile` backed by a C profile handle.
struct CProf(*mut c_void);
impl ConversionProfile for CProf {
    fn media_white_point(&self) -> Option<CieXyz> {
        let mut x = Xyz::default();
        (unsafe { _cmsReadMediaWhitePoint(&mut x, self.0) } != 0).then(|| CieXyz { X: x.x, Y: x.y, Z: x.z })
    }
    fn chad(&self) -> Option<Mat3> {
        let mut m: M = [[0.0; 3]; 3];
        (unsafe { _cmsReadCHAD(&mut m, self.0) } != 0).then(|| from_m(&m))
    }
    fn detect_black_point(&self, intent: u32, flags: u32) -> CieXyz {
        let mut x = Xyz::default();
        unsafe { cmsDetectBlackPoint(&mut x, self.0, intent, flags) };
        CieXyz { X: x.x, Y: x.y, Z: x.z }
    }
    fn detect_destination_black_point(&self, intent: u32, flags: u32) -> CieXyz {
        let mut x = Xyz::default();
        unsafe { cmsDetectDestinationBlackPoint(&mut x, self.0, intent, flags) };
        CieXyz { X: x.x, Y: x.y, Z: x.z }
    }
}

fn make_profiles() -> Vec<*mut c_void> {
    unsafe {
        let mut v = vec![cmsCreate_sRGBProfile(), cmsCreateLab4Profile(std::ptr::null()), cmsCreateXYZProfile()];
        let prim = XyYTriple {
            r: XyY { x: 0.64, y: 0.33, yy: 1.0 },
            g: XyY { x: 0.21, y: 0.71, yy: 1.0 },
            b: XyY { x: 0.15, y: 0.06, yy: 1.0 },
        };
        let g22 = cmsBuildGamma(std::ptr::null_mut(), 2.2);
        let curves = [g22, g22, g22];
        for (x, y) in [(0.3127, 0.3290), (0.3457, 0.3585), (0.3333, 0.3333), (0.4476, 0.4074), (0.2848, 0.2932)] {
            let wp = XyY { x, y, yy: 1.0 };
            v.push(cmsCreateRGBProfile(&wp, &prim, curves.as_ptr()));
        }
        // V2 RGB profile: its perceptual black point differs from the V4 ones.
        let wp2 = XyY { x: 0.3457, y: 0.3585, yy: 1.0 };
        let p2 = cmsCreateRGBProfile(&wp2, &prim, curves.as_ptr());
        cmsSetProfileVersion(p2, 2.1);
        v.push(p2);
        let g18 = cmsBuildGamma(std::ptr::null_mut(), 1.8);
        let wp = XyY { x: 0.3457, y: 0.3585, yy: 1.0 };
        v.push(cmsCreateGrayProfile(&wp, g18));
        cmsFreeToneCurve(g22);
        cmsFreeToneCurve(g18);
        v
    }
}

#[test]
fn compute_conversion_on_profiles() {
    let profs = make_profiles();
    assert!(profs.iter().all(|p| !p.is_null()));
    let wrapped: Vec<CProf> = profs.iter().map(|&p| CProf(p)).collect();
    let mut checked = 0;
    let mut offsets = 0;
    for a in 0..profs.len() {
        for b in 0..profs.len() {
            let pair = [&wrapped[a], &wrapped[b]];
            let cpair = [profs[a], profs[b]];
            for intent in 0u32..4 {
                for bpc in [false, true] {
                    for state in [0.0f64, 0.25, 0.5, 0.999, 1.0] {
                        if intent == 3 {
                            let (ci, co) = (wrapped[a].chad().unwrap(), wrapped[b].chad().unwrap());
                            if Mat3::inverse(&ci).is_some() && c_reads_garbage(state, &ci, &co) {
                                let wi = wrapped[a].media_white_point().unwrap();
                                let wo = wrapped[b].media_white_point().unwrap();
                                let sc = Mat3([Vec3([wi.X / wo.X, 0.0, 0.0]), Vec3([0.0, wi.Y / wo.Y, 0.0]), Vec3([0.0, 0.0, wi.Z / wo.Z])]);
                                if !(Mat3::is_identity(&sc) && (chad2temp(&ci) - chad2temp(&co)).abs() < 0.01) {
                                    continue;
                                }
                            }
                        }
                        let r = compute_conversion(1, &pair, intent, bpc, state);
                        let mut cm: M = [[0.0; 3]; 3];
                        let mut co: V = [0.0; 3];
                        let ok = unsafe { ref_pcs_compute_conversion(1, cpair.as_ptr(), intent, bpc as i32, state, &mut cm, &mut co) };
                        assert_eq!(r.is_some(), ok != 0, "{a}->{b} i{intent} bpc{bpc} s{state}");
                        if let Some((m, off)) = r {
                            assert_eq!(mb(&to_m(&m)), mb(&cm), "{a}->{b} i{intent} bpc{bpc} s{state}");
                            assert_eq!(vb(&off.0), vb(&co), "{a}->{b} i{intent} bpc{bpc} s{state}");
                            if co != [0.0; 3] {
                                offsets += 1;
                            }
                        }
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 1000);
    // The generated profiles are matrix-shapers with zero detected black points, so the BPC offset path is
    // covered through `bpc` above and the mock unit test in pcs.rs rather than through real profiles.
    let _ = offsets;
    for p in profs {
        unsafe { cmsCloseProfile(p) };
    }
}
