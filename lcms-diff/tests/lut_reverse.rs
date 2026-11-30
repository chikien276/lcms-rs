//! Differential tests for lut-reverse-eval: cmsPipelineEvalReverseFloat vs the C reference.
extern crate lcms_diff;

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{Pipeline, Stage, StageLoc};

type CStage = *mut c_void;
type CPipe = *mut c_void;

extern "C" {
    fn cmsPipelineAlloc(ctx: *mut c_void, i: u32, o: u32) -> CPipe;
    fn cmsPipelineFree(p: CPipe);
    fn cmsPipelineInsertStage(p: CPipe, loc: u32, s: CStage) -> i32;
    fn cmsPipelineEvalReverseFloat(t: *const f32, r: *mut f32, h: *const f32, p: CPipe) -> i32;
    fn cmsStageAllocMatrix(ctx: *mut c_void, r: u32, c: u32, m: *const f64, off: *const f64) -> CStage;
    fn cmsBuildGamma(ctx: *mut c_void, g: f64) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsStageAllocToneCurves(ctx: *mut c_void, n: u32, c: *const *mut c_void) -> CStage;
    fn cmsStageAllocCLut16bit(ctx: *mut c_void, g: u32, i: u32, o: u32, t: *const u16) -> CStage;
}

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

enum Spec {
    Mat { r: u32, c: u32, m: Vec<f64>, off: Option<Vec<f64>> },
    Gamma(u32, f64),
    Clut { ni: u32, g: u32, t: Vec<u16> },
}

impl Spec {
    fn rust(&self, ctx: &Context) -> Stage {
        match self {
            Spec::Mat { r, c, m, off } => Stage::alloc_matrix(*r, *c, m, off.as_deref()).unwrap(),
            Spec::Gamma(n, g) => {
                let cs: Vec<ToneCurve> = (0..*n).map(|_| ToneCurve::build_gamma(ctx, *g).unwrap()).collect();
                Stage::alloc_tone_curves(ctx, *n, Some(&cs)).unwrap()
            }
            Spec::Clut { ni, g, t } => Stage::alloc_clut_16bit(ctx, *g, *ni, 3, Some(t)).unwrap(),
        }
    }
    fn c(&self) -> CStage {
        unsafe {
            match self {
                Spec::Mat { r, c, m, off } => {
                    cmsStageAllocMatrix(null_mut(), *r, *c, m.as_ptr(), off.as_ref().map_or(null(), |o| o.as_ptr()))
                }
                Spec::Gamma(n, g) => {
                    let cs: Vec<*mut c_void> = (0..*n).map(|_| cmsBuildGamma(null_mut(), *g)).collect();
                    let s = cmsStageAllocToneCurves(null_mut(), *n, cs.as_ptr());
                    for c in cs {
                        cmsFreeToneCurve(c);
                    }
                    s
                }
                Spec::Clut { ni, g, t } => cmsStageAllocCLut16bit(null_mut(), *g, *ni, 3, t.as_ptr()),
            }
        }
    }
}

fn build(specs: &[Spec], n_in: u32) -> (Pipeline, CPipe) {
    let ctx = Context::new();
    let mut r = Pipeline::new(n_in, 3).unwrap();
    let c = unsafe { cmsPipelineAlloc(null_mut(), n_in, 3) };
    for s in specs {
        r.insert_stage(StageLoc::End, s.rust(&ctx)).unwrap();
        assert!(unsafe { cmsPipelineInsertStage(c, 1, s.c()) } != 0);
    }
    (r, c)
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

fn compare(r: &Pipeline, c: CPipe, rng: &mut Rng, n_in: usize, n: usize) {
    for _ in 0..n {
        let target: Vec<f32> = (0..4).map(|_| (rng.unit() * 1.3 - 0.15) as f32).collect();
        let hint: Vec<f32> = (0..3).map(|_| rng.unit() as f32).collect();
        let use_hint = rng.below(2) == 0;
        let mut rr = [-7.0f32; 4];
        let mut rc = [-7.0f32; 4];
        let okr = r.eval_reverse_f32(&target, &mut rr, if use_hint { Some(&hint) } else { None });
        let okc = unsafe {
            cmsPipelineEvalReverseFloat(target.as_ptr(), rc.as_mut_ptr(), if use_hint { hint.as_ptr() } else { null() }, c)
        } != 0;
        assert_eq!(okr, okc);
        assert_eq!(bits(&rr[..n_in]), bits(&rc[..n_in]), "target {:?} hint {:?}", target, hint);
    }
}

#[test]
fn random_3to3_and_4to3() {
    let mut rng = Rng(0x1234_5678_9abc_def1);
    for iter in 0..400 {
        let n_in = if iter % 2 == 0 { 3u32 } else { 4 };
        let mut specs = Vec::new();
        match rng.below(3) {
            0 if n_in == 3 => specs.push(Spec::Gamma(n_in, 0.6 + rng.unit() * 2.0)),
            0 | 1 => {
                let m = (0..3 * n_in).map(|_| rng.unit() * 2.0 - 0.5).collect();
                specs.push(Spec::Mat { r: 3, c: n_in, m, off: None });
            }
            _ => {
                let g = 3 + rng.below(3) as u32;
                // smooth-ish monotone table plus noise
                let n = (g.pow(n_in) * 3) as usize;
                let t = (0..n).map(|k| ((k * 977) as u16).wrapping_add(rng.below(2000) as u16)).collect();
                specs.push(Spec::Clut { ni: n_in, g, t });
            }
        }
        if rng.below(2) == 0 {
            specs.push(Spec::Gamma(3, 0.5 + rng.unit() * 2.0));
        }
        let (r, c) = build(&specs, n_in);
        compare(&r, c, &mut rng, n_in as usize, 40);
        unsafe { cmsPipelineFree(c) };
    }
}

#[test]
fn singular_jacobian_returns_false() {
    // constant output: zero matrix
    let specs = [Spec::Mat { r: 3, c: 3, m: vec![0.0; 9], off: Some(vec![0.5, 0.5, 0.5]) }];
    let (r, c) = build(&specs, 3);
    let mut rng = Rng(77);
    compare(&r, c, &mut rng, 3, 10);
    let mut out = [0f32; 4];
    assert!(!r.eval_reverse_f32(&[0.1, 0.2, 0.3, 0.0], &mut out, None));
    unsafe { cmsPipelineFree(c) };
}

#[test]
fn unsupported_channels() {
    let r = Pipeline::new(1, 3).unwrap();
    let c = unsafe { cmsPipelineAlloc(null_mut(), 1, 3) };
    let mut o = [0f32; 4];
    let mut oc = [0f32; 4];
    assert!(!r.eval_reverse_f32(&[0.0; 4], &mut o, None));
    assert_eq!(unsafe { cmsPipelineEvalReverseFloat([0f32; 4].as_ptr(), oc.as_mut_ptr(), null(), c) }, 0);
    unsafe { cmsPipelineFree(c) };
}

#[test]
fn identity_exact_match_and_dense_targets() {
    let specs = [Spec::Gamma(3, 1.0)];
    let (r, c) = build(&specs, 3);
    let mut rng = Rng(99);
    compare(&r, c, &mut rng, 3, 2000);
    unsafe { cmsPipelineFree(c) };
}
