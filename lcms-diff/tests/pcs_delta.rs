//! Differential tests: lcms_core::pcs::delta vs C cmspcs.c (public API, bit-exact).
use lcms_core::pcs::delta::*;
use lcms_core::types::{CieLCh, CieLab};
use lcms_diff as _;
use proptest::prelude::*;

extern "C" {
    fn cmsLab2LCh(l: *mut CieLCh, s: *const CieLab);
    fn cmsLCh2Lab(l: *mut CieLab, s: *const CieLCh);
    fn cmsDeltaE(a: *const CieLab, b: *const CieLab) -> f64;
    fn cmsCIE94DeltaE(a: *const CieLab, b: *const CieLab) -> f64;
    fn cmsBFDdeltaE(a: *const CieLab, b: *const CieLab) -> f64;
    fn cmsCMCdeltaE(a: *const CieLab, b: *const CieLab, l: f64, c: f64) -> f64;
    fn cmsCIE2000DeltaE(a: *const CieLab, b: *const CieLab, kl: f64, kc: f64, kh: f64) -> f64;
}

fn cfg() -> ProptestConfig {
    ProptestConfig { cases: 100_000, failure_persistence: None, ..ProptestConfig::default() }
}
fn same(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan())
}

fn comp() -> impl Strategy<Value = f64> {
    prop_oneof![
        -200.0f64..200.0,
        -2.0f64..2.0,
        prop::sample::select(vec![
            0.0,
            -0.0,
            1e-300,
            -1e-300,
            7.996969,
            16.0,
            100.0,
            128.0,
            -128.0,
            180.0,
            f64::NAN,
            f64::INFINITY
        ]),
    ]
}
fn lab() -> impl Strategy<Value = CieLab> {
    (
        prop_oneof![
            0.0f64..100.0,
            0.0f64..20.0,
            prop::sample::select(vec![0.0, 7.996969, 7.9969691, 7.9969689, 16.0, 100.0])
        ],
        comp(),
        comp(),
    )
        .prop_map(|(L, a, b)| CieLab { L, a, b })
}

fn c_lch(l: &CieLab) -> CieLCh {
    let mut o = CieLCh::default();
    unsafe { cmsLab2LCh(&mut o, l) };
    o
}

proptest! {
    #![proptest_config(cfg())]
    #[test]
    fn lab2lch(l in lab()) {
        let c = c_lch(&l);
        let r = lab_to_lch(&l);
        prop_assert!(same(c.L, r.L) && same(c.C, r.C) && same(c.h, r.h), "{c:?} {r:?}");
    }
    #[test]
    fn lch2lab(L in comp(), C in comp(), h in prop_oneof![-720.0f64..720.0, comp()]) {
        let s = CieLCh { L, C, h };
        let mut c = CieLab::default();
        unsafe { cmsLCh2Lab(&mut c, &s) };
        let r = lch_to_lab(&s);
        prop_assert!(same(c.L, r.L) && same(c.a, r.a) && same(c.b, r.b), "mismatch");
    }
    #[test]
    fn de76(a in lab(), b in lab()) {
        prop_assert!(same(unsafe { cmsDeltaE(&a, &b) }, delta_e(&a, &b)), "mismatch");
    }
    #[test]
    fn de94(a in lab(), b in lab()) {
        prop_assert!(same(unsafe { cmsCIE94DeltaE(&a, &b) }, cie94_delta_e(&a, &b)), "mismatch");
    }
    #[test]
    fn bfd(a in lab(), b in lab()) {
        prop_assert!(same(unsafe { cmsBFDdeltaE(&a, &b) }, bfd_delta_e(&a, &b)), "mismatch");
    }
    #[test]
    fn cmc(a in lab(), b in lab(), l in prop::sample::select(vec![1.0, 2.0, 0.5]), c in prop::sample::select(vec![1.0, 1.0, 2.0, 3.0])) {
        prop_assert!(same(unsafe { cmsCMCdeltaE(&a, &b, l, c) }, cmc_delta_e(&a, &b, l, c)), "mismatch");
    }
    #[test]
    fn de2000(a in lab(), b in lab(), k in prop::sample::select(vec![(1.0,1.0,1.0),(2.0,1.0,1.0),(0.5,2.0,3.0)])) {
        prop_assert!(same(unsafe { cmsCIE2000DeltaE(&a, &b, k.0, k.1, k.2) }, cie2000_delta_e(&a, &b, k.0, k.1, k.2)), "mismatch");
    }
}

#[test]
fn hue_branch_cases() {
    // hue near 180 +/- 1e-6 and 360 sums, axes and zeros
    let mut labs = vec![];
    for &(a, b) in &[
        (0.0, 0.0),
        (-0.0, -0.0),
        (0.0, -0.0),
        (5.0, 0.0),
        (-5.0, 0.0),
        (0.0, 5.0),
        (0.0, -5.0),
        (-5.0, 1e-6),
        (-5.0, -1e-6),
        (-5.0, 1e-9),
        (1e-12, -3.0),
    ] {
        for &l in &[0.0, 10.0, 50.0] {
            labs.push(CieLab { L: l, a, b });
        }
    }
    for x in &labs {
        let (c, r) = (c_lch(x), lab_to_lch(x));
        assert!(same(c.h, r.h) && same(c.C, r.C), "{x:?}");
        for y in &labs {
            assert!(same(unsafe { cmsDeltaE(x, y) }, delta_e(x, y)));
            assert!(same(unsafe { cmsCIE94DeltaE(x, y) }, cie94_delta_e(x, y)), "94 {x:?} {y:?}");
            assert!(same(unsafe { cmsBFDdeltaE(x, y) }, bfd_delta_e(x, y)), "bfd {x:?} {y:?}");
            assert!(same(unsafe { cmsCMCdeltaE(x, y, 2.0, 1.0) }, cmc_delta_e(x, y, 2.0, 1.0)));
            assert!(
                same(unsafe { cmsCIE2000DeltaE(x, y, 1.0, 1.0, 1.0) }, cie2000_delta_e(x, y, 1.0, 1.0, 1.0)),
                "2000 {x:?} {y:?}"
            );
        }
    }
}

#[test]
fn sharma_pairs() {
    let p: [([f64; 3], [f64; 3], f64); 4] = [
        ([50.0, 2.6772, -79.7751], [50.0, 0.0, -82.7485], 2.0425),
        ([50.0, 3.1571, -77.2803], [50.0, 0.0, -82.7485], 2.8615),
        ([50.0, 2.5, 0.0], [50.0, 0.0, -2.5], 4.3065),
        ([60.2574, -34.0099, 36.2677], [60.4626, -34.1751, 39.4387], 1.2644),
    ];
    for (a, b, e) in p {
        let (a, b) = (CieLab { L: a[0], a: a[1], b: a[2] }, CieLab { L: b[0], a: b[1], b: b[2] });
        let r = cie2000_delta_e(&a, &b, 1.0, 1.0, 1.0);
        assert!((r - e).abs() < 1e-4, "{r} vs {e}");
        assert!(same(r, unsafe { cmsCIE2000DeltaE(&a, &b, 1.0, 1.0, 1.0) }));
    }
}
