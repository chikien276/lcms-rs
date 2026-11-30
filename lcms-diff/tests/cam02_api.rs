//! Differential tests: lcms_core::cam02 public API (`Cam02::new`, `forward`, `reverse`) vs the exported
//! `cmsCIECAM02Init` / `Forward` / `Reverse` of the unmodified C library (src/cmscam02.c, bit-exact).
//! NaNs are compared as equal to any NaN (payload and sign are operand-order noise).
extern crate lcms_diff;
use core::ffi::c_void;
use lcms_core::cam02::{Cam02, Surround, ViewingConditions, D_CALCULATE};
use lcms_core::types::{CieJCh, CieXyz};
use proptest::prelude::*;

/// Mirror of the C `cmsCIEXYZ`, `cmsJCh` and `cmsViewingConditions` (repr(C) on this side).
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CXyz {
    x: f64,
    y: f64,
    z: f64,
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CJch {
    j: f64,
    c: f64,
    h: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct CViewing {
    white_point: CXyz,
    yb: f64,
    la: f64,
    surround: u32,
    d_value: f64,
}

extern "C" {
    fn cmsCIECAM02Init(ctx: *mut c_void, vc: *const CViewing) -> *mut c_void;
    fn cmsCIECAM02Done(h: *mut c_void);
    fn cmsCIECAM02Forward(h: *mut c_void, i: *const CXyz, o: *mut CJch);
    fn cmsCIECAM02Reverse(h: *mut c_void, i: *const CJch, o: *mut CXyz);
}

/// Owns a C model handle and frees it with `cmsCIECAM02Done`.
struct CModel(*mut c_void);

impl CModel {
    fn new(wp: [f64; 3], yb: f64, la: f64, surround: u32, d: f64) -> CModel {
        let vc =
            CViewing { white_point: CXyz { x: wp[0], y: wp[1], z: wp[2] }, yb, la, surround, d_value: d };
        // SAFETY: `vc` is a valid cmsViewingConditions for the call; a null context selects the default one.
        let h = unsafe { cmsCIECAM02Init(core::ptr::null_mut(), &vc) };
        assert!(!h.is_null(), "cmsCIECAM02Init returned NULL");
        CModel(h)
    }
    fn forward(&self, xyz: [f64; 3]) -> [f64; 3] {
        let i = CXyz { x: xyz[0], y: xyz[1], z: xyz[2] };
        let mut o = CJch::default();
        // SAFETY: the handle is live (owned by self); both pointers reference valid repr(C) values.
        unsafe { cmsCIECAM02Forward(self.0, &i, &mut o) };
        [o.j, o.c, o.h]
    }
    fn reverse(&self, jch: [f64; 3]) -> [f64; 3] {
        let i = CJch { j: jch[0], c: jch[1], h: jch[2] };
        let mut o = CXyz::default();
        // SAFETY: as in `forward`.
        unsafe { cmsCIECAM02Reverse(self.0, &i, &mut o) };
        [o.x, o.y, o.z]
    }
}

impl Drop for CModel {
    fn drop(&mut self) {
        // SAFETY: the handle came from cmsCIECAM02Init and is freed exactly once here.
        unsafe { cmsCIECAM02Done(self.0) };
    }
}

/// The same viewing conditions, built on the Rust side. `surround` is the raw C value.
fn rust_model(wp: [f64; 3], yb: f64, la: f64, surround: u32, d: f64) -> Cam02 {
    Cam02::new(&ViewingConditions {
        white_point: CieXyz { X: wp[0], Y: wp[1], Z: wp[2] },
        yb,
        la,
        surround: Surround::from_u32(surround),
        d_value: d,
    })
}

fn same(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
}

fn check3(what: &str, r: [f64; 3], c: [f64; 3]) {
    for i in 0..3 {
        assert!(
            same(r[i], c[i]),
            "{what}[{i}]: rust={:e} ({:#x}) c={:e} ({:#x})",
            r[i],
            r[i].to_bits(),
            c[i],
            c[i].to_bits()
        );
    }
}

fn fwd_rust(m: &Cam02, xyz: [f64; 3]) -> [f64; 3] {
    let j = m.forward(CieXyz { X: xyz[0], Y: xyz[1], Z: xyz[2] });
    [j.J, j.C, j.h]
}
fn rev_rust(m: &Cam02, jch: [f64; 3]) -> [f64; 3] {
    let x = m.reverse(CieJCh { J: jch[0], C: jch[1], h: jch[2] });
    [x.X, x.Y, x.Z]
}

/// Compares forward and reverse of one model over the given XYZ and JCh points, plus the round trip.
fn compare_model(
    wp: [f64; 3],
    yb: f64,
    la: f64,
    surround: u32,
    d: f64,
    xyzs: &[[f64; 3]],
    jchs: &[[f64; 3]],
) {
    let r = rust_model(wp, yb, la, surround, d);
    let c = CModel::new(wp, yb, la, surround, d);
    for &xyz in xyzs {
        let (rf, cf) = (fwd_rust(&r, xyz), c.forward(xyz));
        check3(&format!("forward {xyz:?} wp={wp:?} yb={yb} la={la} s={surround} d={d}"), rf, cf);
        // Round trip through the C model: the Rust reverse must match C reverse of the same JCh.
        check3("reverse(C forward)", rev_rust(&r, cf), c.reverse(cf));
    }
    for &jch in jchs {
        check3(
            &format!("reverse {jch:?} wp={wp:?} la={la} s={surround} d={d}"),
            rev_rust(&r, jch),
            c.reverse(jch),
        );
    }
}

const WHITES: [[f64; 3]; 4] = [
    [0.9642, 1.0, 0.8249], // D50
    [0.9505, 1.0, 1.089],  // D65
    [1.0985, 1.0, 0.3558], // A
    [0.2, 1.0, 0.3],       // off-white
];
const DS: [f64; 6] = [-1.0, 0.0, 0.5, 1.0, -2.0, 0.9];

#[test]
fn init_grid_forward_reverse() {
    // 4 whites x 3 Yb x 5 La x 6 raw surrounds x 6 D values = 2160 models. Surround 0 and 99 hit C's default.
    let xs = [0.0, 0.05, 0.18, 0.5, 1.0, 1.3, -0.1];
    let mut xyzs = Vec::new();
    for &a in &xs {
        for &b in &xs {
            for &c in &[0.0, 0.2, 0.9, 1.0, 1.2] {
                xyzs.push([a, b, c]);
            }
        }
    }
    let jchs =
        [[0.0, 0.0, 0.0], [50.0, 20.0, 45.0], [100.0, 0.0, 0.0], [30.0, 60.0, 200.0], [f64::NAN, 1.0, 1.0]];
    for wp in WHITES {
        for yb in [5.0, 20.0, 50.0] {
            for la in [1.0, 20.0, 63.66, 318.0, 1000.0] {
                for s in [0u32, 1, 2, 3, 4, 99] {
                    for d in DS {
                        compare_model(wp, yb, la, s, d, &xyzs, &jchs);
                    }
                }
            }
        }
    }
}

#[test]
fn reverse_jch_grid() {
    let js = [0.0, 1e-9, 10.0, 50.0, 100.0, 120.0, f64::NAN];
    let cs = [0.0, 0.1, 10.0, 50.0, 100.0, 200.0, -5.0];
    let hs = [
        0.0, 1.0, 20.13, 20.14, 45.0, 90.0, 135.0, 164.25, 180.0, 225.0, 237.53, 270.0, 315.0, 359.999,
        360.0, -10.0, 400.0,
    ];
    let mut jchs = Vec::new();
    for &j in &js {
        for &c in &cs {
            for &h in &hs {
                jchs.push([j, c, h]);
            }
        }
    }
    for wp in WHITES {
        for (la, s) in [(63.66, 1u32), (318.0, 4), (1.0, 2), (20.0, 3)] {
            compare_model(wp, 20.0, la, s, D_CALCULATE, &[], &jchs);
        }
    }
}

#[test]
fn forward_special_points() {
    // Neutrals (zero, white, scaled white), negatives, tiny values, NaN and infinities.
    let mut xyzs = vec![
        [0.0, 0.0, 0.0],
        [-0.0, -0.0, -0.0],
        [1e-12, 1e-12, 1e-12],
        [0.9505, 1.0, 1.089],
        [0.0, 1.0, 0.0],
        [f64::NAN, 1.0, 1.0],
        [f64::INFINITY, 1.0, 1.0],
        [-0.1, 0.2, 0.3],
    ];
    for k in [0.01, 0.18, 0.5, 2.0] {
        xyzs.push([0.9505 * k, k, 1.089 * k]);
    }
    for wp in WHITES {
        for s in [1u32, 2, 3, 4] {
            compare_model(wp, 20.0, 63.66, s, D_CALCULATE, &xyzs, &[]);
        }
    }
}

fn any_xyz_component() -> impl Strategy<Value = f64> {
    prop_oneof![
        -0.5f64..2.0,
        0.0f64..1.2,
        any::<u64>().prop_map(f64::from_bits),
        prop::sample::select(vec![0.0, -0.0, 1e-12, 1.0, 2.0, f64::NAN, f64::INFINITY]),
    ]
}

fn white_component() -> impl Strategy<Value = f64> {
    prop_oneof![0.2f64..1.5, Just(0.9505), Just(1.0), Just(1.089)]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 20_000, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn random_models_and_points(
        wx in white_component(), wy in 0.5f64..1.5, wz in white_component(),
        yb in 0.5f64..100.0, la in 0.1f64..2000.0,
        s in 0u32..6,
        d in prop_oneof![Just(D_CALCULATE), Just(0.0), Just(1.0), -2.0f64..2.0],
        x in any_xyz_component(), y in any_xyz_component(), z in any_xyz_component(),
        j in 0.0f64..150.0, c in -5.0f64..200.0, h in -50.0f64..450.0,
    ) {
        let wp = [wx, wy, wz];
        compare_model(wp, yb, la, s, d, &[[x, y, z]], &[[j, c, h]]);
    }
}
