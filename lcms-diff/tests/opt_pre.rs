//! Differential tests for opt-simple (src/cmsopt.c pre-optimizer) against the C reference, through
//! `lcms-diff/c/shim_opt.c`. Covers `_RemoveElement`, `_Remove1Op`, `_Remove2Op`, `_MultiplyMatrix`, `PreOptimize`,
//! `CloseEnoughFloat` and `isFloatMatrixIdentity`. Pipelines are built identically on both sides from random
//! stage chains, and the resulting stage lists are compared bit for bit (signatures, channel counts, matrices).
extern crate lcms_diff;

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use lcms_core::context::Context;
use lcms_core::lut::{Pipeline, Stage, StageData, StageLoc};
use lcms_core::opt::pre::{
    close_enough_float, is_float_matrix_identity, multiply_matrix, pre_optimize, remove_1op, remove_2op,
    remove_element,
};
use lcms_core::sig::StageSig;
use lcms_core::types::{Mat3, Vec3};
use lcms_diff::cmp::bits_eq;
use proptest::prelude::*;

type CStage = *mut c_void;
type CPipe = *mut c_void;

extern "C" {
    fn cmsPipelineAlloc(ctx: *mut c_void, i: u32, o: u32) -> CPipe;
    fn cmsPipelineFree(p: CPipe);
    fn cmsPipelineInsertStage(p: CPipe, loc: u32, s: CStage) -> i32;
    fn cmsPipelineInputChannels(p: CPipe) -> u32;
    fn cmsPipelineOutputChannels(p: CPipe) -> u32;
    fn cmsStageAllocIdentity(ctx: *mut c_void, n: u32) -> CStage;
    fn cmsStageAllocMatrix(ctx: *mut c_void, r: u32, c: u32, m: *const f64, off: *const f64) -> CStage;
    fn _cmsStageClipNegatives(ctx: *mut c_void, n: u32) -> CStage;
    fn _cmsStageAllocLab2XYZ(ctx: *mut c_void) -> CStage;
    fn _cmsStageAllocXYZ2Lab(ctx: *mut c_void) -> CStage;
    fn _cmsStageAllocLabV2ToV4(ctx: *mut c_void) -> CStage;
    fn _cmsStageAllocLabV4ToV2(ctx: *mut c_void) -> CStage;
    fn _cmsStageNormalizeFromLabFloat(ctx: *mut c_void) -> CStage;
    fn _cmsStageNormalizeFromXyzFloat(ctx: *mut c_void) -> CStage;
    fn _cmsStageNormalizeToLabFloat(ctx: *mut c_void) -> CStage;
    fn _cmsStageNormalizeToXyzFloat(ctx: *mut c_void) -> CStage;
    fn cmsBuildGamma(ctx: *mut c_void, g: f64) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsStageAllocToneCurves(ctx: *mut c_void, n: u32, c: *const *mut c_void) -> CStage;

    // lcms-diff/c/shim_opt.c
    fn ref_RemoveElement(p: CPipe, idx: u32) -> i32;
    fn ref_Remove1Op(p: CPipe, op: u32) -> i32;
    fn ref_Remove2Op(p: CPipe, op1: u32, op2: u32) -> i32;
    fn ref_MultiplyMatrix(p: CPipe) -> i32;
    fn ref_PreOptimize(p: CPipe) -> i32;
    fn ref_CloseEnoughFloat(a: f64, b: f64) -> i32;
    fn ref_isFloatMatrixIdentity(m: *const f64) -> i32;
    fn ref_DumpStages(p: CPipe, meta: *mut u32, vals: *mut f64, cap: u32) -> u32;
}

const CAP: usize = 64;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Stage specs. Each one builds the same stage on the Rust and the C side.
#[derive(Clone, Debug)]
enum Spec {
    Id(u32),
    Mat {
        r: u32,
        c: u32,
        m: Vec<f64>,
        off: Option<Vec<f64>>,
    },
    /// Gamma 1.0 tone curves: a stage that the pre-optimizer never touches.
    Gamma(u32),
    Clip(u32),
    L2X,
    X2L,
    /// `_cmsStageAllocLabV2ToV4` (Implements LabV2toV4, a matrix payload).
    V2V4,
    /// `_cmsStageAllocLabV4ToV2`
    V4V2,
    /// `_cmsStageNormalizeFromLabFloat` (Implements Lab2FloatPCS)
    L2F,
    /// `_cmsStageNormalizeToLabFloat` (Implements FloatPCS2Lab)
    F2L,
    /// `_cmsStageNormalizeFromXyzFloat` (Implements XYZ2FloatPCS)
    X2F,
    /// `_cmsStageNormalizeToXyzFloat` (Implements FloatPCS2XYZ)
    F2X,
}

impl Spec {
    fn n_out(&self) -> u32 {
        match self {
            Spec::Id(n) | Spec::Gamma(n) | Spec::Clip(n) => *n,
            Spec::Mat { r, .. } => *r,
            _ => 3,
        }
    }

    fn rust(&self, ctx: &Context) -> Stage {
        match self {
            Spec::Id(n) => Stage::alloc_identity(*n).unwrap(),
            Spec::Mat { r, c, m, off } => Stage::alloc_matrix(*r, *c, m, off.as_deref()).unwrap(),
            Spec::Gamma(n) => {
                let g = lcms_core::gamma::ToneCurve::build_gamma(ctx, 1.0).unwrap();
                let cs: Vec<_> = (0..*n).map(|_| g.clone()).collect();
                Stage::alloc_tone_curves(ctx, *n, Some(cs.as_slice())).unwrap()
            }
            Spec::Clip(n) => Stage::alloc_clip_negatives(*n).unwrap(),
            Spec::L2X => Stage::alloc_lab2xyz(),
            Spec::X2L => Stage::alloc_xyz2lab(),
            Spec::V2V4 => Stage::alloc_lab_v2_to_v4().unwrap(),
            Spec::V4V2 => Stage::alloc_lab_v4_to_v2().unwrap(),
            // Same coefficients as cmslut.c `_cmsStageNormalize*`, copied verbatim.
            Spec::L2F => norm(
                StageSig::LAB2_FLOAT_PCS,
                [1.0 / 100.0, 0.0, 0.0, 0.0, 1.0 / 255.0, 0.0, 0.0, 0.0, 1.0 / 255.0],
                Some([0.0, 128.0 / 255.0, 128.0 / 255.0]),
            ),
            Spec::F2L => norm(
                StageSig::FLOAT_PCS2_LAB,
                [100.0, 0.0, 0.0, 0.0, 255.0, 0.0, 0.0, 0.0, 255.0],
                Some([0.0, -128.0, -128.0]),
            ),
            Spec::X2F => {
                let n = 32768.0 / 65535.0;
                norm(StageSig::XYZ2_FLOAT_PCS, [n, 0.0, 0.0, 0.0, n, 0.0, 0.0, 0.0, n], None)
            }
            Spec::F2X => {
                let n = 65535.0 / 32768.0;
                norm(StageSig::FLOAT_PCS2_XYZ, [n, 0.0, 0.0, 0.0, n, 0.0, 0.0, 0.0, n], None)
            }
        }
    }

    fn c(&self) -> CStage {
        unsafe {
            match self {
                Spec::Id(n) => cmsStageAllocIdentity(null_mut(), *n),
                Spec::Mat { r, c, m, off } => cmsStageAllocMatrix(
                    null_mut(),
                    *r,
                    *c,
                    m.as_ptr(),
                    off.as_ref().map_or(null(), |o| o.as_ptr()),
                ),
                Spec::Gamma(n) => {
                    let cs: Vec<*mut c_void> = (0..*n).map(|_| cmsBuildGamma(null_mut(), 1.0)).collect();
                    let s = cmsStageAllocToneCurves(null_mut(), *n, cs.as_ptr());
                    for c in cs {
                        cmsFreeToneCurve(c);
                    }
                    s
                }
                Spec::Clip(n) => _cmsStageClipNegatives(null_mut(), *n),
                Spec::L2X => _cmsStageAllocLab2XYZ(null_mut()),
                Spec::X2L => _cmsStageAllocXYZ2Lab(null_mut()),
                Spec::V2V4 => _cmsStageAllocLabV2ToV4(null_mut()),
                Spec::V4V2 => _cmsStageAllocLabV4ToV2(null_mut()),
                Spec::L2F => _cmsStageNormalizeFromLabFloat(null_mut()),
                Spec::F2L => _cmsStageNormalizeToLabFloat(null_mut()),
                Spec::X2F => _cmsStageNormalizeFromXyzFloat(null_mut()),
                Spec::F2X => _cmsStageNormalizeToXyzFloat(null_mut()),
            }
        }
    }
}

fn norm(sig: StageSig, m: [f64; 9], off: Option<[f64; 3]>) -> Stage {
    let mut s = Stage::alloc_matrix(3, 3, &m, off.as_ref().map(|o| &o[..])).unwrap();
    s.implements = sig;
    s
}

/// A random chain. Chains start with 1..=4 channels, and every stage matches the running channel count.
fn gen_spec(rng: &mut Rng, cur: u32) -> Spec {
    loop {
        match rng.below(16) {
            0 => return Spec::Id(cur),
            1 | 2 => {
                let r = if rng.below(4) == 0 { 1 + rng.below(4) as u32 } else { 3 };
                let mut m: Vec<f64> = (0..r * cur).map(|_| rng.unit() * 2.0 - 0.5).collect();
                if r == cur && rng.below(2) == 0 {
                    // Near identity, so that a fold may fall under the 1e-5 threshold.
                    for i in 0..r {
                        for j in 0..r {
                            let base = if i == j { 1.0 } else { 0.0 };
                            m[(i * cur + j) as usize] = base + (rng.unit() - 0.5) * 2e-5;
                        }
                    }
                }
                let off = if rng.below(4) == 0 {
                    Some((0..r).map(|_| rng.unit() * 0.2 - 0.1).collect())
                } else {
                    None
                };
                return Spec::Mat { r, c: cur, m, off };
            }
            3 => return Spec::Gamma(cur),
            4 => return Spec::Clip(cur),
            5 if cur == 3 => return Spec::L2X,
            6 if cur == 3 => return Spec::X2L,
            7 if cur == 3 => return Spec::V2V4,
            8 if cur == 3 => return Spec::V4V2,
            9 if cur == 3 => return Spec::L2F,
            10 if cur == 3 => return Spec::F2L,
            11 if cur == 3 => return Spec::X2F,
            12 if cur == 3 => return Spec::F2X,
            _ => {}
        }
    }
}

/// Stage pairs that the pre-optimizer removes or folds, all 3 -> 3 channels.
fn gen_pair(rng: &mut Rng) -> Vec<Spec> {
    match rng.below(7) {
        0 => vec![Spec::L2X, Spec::X2L],
        1 => vec![Spec::X2L, Spec::L2X],
        2 => vec![Spec::V4V2, Spec::V2V4],
        3 => vec![Spec::V2V4, Spec::V4V2],
        4 => vec![Spec::L2F, Spec::F2L],
        5 => vec![Spec::X2F, Spec::F2X],
        _ => {
            // diag(s) then diag(1/s): their product is the identity within rounding.
            let s = 0.5 + rng.unit() * 2.0;
            let d = |v: f64| vec![v, 0.0, 0.0, 0.0, v, 0.0, 0.0, 0.0, v];
            vec![
                Spec::Mat { r: 3, c: 3, m: d(s), off: None },
                Spec::Mat { r: 3, c: 3, m: d(1.0 / s), off: None },
            ]
        }
    }
}

/// Returns (start channels, specs). The end channel count is the last stage's output (or start when empty).
fn gen_chain(rng: &mut Rng) -> (u32, Vec<Spec>) {
    let start = 1 + rng.below(4) as u32;
    let mut cur = start;
    let n = rng.below(10) as usize;
    let mut v: Vec<Spec> = Vec::new();
    while v.len() < n {
        if cur == 3 && rng.below(3) == 0 {
            v.extend(gen_pair(rng));
            continue;
        }
        let s = gen_spec(rng, cur);
        cur = s.n_out();
        v.push(s);
    }
    (start, v)
}

fn end_channels(start: u32, specs: &[Spec]) -> u32 {
    specs.last().map_or(start, |s| s.n_out())
}

/// Pipelines built the same way on both sides. Dropping frees the C one.
struct Both {
    r: Pipeline,
    c: CPipe,
}
impl Drop for Both {
    fn drop(&mut self) {
        unsafe { cmsPipelineFree(self.c) }
    }
}

fn build(ctx: &Context, start: u32, specs: &[Spec]) -> Both {
    let end = end_channels(start, specs);
    let mut r = Pipeline::new(start, end).unwrap();
    let c = unsafe { cmsPipelineAlloc(null_mut(), start, end) };
    assert!(!c.is_null());
    for s in specs {
        r.insert_stage(StageLoc::End, s.rust(ctx)).unwrap();
        let ok = unsafe { cmsPipelineInsertStage(c, 1, s.c()) };
        assert!(ok != 0, "C insert failed");
    }
    Both { r, c }
}

/// Flattened stage list: meta is [implements, n_in, n_out, has_offset] per stage, vals is 32 doubles per stage
/// (16 matrix coefficients, then 16 offset entries, zero padded).
type Dump = (Vec<u32>, Vec<f64>);

fn dump_rust(p: &Pipeline) -> Dump {
    let mut meta = Vec::new();
    let mut vals = Vec::new();
    for s in p.stages() {
        let (coeffs, offset): (&[f64], Option<&[f64]>) = match s.data() {
            StageData::Matrix { coeffs, offset } => (coeffs.as_slice(), offset.as_deref()),
            _ => (&[], None),
        };
        meta.extend([s.implements().0, s.input_channels(), s.output_channels(), offset.is_some() as u32]);
        let mut block = [0f64; 32];
        block[..coeffs.len()].copy_from_slice(coeffs);
        if let Some(o) = offset {
            block[16..16 + o.len()].copy_from_slice(o);
        }
        vals.extend_from_slice(&block);
    }
    (meta, vals)
}

fn dump_c(p: CPipe) -> Dump {
    let mut meta = vec![0u32; 4 * CAP];
    let mut vals = vec![0f64; 32 * CAP];
    let n = unsafe { ref_DumpStages(p, meta.as_mut_ptr(), vals.as_mut_ptr(), CAP as u32) } as usize;
    assert!(n <= CAP, "pipeline longer than the dump capacity");
    meta.truncate(4 * n);
    vals.truncate(32 * n);
    (meta, vals)
}

/// Compares the stage lists and the channel counts of the two pipelines.
fn same_pipeline(b: &Both) -> Result<(), TestCaseError> {
    let (mr, vr) = dump_rust(&b.r);
    let (mc, vc) = dump_c(b.c);
    prop_assert!(bits_eq(&mr, &mc).is_ok(), "meta differs: {:?}", bits_eq(&mr, &mc));
    prop_assert!(bits_eq(&vr, &vc).is_ok(), "vals differ: {:?}", bits_eq(&vr, &vc));
    let (in_r, out_r) = (b.r.input_channels(), b.r.output_channels());
    let (in_c, out_c) = unsafe { (cmsPipelineInputChannels(b.c), cmsPipelineOutputChannels(b.c)) };
    prop_assert_eq!((in_r, out_r), (in_c, out_c));
    Ok(())
}

const SIG_POOL: [u32; 12] = [
    0x69646E20, // Identity
    0x63767374, // CurveSet
    0x6D617466, // Matrix
    0x636C7020, // ClipNegatives
    0x78326C20, // Lab2XYZ
    0x6C327820, // XYZ2Lab
    0x32203420, // LabV2toV4
    0x34203220, // LabV4toV2
    0x64326C20, // Lab2FloatPCS
    0x6C326420, // FloatPCS2Lab
    0x64327820, // XYZ2FloatPCS
    0x78326420, // FloatPCS2XYZ
];

fn pick_sig(rng: &mut Rng) -> u32 {
    SIG_POOL[rng.below(SIG_POOL.len() as u64) as usize]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    /// PreOptimize: return value, stage list and channel counts, for random chains.
    #[test]
    fn pre_optimize_matches_c(seed in any::<u64>()) {
        let ctx = Context::new();
        let mut rng = Rng(seed | 1);
        let (start, specs) = gen_chain(&mut rng);
        let mut b = build(&ctx, start, &specs);
        let rr = pre_optimize(&mut b.r);
        let cr = unsafe { ref_PreOptimize(b.c) };
        prop_assert_eq!(rr, cr != 0);
        same_pipeline(&b)?;
    }

    /// _Remove1Op with a random signature.
    #[test]
    fn remove_1op_matches_c(seed in any::<u64>()) {
        let ctx = Context::new();
        let mut rng = Rng(seed | 1);
        let (start, specs) = gen_chain(&mut rng);
        let sig = pick_sig(&mut rng);
        let mut b = build(&ctx, start, &specs);
        let rr = remove_1op(&mut b.r, StageSig(sig));
        let cr = unsafe { ref_Remove1Op(b.c, sig) };
        prop_assert_eq!(rr, cr != 0);
        same_pipeline(&b)?;
    }

    /// _Remove2Op with two random signatures (equal ones included).
    #[test]
    fn remove_2op_matches_c(seed in any::<u64>()) {
        let ctx = Context::new();
        let mut rng = Rng(seed | 1);
        let (start, specs) = gen_chain(&mut rng);
        let (s1, s2) = (pick_sig(&mut rng), pick_sig(&mut rng));
        let mut b = build(&ctx, start, &specs);
        let rr = remove_2op(&mut b.r, StageSig(s1), StageSig(s2));
        let cr = unsafe { ref_Remove2Op(b.c, s1, s2) };
        prop_assert_eq!(rr, cr != 0);
        same_pipeline(&b)?;
    }

    /// _MultiplyMatrix on its own, including the early FALSE returns and the identity drop.
    #[test]
    fn multiply_matrix_matches_c(seed in any::<u64>()) {
        let ctx = Context::new();
        let mut rng = Rng(seed | 1);
        let (start, specs) = gen_chain(&mut rng);
        let mut b = build(&ctx, start, &specs);
        let rr = multiply_matrix(&mut b.r);
        let cr = unsafe { ref_MultiplyMatrix(b.c) };
        prop_assert_eq!(rr, cr != 0);
        same_pipeline(&b)?;
    }

    /// _RemoveElement at a random index of a random chain.
    #[test]
    fn remove_element_matches_c(seed in any::<u64>()) {
        let ctx = Context::new();
        let mut rng = Rng(seed | 1);
        let (start, specs) = gen_chain(&mut rng);
        if specs.is_empty() {
            return Ok(());
        }
        let idx = rng.below(specs.len() as u64) as usize;
        let mut b = build(&ctx, start, &specs);
        remove_element(b.r.stages_mut(), idx);
        let cr = unsafe { ref_RemoveElement(b.c, idx as u32) };
        prop_assert!(cr != 0);
        same_pipeline(&b)?;
    }
}

/// Values that sit on the 1e-5 threshold, and arbitrary bit patterns (NaN and infinities included).
fn near_threshold() -> impl Strategy<Value = f64> {
    prop_oneof![
        any::<u64>().prop_map(f64::from_bits),
        Just(0.0),
        Just(-0.0),
        Just(9.99999e-6),
        Just(9.9999975e-6),
        Just(1.0e-5),
        Just(-1.0e-5),
        Just(1.0000001e-5),
        Just(9.999999747378752e-6),
        Just(f64::NAN),
        Just(f64::INFINITY),
        (-3.0e-5f64..3.0e-5),
    ]
}

/// Small deviations from the identity, spread around the 1e-5 threshold.
fn small_dev() -> impl Strategy<Value = f64> {
    prop_oneof![
        (-3.0e-5f64..3.0e-5),
        Just(0.0),
        Just(9.99999e-6),
        Just(-9.99999e-6),
        Just(9.9999975e-6),
        Just(1.0e-5),
        Just(-1.0e-5),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100_000))]

    /// CloseEnoughFloat over arbitrary pairs and near the threshold.
    #[test]
    fn close_enough_float_matches_c(a in near_threshold(), d in near_threshold()) {
        let r = close_enough_float(a, d);
        let c = unsafe { ref_CloseEnoughFloat(a, d) };
        prop_assert_eq!(r, c != 0, "a={:e} b={:e}", a, d);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100_000))]

    /// isFloatMatrixIdentity on the identity plus small per-element deviations.
    #[test]
    fn is_float_matrix_identity_matches_c(dev in prop::collection::vec(small_dev(), 9)) {
        let mut m = [0f64; 9];
        for i in 0..9 {
            let base = if i % 4 == 0 { 1.0 } else { 0.0 };
            m[i] = base + dev[i];
        }
        let mt = Mat3([Vec3([m[0], m[1], m[2]]), Vec3([m[3], m[4], m[5]]), Vec3([m[6], m[7], m[8]])]);
        let r = is_float_matrix_identity(&mt);
        let c = unsafe { ref_isFloatMatrixIdentity(m.as_ptr()) };
        prop_assert_eq!(r, c != 0);
    }
}

#[test]
fn hand_chain_matches_c() {
    // Lab2XYZ, XYZ2Lab, then a diag(2) and diag(0.5) pair, then Clip. Everything but Clip disappears.
    let ctx = Context::new();
    let d = |v: f64| [v, 0.0, 0.0, 0.0, v, 0.0, 0.0, 0.0, v];
    let specs = vec![
        Spec::L2X,
        Spec::X2L,
        Spec::Mat { r: 3, c: 3, m: d(2.0).to_vec(), off: None },
        Spec::Mat { r: 3, c: 3, m: d(0.5).to_vec(), off: None },
        Spec::Clip(3),
    ];
    let mut b = build(&ctx, 3, &specs);
    assert!(pre_optimize(&mut b.r));
    assert_eq!(unsafe { ref_PreOptimize(b.c) }, 1);
    let (mr, vr) = dump_rust(&b.r);
    let (mc, vc) = dump_c(b.c);
    assert_eq!(mr, mc);
    assert!(bits_eq(&vr, &vc).is_ok());
    assert_eq!(mr.len(), 4);
}
