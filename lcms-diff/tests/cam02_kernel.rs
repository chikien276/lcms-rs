//! Differential tests: lcms_core::cam02 kernel helpers vs the static functions of cmscam02.c
//! (exposed through c/shim_cam02.c). Bit-exact (NaNs compared by is_nan).
extern crate lcms_diff;
use lcms_core::cam02::*;
use proptest::prelude::*;

extern "C" {
    fn ref_cam_compute_n(p: *const f64, w: *const f64) -> f64;
    fn ref_cam_compute_z(p: *const f64, w: *const f64) -> f64;
    fn ref_cam_computeNbb(p: *const f64, w: *const f64) -> f64;
    fn ref_cam_computeFL(p: *const f64, w: *const f64) -> f64;
    fn ref_cam_computeD(p: *const f64, w: *const f64) -> f64;
    fn ref_cam_XYZtoCAT02(i: *const f64, o: *mut f64);
    fn ref_cam_CAT02toHPE(i: *const f64, o: *mut f64);
    fn ref_cam_HPEtoCAT02(i: *const f64, o: *mut f64);
    fn ref_cam_CAT02toXYZ(i: *const f64, o: *mut f64);
    fn ref_cam_ChromaticAdaptation(p: *const f64, w: *const f64, i: *const f64, o: *mut f64);
    fn ref_cam_NonlinearCompression(p: *const f64, w: *const f64, i: *const f64, o: *mut f64);
    fn ref_cam_ComputeCorrelates(p: *const f64, w: *const f64, i: *const f64, o: *mut f64);
    fn ref_cam_InverseCorrelates(p: *const f64, w: *const f64, i: *const f64, o: *mut f64);
    fn ref_cam_InverseNonlinearity(p: *const f64, w: *const f64, i: *const f64, o: *mut f64);
    fn ref_cam_InverseChromaticAdaptation(p: *const f64, w: *const f64, i: *const f64, o: *mut f64);
}

fn flat(c: &Cam02Color) -> [f64; 27] {
    let mut f = [0.0; 27];
    f[0..3].copy_from_slice(&c.xyz);
    f[3..6].copy_from_slice(&c.rgb);
    f[6..9].copy_from_slice(&c.rgbc);
    f[9..12].copy_from_slice(&c.rgbp);
    f[12..15].copy_from_slice(&c.rgbpa);
    f[15..27].copy_from_slice(&[c.a, c.b, c.h, c.e, c.big_h, c.big_a, c.j, c.q, c.s, c.t, c.c, c.m]);
    f
}
fn params(m: &Cam02) -> [f64; 11] {
    [m.la, m.yb, m.f, m.c, m.nc, m.n, m.nbb, m.ncb, m.z, m.fl, m.d]
}
fn same(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
}
/// Compare Rust result against C flat output. `e`/`t` are C locals (left zero in C), so skip them.
fn check(name: &str, r: &Cam02Color, c: &[f64; 27]) {
    let rf = flat(r);
    for i in 0..27 {
        if i == 18 || i == 24 {
            continue;
        }
        assert!(same(rf[i], c[i]), "{name}[{i}]: rust={:e} c={:e}", rf[i], c[i]);
    }
}

fn mk_model(la: f64, yb: f64, f: f64, c: f64, nc: f64, d: f64, w: [f64; 3]) -> Cam02 {
    let mut m = Cam02 { la, yb, f, c, nc, d, ..Default::default() };
    m.adopted_white.xyz = w;
    m.n = compute_n(&m);
    m.z = compute_z(&m);
    m.nbb = compute_nbb(&m);
    m.fl = compute_fl(&m);
    m.ncb = m.nbb;
    m.adopted_white = xyz_to_cat02(m.adopted_white);
    m.adopted_white = chromatic_adaptation(m.adopted_white, &m);
    m.adopted_white = cat02_to_hpe(m.adopted_white);
    m.adopted_white = nonlinear_compression(m.adopted_white, &m);
    m
}

fn models() -> Vec<Cam02> {
    let mut v = Vec::new();
    let whites = [[0.9642, 1.0, 0.8249], [0.9505, 1.0, 1.089], [1.0985, 1.0, 0.3558]];
    let sur = [(1.0, 0.69, 1.0), (0.9, 0.59, 0.95), (0.8, 0.525, 0.8), (0.8, 0.41, 0.8)];
    for w in whites {
        for yb in [5.0, 20.0, 50.0] {
            for la in [1.0, 20.0, 63.66, 318.0, 1000.0] {
                for (f, c, nc) in sur {
                    for d in [0.0, 0.5, 1.0] {
                        v.push(mk_model(la, yb, f, c, nc, d, w));
                    }
                    let mut m = mk_model(la, yb, f, c, nc, 0.0, w);
                    m.d = compute_d(&m);
                    v.push(m);
                }
            }
        }
    }
    v
}

#[test]
fn model_constants() {
    for m in models() {
        let p = params(&m);
        let w = flat(&m.adopted_white);
        let mut z = m;
        z.adopted_white = Cam02Color::default();
        z.adopted_white.xyz = m.adopted_white.xyz;
        let wz = flat(&z.adopted_white);
        unsafe {
            assert!(same(compute_n(&z), ref_cam_compute_n(p.as_ptr(), wz.as_ptr())));
            assert!(same(compute_z(&z), ref_cam_compute_z(p.as_ptr(), wz.as_ptr())));
            assert!(same(compute_nbb(&z), ref_cam_computeNbb(p.as_ptr(), wz.as_ptr())));
            assert!(same(compute_fl(&z), ref_cam_computeFL(p.as_ptr(), wz.as_ptr())));
            assert!(same(compute_d(&z), ref_cam_computeD(p.as_ptr(), wz.as_ptr())));
        }
        let _ = w;
    }
}

fn run_all(m: &Cam02, inp: &Cam02Color) {
    let p = params(m);
    let w = flat(&m.adopted_white);
    let i = flat(inp);
    let mut o = [0.0f64; 27];
    unsafe {
        ref_cam_XYZtoCAT02(i.as_ptr(), o.as_mut_ptr());
        check("XYZtoCAT02", &xyz_to_cat02(*inp), &o);
        ref_cam_CAT02toHPE(i.as_ptr(), o.as_mut_ptr());
        check("CAT02toHPE", &cat02_to_hpe(*inp), &o);
        ref_cam_HPEtoCAT02(i.as_ptr(), o.as_mut_ptr());
        check("HPEtoCAT02", &hpe_to_cat02(*inp), &o);
        ref_cam_CAT02toXYZ(i.as_ptr(), o.as_mut_ptr());
        check("CAT02toXYZ", &cat02_to_xyz(*inp), &o);
        ref_cam_ChromaticAdaptation(p.as_ptr(), w.as_ptr(), i.as_ptr(), o.as_mut_ptr());
        check("ChromaticAdaptation", &chromatic_adaptation(*inp, m), &o);
        ref_cam_NonlinearCompression(p.as_ptr(), w.as_ptr(), i.as_ptr(), o.as_mut_ptr());
        check("NonlinearCompression", &nonlinear_compression(*inp, m), &o);
        ref_cam_ComputeCorrelates(p.as_ptr(), w.as_ptr(), i.as_ptr(), o.as_mut_ptr());
        check("ComputeCorrelates", &compute_correlates(*inp, m), &o);
        ref_cam_InverseCorrelates(p.as_ptr(), w.as_ptr(), i.as_ptr(), o.as_mut_ptr());
        check("InverseCorrelates", &inverse_correlates(*inp, m), &o);
        ref_cam_InverseNonlinearity(p.as_ptr(), w.as_ptr(), i.as_ptr(), o.as_mut_ptr());
        check("InverseNonlinearity", &inverse_nonlinearity(*inp, m), &o);
        ref_cam_InverseChromaticAdaptation(p.as_ptr(), w.as_ptr(), i.as_ptr(), o.as_mut_ptr());
        check("InverseChromaticAdaptation", &inverse_chromatic_adaptation(*inp, m), &o);
    }
}

fn color(v: [f64; 3]) -> Cam02Color {
    // Exercise every helper's inputs from one triple.
    Cam02Color {
        xyz: v,
        rgb: [v[1], v[2], v[0]],
        rgbc: [v[2], v[0], v[1]],
        rgbp: v,
        rgbpa: [v[0] + 0.1, v[1], v[2] * 0.5],
        j: v[0] * 100.0,
        c: v[1] * 100.0,
        h: v[2] * 360.0,
        ..Default::default()
    }
}

#[test]
fn grid_all_models() {
    let vals = [0.0, 1e-12, 0.01, 0.18, 0.5, 0.9, 1.0, 1.2, -0.1, -1e-9, 2.0];
    let ms = models();
    for (k, m) in ms.iter().enumerate().step_by(7) {
        for &a in &vals {
            for &b in &vals {
                for &c in &vals {
                    run_all(m, &color([a, b, c]));
                }
            }
        }
        let _ = k;
    }
}

#[test]
fn hue_branches_and_special() {
    let m = &models()[5];
    // rgbpa chosen to hit a==0, b==0, a>0/b>0, a>0/b<0, a<0
    let cases: [[f64; 3]; 8] = [
        [0.0, 0.0, 0.0],
        [1.0, 1.0, 1.0],
        [2.0, 1.0, 0.5],
        [2.0, 3.0, 0.5],
        [0.5, 2.0, 3.0],
        [3.0, 3.0, 0.0],
        [0.1, 0.1, 0.1],
        [f64::NAN, 1.0, 1.0],
    ];
    for c in cases {
        let mut x = color([0.1, 0.2, 0.3]);
        x.rgbpa = c;
        run_all(m, &x);
    }
    // inverse: J,C,h grid incl. sin/cos tie and t<=0, J=0, NaN
    let js = [0.0, 1e-9, 10.0, 50.0, 100.0, 120.0, f64::NAN];
    let cs = [0.0, 0.1, 10.0, 50.0, 100.0, 200.0, -5.0];
    let hs = [
        0.0, 1.0, 20.13, 20.14, 45.0, 90.0, 135.0, 164.25, 180.0, 225.0, 237.53, 270.0, 315.0, 359.999,
        360.0, -10.0, 400.0,
    ];
    for m in models().iter().step_by(11) {
        for &j in &js {
            for &c in &cs {
                for &h in &hs {
                    let x = Cam02Color { j, c, h, ..Default::default() };
                    run_all(m, &x);
                }
            }
        }
    }
}

fn any_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        -3.0f64..3.0,
        0.0f64..1.2,
        any::<u64>().prop_map(f64::from_bits),
        prop_oneof![Just(0.0), Just(-0.0), Just(1.0), Just(f64::INFINITY), Just(f64::NAN)],
    ]
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 20_000, failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn random(mi in 0usize..1000, a in any_f64(), b in any_f64(), c in any_f64(), j in 0.0f64..150.0, h in -50.0f64..450.0) {
        let ms = models();
        let m = &ms[mi % ms.len()];
        let mut x = color([a, b, c]);
        run_all(m, &x);
        x.j = j; x.h = h;
        run_all(m, &x);
    }
}
