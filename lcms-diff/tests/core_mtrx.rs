//! Differential tests: lcms_core::mtrx vs cmsmtrx.c (exported _cmsVEC3*/_cmsMAT3*), bit-exact.
use lcms_core::types::{Mat3, Vec3};
use lcms_diff as _; // links the C reference
use proptest::prelude::*;

type V = [f64; 3];
type M = [[f64; 3]; 3];

extern "C" {
    fn _cmsVEC3init(r: *mut V, x: f64, y: f64, z: f64);
    fn _cmsVEC3minus(r: *mut V, a: *const V, b: *const V);
    fn _cmsVEC3cross(r: *mut V, a: *const V, b: *const V);
    fn _cmsVEC3dot(a: *const V, b: *const V) -> f64;
    fn _cmsVEC3length(a: *const V) -> f64;
    fn _cmsVEC3distance(a: *const V, b: *const V) -> f64;
    fn _cmsMAT3identity(a: *mut M);
    fn _cmsMAT3isIdentity(a: *const M) -> i32;
    fn _cmsMAT3per(r: *mut M, a: *const M, b: *const M);
    fn _cmsMAT3inverse(a: *const M, b: *mut M) -> i32;
    fn _cmsMAT3solve(x: *mut V, a: *mut M, b: *mut V) -> i32;
    fn _cmsMAT3eval(r: *mut V, a: *const M, v: *const V);
}

/// Bit pattern, with every NaN canonicalised (NaN sign/payload is operand-order dependent hardware noise).
fn b1(x: f64) -> u64 {
    // Integer test, not `x.is_nan()`: LLVM treats NaN payloads as unspecified and may fold
    // `if x.is_nan() { NAN } else { x }` to `x`, which silently drops the canonicalization once `sqrt` is a
    // visible libm call (feature `system-libm`).
    let u = x.to_bits();
    if (u & 0x7ff0_0000_0000_0000) == 0x7ff0_0000_0000_0000 && (u & 0x000f_ffff_ffff_ffff) != 0 {
        f64::NAN.to_bits()
    } else {
        u
    }
}
fn bits(v: &[f64]) -> Vec<u64> {
    v.iter().map(|x| b1(*x)).collect()
}
fn mflat(m: &M) -> Vec<f64> {
    m.iter().flatten().copied().collect()
}
fn to_m(m: &Mat3) -> M {
    [m.0[0].0, m.0[1].0, m.0[2].0]
}
fn from_m(m: &M) -> Mat3 {
    Mat3([Vec3(m[0]), Vec3(m[1]), Vec3(m[2])])
}

fn f() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => -1.0f64..1.0,
        2 => -100.0f64..100.0,
        1 => any::<u64>().prop_map(f64::from_bits),
        1 => prop::sample::select(vec![0.0, -0.0, 1.0, -1.0, 1e150, -1e150, 1e-310, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1.0 / 65535.0]),
    ]
}
fn v() -> impl Strategy<Value = V> {
    [f(), f(), f()]
}
fn m() -> impl Strategy<Value = M> {
    [v(), v(), v()]
}
/// near-identity / near-singular-ish matrices to exercise isIdentity and the det tolerance
fn m_near() -> impl Strategy<Value = M> {
    prop_oneof![
        m(),
        prop::array::uniform9(-3e-5f64..3e-5).prop_map(|d| [
            [1.0 + d[0], d[1], d[2]],
            [d[3], 1.0 + d[4], d[5]],
            [d[6], d[7], 1.0 + d[8]]
        ]),
        prop::array::uniform9(-0.1f64..0.1).prop_map(|d| [
            [d[0], d[1], d[2]],
            [d[3], d[4], d[5]],
            [d[6], d[7], d[8]]
        ]),
    ]
}

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}

#[test]
fn identity_and_init() {
    let mut c: M = [[9.0; 3]; 3];
    unsafe { _cmsMAT3identity(&mut c) };
    assert_eq!(bits(&mflat(&c)), bits(&mflat(&to_m(&Mat3::identity()))));
    let mut r: V = [0.0; 3];
    unsafe { _cmsVEC3init(&mut r, 1.5, -0.0, 3.0) };
    assert_eq!(bits(&r), bits(&Vec3::init(1.5, -0.0, 3.0).0));
}

proptest! {
    #![proptest_config(cfg())]

    #[test]
    fn vec_ops(a in v(), b in v()) {
        let mut r: V = [0.0; 3];
        unsafe { _cmsVEC3minus(&mut r, &a, &b) };
        prop_assert_eq!(bits(&r), bits(&Vec3::minus(&Vec3(a), &Vec3(b)).0));
        unsafe { _cmsVEC3cross(&mut r, &a, &b) };
        prop_assert_eq!(bits(&r), bits(&Vec3::cross(&Vec3(a), &Vec3(b)).0));
        prop_assert_eq!(b1(unsafe { _cmsVEC3dot(&a, &b) }), b1(Vec3::dot(&Vec3(a), &Vec3(b))));
        prop_assert_eq!(b1(unsafe { _cmsVEC3length(&a) }), b1(Vec3::length(&Vec3(a))));
        prop_assert_eq!(b1(unsafe { _cmsVEC3distance(&a, &b) }), b1(Vec3::distance(&Vec3(a), &Vec3(b))));
    }

    #[test]
    fn mat_ops(a in m_near(), b in m(), x in v()) {
        prop_assert_eq!(unsafe { _cmsMAT3isIdentity(&a) } != 0, from_m(&a).is_identity());

        let mut r: M = [[0.0; 3]; 3];
        unsafe { _cmsMAT3per(&mut r, &a, &b) };
        prop_assert_eq!(bits(&mflat(&r)), bits(&mflat(&to_m(&Mat3::per(&from_m(&a), &from_m(&b))))));

        let mut inv: M = [[0.0; 3]; 3];
        let ok = unsafe { _cmsMAT3inverse(&a, &mut inv) } != 0;
        let ri = Mat3::inverse(&from_m(&a));
        prop_assert_eq!(ok, ri.is_some());
        if let Some(ri) = ri {
            prop_assert_eq!(bits(&mflat(&inv)), bits(&mflat(&to_m(&ri))));
        }

        let mut am = a;
        let mut xm = x;
        let mut sx: V = [0.0; 3];
        let ok = unsafe { _cmsMAT3solve(&mut sx, &mut am, &mut xm) } != 0;
        let rs = Mat3::solve(&from_m(&a), &Vec3(x));
        prop_assert_eq!(ok, rs.is_some());
        if let Some(rs) = rs {
            prop_assert_eq!(bits(&sx), bits(&rs.0));
        }

        let mut e: V = [0.0; 3];
        unsafe { _cmsMAT3eval(&mut e, &a, &x) };
        prop_assert_eq!(bits(&e), bits(&Mat3::eval(&from_m(&a), &Vec3(x)).0));
    }
}
