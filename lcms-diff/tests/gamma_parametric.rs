//! Differential tests for gamma-parametric: built-in parametric evaluator, sigmoid helpers and type
//! lookup against the C reference (src/cmsgamma.c through c/shim_gamma.c). Bit-exact (same libm, D1).
extern crate lcms_diff;

use lcms_core::context::Context;
use lcms_core::gamma::parametric::*;
use proptest::prelude::*;

extern "C" {
    fn ref_DefaultEvalParametricFn(ty: i32, params: *const f64, r: f64) -> f64;
    fn ref_sigmoid_base(k: f64, t: f64) -> f64;
    fn ref_inverted_sigmoid_base(k: f64, t: f64) -> f64;
    fn ref_sigmoid_factory(k: f64, t: f64) -> f64;
    fn ref_inverse_sigmoid_factory(k: f64, t: f64) -> f64;
    fn ref_GetParametricCurveByType(ty: i32, nparams: *mut u32) -> i32;
    fn ref_IsInSet(ty: i32) -> i32;
}

const TYPES: [i32; 23] =
    [0, 1, -1, 2, -2, 3, -3, 4, -4, 5, -5, 6, -6, 7, -7, 8, -8, 108, -108, 109, -109, 9, -50];
const EDGE: [f64; 16] = [
    0.0, -0.0, 1.0, -1.0, 0.45, 2.2, 3.0, 1e-5, 0.0001, 0.00009, 1.0001, 0.0031308, 0.04045, 12.92, 0.055,
    1.055,
];
const RS: [f64; 16] = [
    -1e22,
    -1.0,
    -1e-9,
    0.0,
    1e-9,
    0.0031308,
    0.04045,
    0.5,
    1.0,
    1.0000001,
    1e22,
    f64::NAN,
    f64::INFINITY,
    f64::NEG_INFINITY,
    0.25,
    0.9999,
];

fn check(ty: i32, p: &[f64; 10], r: f64) -> Result<(), TestCaseError> {
    // SAFETY: `p` points to 10 valid doubles.
    let c = unsafe { ref_DefaultEvalParametricFn(ty, p.as_ptr(), r) };
    let rs = default_eval_parametric_fn(ty, p, r);
    prop_assert!(
        rs.to_bits() == c.to_bits() || (rs.is_nan() && c.is_nan()),
        "ty {ty} p {p:?} r {r}: {rs:e} vs {c:e}"
    );
    Ok(())
}

#[test]
fn eval_edge_grid() {
    for &ty in &TYPES {
        for a in 0..EDGE.len() {
            for b in 0..EDGE.len() {
                let mut p = [0.0; 10];
                for (i, v) in p.iter_mut().enumerate() {
                    *v = EDGE[(a * 7 + b * (i + 3) + i * i) % EDGE.len()];
                }
                p[0] = EDGE[a];
                p[1] = EDGE[b];
                for &r in &RS {
                    check(ty, &p, r).unwrap();
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn eval_random(ti in 0usize..TYPES.len(), p in prop::array::uniform10(-5.0f64..5.0), r in -2.0f64..2.0) {
        check(TYPES[ti], &p, r)?;
    }
    #[test]
    fn sigmoid_random(k in -20.0f64..20.0, t in -2.0f64..2.0) {
        // NaN payload/sign is not compared (log of a negative yields a NaN of either sign).
        let same = |a: f64, b: f64| a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan());
        // SAFETY: pure C functions.
        unsafe {
            prop_assert!(same(sigmoid_base(k, t), ref_sigmoid_base(k, t)));
            prop_assert!(same(inverted_sigmoid_base(k, t), ref_inverted_sigmoid_base(k, t)));
            prop_assert!(same(sigmoid_factory(k, t), ref_sigmoid_factory(k, t)));
            prop_assert!(same(inverse_sigmoid_factory(k, t), ref_inverse_sigmoid_factory(k, t)));
        }
    }
}

#[test]
fn lookup_matches_c() {
    let ctx = Context::new();
    for ty in -120..=120 {
        let mut n = 0u32;
        // SAFETY: `n` is a valid out pointer.
        let ci = unsafe { ref_GetParametricCurveByType(ty, &mut n) };
        // SAFETY: pure C function.
        let cs = unsafe { ref_IsInSet(ty) };
        assert_eq!(ci, cs, "type {ty}");
        match get_parametric_curve_by_type(&ctx, ty) {
            Some((c, i)) => {
                assert_eq!(i as i32, ci, "type {ty}");
                assert_eq!(c.types()[i].1, n, "type {ty}");
                assert_eq!(is_in_set(ty, c.as_ref()), Some(i));
            }
            None => assert_eq!(ci, -1, "type {ty}"),
        }
    }
}
