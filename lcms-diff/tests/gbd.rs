//! Differential tests: lcms_core::gbd vs cmssm.c (static helpers exposed through c/shim_gbd.c).
extern crate lcms_diff;
use core::ffi::c_void;
use lcms_core::gbd::*;
use lcms_core::types::{CieLab, Vec3};
use proptest::prelude::*;

extern "C" {
    fn ref_gbd_atan2(y: f64, x: f64) -> f64;
    fn ref_gbd_to_spherical(v: *const f64, out: *mut f64);
    fn ref_gbd_to_cartesian(sp: *const f64, out: *mut f64);
    fn ref_gbd_quantize(sp: *const f64, out: *mut i32);
    fn ref_gbd_closest(l1: *const f64, l2: *const f64, out: *mut f64);
    fn ref_gbd_dump(h: *mut c_void, out: *mut f64);
    fn cmsGBDAlloc(ctx: *mut c_void) -> *mut c_void;
    fn cmsGBDFree(h: *mut c_void);
    fn cmsGDBAddPoint(h: *mut c_void, lab: *const f64) -> i32;
    fn cmsGDBCheckPoint(h: *mut c_void, lab: *const f64) -> i32;
    fn cmsGDBCompute(h: *mut c_void, flags: u32) -> i32;
}

fn same(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits()
}

#[test]
fn atan2_grid() {
    let vals = [0.0, -0.0, 1.0, -1.0, 1e-17, -1e-17, 1e300, -1e300, 0.5, -3.7, 100.0, 1e-300];
    for &y in &vals {
        for &x in &vals {
            let c = unsafe { ref_gbd_atan2(y, x) };
            assert!(same(c, atan2_deg(y, x)), "y={y} x={x} c={c} r={}", atan2_deg(y, x));
        }
    }
}

#[test]
fn quantize_boundaries() {
    let vals = [0.0, 22.5, 360.0, 180.0, 359.9999999999999, 11.25, 179.99999999, 90.0, 337.5];
    for &al in &vals {
        for &th in &vals {
            let sp = [1.0, al, th];
            let mut o = [0i32; 2];
            unsafe { ref_gbd_quantize(sp.as_ptr(), o.as_mut_ptr()) };
            assert_eq!(quantize_to_sector(&Spherical { r: 1.0, alpha: al, theta: th }), (o[0], o[1]));
        }
    }
}

proptest! {
    #[test]
    fn spherical_cartesian(l in -150.0f64..150.0, a in -150.0f64..150.0, b in -150.0f64..150.0) {
        let v = [l, a, b];
        let mut o = [0.0; 3];
        unsafe { ref_gbd_to_spherical(v.as_ptr(), o.as_mut_ptr()) };
        let s = to_spherical(&Vec3(v));
        prop_assert!(same(o[0], s.r) && same(o[1], s.alpha) && same(o[2], s.theta));
        let mut c = [0.0; 3];
        unsafe { ref_gbd_to_cartesian(o.as_ptr(), c.as_mut_ptr()) };
        let r = to_cartesian(&s);
        prop_assert!(same(c[0], r.0[0]) && same(c[1], r.0[1]) && same(c[2], r.0[2]));
    }

    #[test]
    fn closest_line(l1 in prop::array::uniform6(-100.0f64..100.0), l2 in prop::array::uniform6(-100.0f64..100.0),
                    par in 0u8..4) {
        let mut l2 = l2;
        if par == 0 { // parallel
            l2[3] = l1[3] * 0.5; l2[4] = l1[4] * 0.5; l2[5] = l1[5] * 0.5;
        }
        let mut o = [0.0; 3];
        unsafe { ref_gbd_closest(l1.as_ptr(), l2.as_ptr(), o.as_mut_ptr()) };
        let mk = |l: &[f64; 6]| Line { a: Vec3([l[0], l[1], l[2]]), u: Vec3([l[3], l[4], l[5]]) };
        let r = closest_line_to_line(&mk(&l1), &mk(&l2));
        prop_assert!(same(o[0], r.0[0]) && same(o[1], r.0[1]) && same(o[2], r.0[2]));
    }
}

fn lab(l: f64, a: f64, b: f64) -> CieLab {
    CieLab { L: l, a, b }
}

/// Feed the same points to both, optionally compute, compare dump and probe grid.
fn run(points: &[CieLab], compute: bool, extra_after: &[CieLab]) {
    unsafe {
        let h = cmsGBDAlloc(core::ptr::null_mut());
        let mut g = Gdb::new();
        for p in points {
            assert_eq!(cmsGDBAddPoint(h, [p.L, p.a, p.b].as_ptr()), 1);
            g.add_point(p).unwrap();
        }
        if compute {
            assert_eq!(cmsGDBCompute(h, 0), 1);
            g.compute().unwrap();
        }
        for p in extra_after {
            assert_eq!(cmsGDBAddPoint(h, [p.L, p.a, p.b].as_ptr()), 1);
            g.add_point(p).unwrap();
        }
        let mut d = vec![0.0f64; 1024];
        ref_gbd_dump(h, d.as_mut_ptr());
        for t in 0..16 {
            for a in 0..16 {
                let s = g.sector(t, a);
                let o = &d[(t * 16 + a) * 4..][..4];
                assert_eq!(o[0] as u8, s.kind as u8, "type t={t} a={a}");
                assert!(
                    same(o[1], s.p.r) && same(o[2], s.p.alpha) && same(o[3], s.p.theta),
                    "sector t={t} a={a}"
                );
            }
        }
        let mut l = -5.0;
        while l <= 105.0 {
            let mut a = -140.0;
            while a <= 140.0 {
                let mut b = -140.0;
                while b <= 140.0 {
                    let p = lab(l, a, b);
                    assert_eq!(
                        cmsGDBCheckPoint(h, [p.L, p.a, p.b].as_ptr()) != 0,
                        g.check_point(&p),
                        "probe {l} {a} {b}"
                    );
                    b += 17.0;
                }
                a += 17.0;
            }
            l += 7.5;
        }
        cmsGBDFree(h);
    }
}

fn srgb_surface() -> Vec<CieLab> {
    // Approximate sRGB gamut surface via a simple Lab-ish mapping of cube faces.
    let mut v = Vec::new();
    for i in 0..=12 {
        for j in 0..=12 {
            let (x, y) = (i as f64 / 12.0, j as f64 / 12.0);
            for f in 0..6 {
                let (r, g, b) = match f {
                    0 => (0.0, x, y),
                    1 => (1.0, x, y),
                    2 => (x, 0.0, y),
                    3 => (x, 1.0, y),
                    4 => (x, y, 0.0),
                    _ => (x, y, 1.0),
                };
                let l = 100.0 * (0.2126 * r + 0.7152 * g + 0.0722 * b);
                v.push(lab(l, 128.0 * (r - g), 128.0 * (0.5 * (r + g) - b)));
            }
        }
    }
    v
}

#[test]
fn no_compute_empty_and_filled() {
    run(&[], false, &[]);
    run(&srgb_surface(), false, &[]);
}

#[test]
fn compute_cases() {
    run(&[], true, &[]);
    run(&[lab(50.0, 30.0, 10.0)], true, &[]);
    run(&srgb_surface(), true, &[]);
    // sparse
    run(
        &[lab(20.0, 40.0, 0.0), lab(80.0, -40.0, 30.0), lab(50.0, 0.0, -60.0), lab(65.0, 10.0, 50.0)],
        true,
        &[],
    );
}

#[test]
fn edge_inputs() {
    let pts = [
        lab(50.0, 0.0, 0.0),
        lab(0.0, 0.0, 0.0),
        lab(100.0, 0.0, 0.0),
        lab(50.0, -0.0, -0.0),
        lab(50.0, 1e6, -1e6),
        lab(50.0, 30.0, 30.0),
        lab(50.0, 30.0, 30.0), // tie
    ];
    run(&pts, false, &[]);
    run(&pts, true, &[lab(50.0, 100.0, 100.0), lab(90.0, 5.0, 5.0)]);
}

#[test]
fn spiral_wrap() {
    // sectors at alpha 0/15 and theta 0/15 corners
    let pts = [
        lab(0.0, 0.0, 10.0),
        lab(0.0, -1.0, 10.0),
        lab(100.0, 0.0, 10.0),
        lab(100.0, -1.0, 10.0),
        lab(50.0, 40.0, 1.0),
        lab(50.0, -1.0, 40.0),
        lab(50.0, -1.0, 40.0),
    ];
    run(&pts, true, &[]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn random_gbd(pts in prop::collection::vec((0.0f64..100.0, -128.0f64..128.0, -128.0f64..128.0), 0..300), compute in any::<bool>()) {
        let v: Vec<CieLab> = pts.iter().map(|&(l, a, b)| lab(l, a, b)).collect();
        run(&v, compute, &[]);
    }
}
