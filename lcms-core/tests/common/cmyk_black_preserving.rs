//! CMYK to CMYK and black preserving intent checks (unit `test-cmyk-black-preserving`). C: `testbed/testcms2.c`
//! 6611-6855 (`CheckCMYK`, `CheckCMYKRoundtrip`, `CheckCMYKPerceptual`, `CheckKOnlyBlackPreserving`,
//! `CheckKPlaneBlackPreserving`). `CheckCMYKRelCol` is `#if 0` in C and is not ported.
//!
//! The five checks share one shape (an A to B transform and a B to A transform, each verified through a Lab
//! transform of both profiles), so they are table driven by [`Spec`]. The sweeps are generic over [`Sweep`]
//! so `lcms-diff` can run the identical loops on the C library and compare every intermediate value.
use super::{fixture, Harness, TestResult};
use lcms_core::format::{TYPE_CMYK_FLT, TYPE_Lab_DBL};
use lcms_core::pcs::delta::delta_e;
use lcms_core::profile::Profile;
use lcms_core::sig::*;
use lcms_core::types::CieLab;
use lcms_core::virt::simple::create_lab4_profile;
use lcms_core::xform::Transform;

/// Metric accumulated by a check.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Metric {
    /// `fabs(Lab1.L - Lab2.L)`
    DeltaL,
    /// `cmsDeltaE(&Lab1, &Lab2)`
    DeltaE,
}

/// One check of the family. Profile A is `test1.icc` (SWOP), B is the second fixture (FOGRA or SWOP again).
pub struct Spec {
    pub name: &'static str,
    pub profile_a: &'static str,
    pub profile_b: &'static str,
    /// Intent of the A to B transform.
    pub fwd_intent: u32,
    /// Intent of the B to A transform.
    pub rev_intent: u32,
    /// Intent of the two profile to Lab transforms.
    pub lab_intent: u32,
    /// CMYK prefix (K comes from the loop index) for the forward and reverse sweeps.
    pub fwd_cmy: [f32; 3],
    pub rev_cmy: [f32; 3],
    pub metric: Metric,
    pub limit: f64,
}

/// `CheckCMYK(Intent, p1, p2)` input: CMY = 10, 20, 30.
const CMY_10_20_30: [f32; 3] = [10.0, 20.0, 30.0];

pub const CMYK_ROUNDTRIP: Spec = Spec {
    name: "CheckCMYKRoundtrip",
    profile_a: "test1.icc",
    profile_b: "test1.icc",
    fwd_intent: INTENT_RELATIVE_COLORIMETRIC,
    rev_intent: INTENT_RELATIVE_COLORIMETRIC,
    lab_intent: INTENT_RELATIVE_COLORIMETRIC,
    fwd_cmy: CMY_10_20_30,
    rev_cmy: CMY_10_20_30,
    metric: Metric::DeltaL,
    limit: 3.0,
};
pub const CMYK_PERCEPTUAL: Spec = Spec {
    name: "CheckCMYKPerceptual",
    profile_a: "test1.icc",
    profile_b: "test2.icc",
    fwd_intent: INTENT_PERCEPTUAL,
    rev_intent: INTENT_PERCEPTUAL,
    lab_intent: INTENT_PERCEPTUAL,
    fwd_cmy: CMY_10_20_30,
    rev_cmy: CMY_10_20_30,
    metric: Metric::DeltaL,
    limit: 3.0,
};
pub const K_ONLY: Spec = Spec {
    name: "CheckKOnlyBlackPreserving",
    profile_a: "test1.icc",
    profile_b: "test2.icc",
    fwd_intent: INTENT_PRESERVE_K_ONLY_PERCEPTUAL,
    rev_intent: INTENT_PRESERVE_K_ONLY_PERCEPTUAL,
    lab_intent: INTENT_PERCEPTUAL,
    fwd_cmy: [0.0; 3],
    rev_cmy: [0.0; 3],
    metric: Metric::DeltaL,
    limit: 3.0,
};
/// The first loop of C uses the plain PERCEPTUAL intent, the second one the K plane intent.
pub const K_PLANE: Spec = Spec {
    name: "CheckKPlaneBlackPreserving",
    profile_a: "test1.icc",
    profile_b: "test2.icc",
    fwd_intent: INTENT_PERCEPTUAL,
    rev_intent: INTENT_PRESERVE_K_PLANE_PERCEPTUAL,
    lab_intent: INTENT_PERCEPTUAL,
    fwd_cmy: [0.0; 3],
    rev_cmy: [30.0, 20.0, 10.0],
    metric: Metric::DeltaE,
    limit: 30.0,
};

pub const ALL_SPECS: [&Spec; 4] = [&CMYK_ROUNDTRIP, &CMYK_PERCEPTUAL, &K_ONLY, &K_PLANE];

/// The four transforms of a check, abstracted over the implementation.
pub trait Sweep {
    /// `forward` = A to B (CMYK to CMYK), otherwise B to A.
    fn xform(&mut self, forward: bool, cmyk: [f32; 4]) -> [f32; 4];
    /// CMYK of profile A (`a == true`) or B to Lab.
    fn lab(&mut self, a: bool, cmyk: [f32; 4]) -> CieLab;
}

/// Every value produced by a sweep, for bit-exact comparison across implementations.
#[derive(Default, Debug, PartialEq)]
pub struct Trace {
    pub cmyk: Vec<[f32; 4]>,
    pub lab: Vec<[f64; 3]>,
    pub max: f64,
}

fn metric(m: Metric, l1: &CieLab, l2: &CieLab) -> f64 {
    match m {
        Metric::DeltaL => (l1.L - l2.L).abs(),
        Metric::DeltaE => delta_e(l1, l2),
    }
}

/// Runs the two 101 step K ramps of `spec`, returning the maximum metric and all intermediates.
pub fn run_sweep(s: &mut dyn Sweep, spec: &Spec) -> Trace {
    let mut t = Trace::default();
    let mut max = 0.0f64;
    for forward in [true, false] {
        let cmy = if forward { spec.fwd_cmy } else { spec.rev_cmy };
        for i in 0..=100 {
            let c1 = [cmy[0], cmy[1], cmy[2], i as f32];
            let l1 = s.lab(forward, c1);
            let c2 = s.xform(forward, c1);
            let l2 = s.lab(!forward, c2);
            let d = metric(spec.metric, &l1, &l2);
            if d > max {
                max = d;
            }
            t.cmyk.push(c2);
            t.lab.push([l1.L, l1.a, l1.b]);
            t.lab.push([l2.L, l2.a, l2.b]);
        }
    }
    t.max = max;
    t
}

fn open(h: &Harness, name: &str) -> Result<Profile, String> {
    Profile::open_mem(&h.ctx, fixture(name)).map_err(|e| e.to_string())
}

/// Rust implementation of [`Sweep`].
pub struct RustSweep {
    fwd: Transform,
    rev: Transform,
    lab_a: Transform,
    lab_b: Transform,
}

fn f32s(v: &[f32; 4]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

impl RustSweep {
    pub fn new(h: &Harness, spec: &Spec) -> Result<Self, String> {
        let e = |r: Result<Transform, lcms_core::Error>| r.map_err(|e| e.to_string());
        let a = open(h, spec.profile_a)?;
        let b = open(h, spec.profile_b)?;
        let lab = create_lab4_profile(&h.ctx, None).map_err(|e| e.to_string())?;
        Ok(RustSweep {
            fwd: e(Transform::new(&h.ctx, &a, TYPE_CMYK_FLT, Some(&b), TYPE_CMYK_FLT, spec.fwd_intent, 0))?,
            rev: e(Transform::new(&h.ctx, &b, TYPE_CMYK_FLT, Some(&a), TYPE_CMYK_FLT, spec.rev_intent, 0))?,
            lab_a: e(Transform::new(&h.ctx, &a, TYPE_CMYK_FLT, Some(&lab), TYPE_Lab_DBL, spec.lab_intent, 0))?,
            lab_b: e(Transform::new(&h.ctx, &b, TYPE_CMYK_FLT, Some(&lab), TYPE_Lab_DBL, spec.lab_intent, 0))?,
        })
    }
}

impl Sweep for RustSweep {
    fn xform(&mut self, forward: bool, cmyk: [f32; 4]) -> [f32; 4] {
        let mut out = [0u8; 16];
        (if forward { &self.fwd } else { &self.rev }).apply(&f32s(&cmyk), &mut out, 1);
        let f = |i: usize| f32::from_ne_bytes(out[i * 4..i * 4 + 4].try_into().unwrap());
        [f(0), f(1), f(2), f(3)]
    }
    fn lab(&mut self, a: bool, cmyk: [f32; 4]) -> CieLab {
        let mut out = [0u8; 24];
        (if a { &self.lab_a } else { &self.lab_b }).apply(&f32s(&cmyk), &mut out, 1);
        let f = |i: usize| f64::from_ne_bytes(out[i * 8..i * 8 + 8].try_into().unwrap());
        CieLab { L: f(0), a: f(1), b: f(2) }
    }
}

/// Runs one spec and applies the C pass criterion `Max < limit`.
pub fn check_spec(h: &mut Harness, spec: &Spec) -> TestResult {
    let mut s = RustSweep::new(h, spec)?;
    let t = run_sweep(&mut s, spec);
    if t.max < spec.limit {
        Ok(())
    } else {
        Err(format!("{}: max {:?} {} >= {}", spec.name, spec.metric, t.max, spec.limit))
    }
}

/// C: `CheckCMYKRoundtrip`.
pub fn check_cmyk_roundtrip(h: &mut Harness) -> TestResult {
    check_spec(h, &CMYK_ROUNDTRIP)
}
/// C: `CheckCMYKPerceptual`.
pub fn check_cmyk_perceptual(h: &mut Harness) -> TestResult {
    check_spec(h, &CMYK_PERCEPTUAL)
}
/// C: `CheckKOnlyBlackPreserving`.
pub fn check_k_only_black_preserving(h: &mut Harness) -> TestResult {
    check_spec(h, &K_ONLY)
}
/// C: `CheckKPlaneBlackPreserving`.
pub fn check_k_plane_black_preserving(h: &mut Harness) -> TestResult {
    check_spec(h, &K_PLANE)
}
