//! Differential tests for lut-pipeline against src/cmslut.c: allocation, insert/unlink/cat/dup,
//! structural return values, and 16-bit / float evaluation of random pipelines.
extern crate lcms_diff;

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::sig::StageSig;
use proptest::prelude::*;

type CStage = *mut c_void;
type CPipe = *mut c_void;

extern "C" {
    fn cmsPipelineAlloc(ctx: *mut c_void, i: u32, o: u32) -> CPipe;
    fn cmsPipelineFree(p: CPipe);
    fn cmsPipelineDup(p: CPipe) -> CPipe;
    fn cmsPipelineInsertStage(p: CPipe, loc: u32, s: CStage) -> i32;
    fn cmsPipelineUnlinkStage(p: CPipe, loc: u32, out: *mut CStage);
    fn cmsPipelineCat(a: CPipe, b: CPipe) -> i32;
    fn cmsPipelineEval16(i: *const u16, o: *mut u16, p: CPipe);
    fn cmsPipelineEvalFloat(i: *const f32, o: *mut f32, p: CPipe);
    fn cmsPipelineInputChannels(p: CPipe) -> u32;
    fn cmsPipelineOutputChannels(p: CPipe) -> u32;
    fn cmsPipelineStageCount(p: CPipe) -> u32;
    fn cmsPipelineSetSaveAs8bitsFlag(p: CPipe, on: i32) -> i32;
    fn cmsPipelineGetPtrToFirstStage(p: CPipe) -> CStage;
    fn cmsPipelineGetPtrToLastStage(p: CPipe) -> CStage;
    fn cmsStageType(s: CStage) -> u32;
    fn cmsStageFree(s: CStage);
    fn cmsStageAllocIdentity(ctx: *mut c_void, n: u32) -> CStage;
    fn cmsStageAllocMatrix(ctx: *mut c_void, r: u32, c: u32, m: *const f64, off: *const f64) -> CStage;
    fn _cmsStageClipNegatives(ctx: *mut c_void, n: u32) -> CStage;
    fn _cmsStageAllocLab2XYZ(ctx: *mut c_void) -> CStage;
    fn _cmsStageAllocXYZ2Lab(ctx: *mut c_void) -> CStage;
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

#[derive(Clone, Debug)]
enum Spec {
    Id(u32),
    Mat { r: u32, c: u32, m: Vec<f64>, off: Option<Vec<f64>> },
    Gamma(u32, f64),
    Clut { ni: u32, no: u32, g: u32, t: Vec<u16> },
    Clip(u32),
    L2X,
    X2L,
}

impl Spec {
    fn n_out(&self) -> u32 {
        match self {
            Spec::Id(n) | Spec::Gamma(n, _) | Spec::Clip(n) => *n,
            Spec::Mat { r, .. } => *r,
            Spec::Clut { no, .. } => *no,
            Spec::L2X | Spec::X2L => 3,
        }
    }
    fn rust(&self, ctx: &Context) -> Stage {
        match self {
            Spec::Id(n) => Stage::alloc_identity(*n).unwrap(),
            Spec::Mat { r, c, m, off } => Stage::alloc_matrix(*r, *c, m, off.as_deref()).unwrap(),
            Spec::Gamma(n, g) => {
                let cs: Vec<ToneCurve> = (0..*n).map(|_| ToneCurve::build_gamma(ctx, *g).unwrap()).collect();
                Stage::alloc_tone_curves(ctx, *n, Some(&cs)).unwrap()
            }
            Spec::Clut { ni, no, g, t } => Stage::alloc_clut_16bit(ctx, *g, *ni, *no, Some(t)).unwrap(),
            Spec::Clip(n) => Stage::alloc_clip_negatives(*n).unwrap(),
            Spec::L2X => Stage::alloc_lab2xyz(),
            Spec::X2L => Stage::alloc_xyz2lab(),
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
                Spec::Gamma(n, g) => {
                    let cs: Vec<*mut c_void> = (0..*n).map(|_| cmsBuildGamma(null_mut(), *g)).collect();
                    let s = cmsStageAllocToneCurves(null_mut(), *n, cs.as_ptr());
                    for c in cs {
                        cmsFreeToneCurve(c);
                    }
                    s
                }
                Spec::Clut { ni, no, g, t } => cmsStageAllocCLut16bit(null_mut(), *g, *ni, *no, t.as_ptr()),
                Spec::Clip(n) => _cmsStageClipNegatives(null_mut(), *n),
                Spec::L2X => _cmsStageAllocLab2XYZ(null_mut()),
                Spec::X2L => _cmsStageAllocXYZ2Lab(null_mut()),
            }
        }
    }
}

fn gen_spec(rng: &mut Rng, cur: u32) -> Spec {
    loop {
        match rng.below(7) {
            0 => return Spec::Id(cur),
            1 => {
                let r = 1 + rng.below(4) as u32;
                let m = (0..r * cur).map(|_| rng.unit() * 2.0 - 0.5).collect();
                let off = if rng.below(2) == 0 {
                    None
                } else {
                    Some((0..r).map(|_| rng.unit() * 0.2 - 0.1).collect())
                };
                return Spec::Mat { r, c: cur, m, off };
            }
            2 => return Spec::Gamma(cur, 0.5 + rng.unit() * 2.5),
            3 if cur <= 4 => {
                let no = 1 + rng.below(4) as u32;
                let g = 2 + rng.below(4) as u32;
                let n = (g.pow(cur) * no) as usize;
                let t = (0..n).map(|_| rng.next() as u16).collect();
                return Spec::Clut { ni: cur, no, g, t };
            }
            4 => return Spec::Clip(cur),
            5 if cur == 3 => return Spec::L2X,
            6 if cur == 3 => return Spec::X2L,
            _ => {}
        }
    }
}

/// A random chain of stage specs. If `broken`, one stage ignores the running channel count.
fn gen_chain(rng: &mut Rng, broken: bool) -> Vec<Spec> {
    let mut cur = 1 + rng.below(4) as u32;
    let n = rng.below(6) as usize;
    let bad = if broken && n > 0 { Some(rng.below(n as u64) as usize) } else { None };
    let mut v = Vec::new();
    for i in 0..n {
        let want = if Some(i) == bad { 1 + rng.below(4) as u32 } else { cur };
        let s = gen_spec(rng, want);
        cur = s.n_out();
        v.push(s);
    }
    v
}

struct Both {
    r: Pipeline,
    c: CPipe,
}
impl Drop for Both {
    fn drop(&mut self) {
        unsafe { cmsPipelineFree(self.c) }
    }
}

fn loc_c(l: StageLoc) -> u32 {
    match l {
        StageLoc::Begin => 0,
        StageLoc::End => 1,
    }
}

fn build(ctx: &Context, rng: &mut Rng, specs: &[Spec], n_in: u32, n_out: u32) -> Result<Both, TestCaseError> {
    let r = Pipeline::new(n_in, n_out).unwrap();
    let c = unsafe { cmsPipelineAlloc(null_mut(), n_in, n_out) };
    prop_assert!(!c.is_null());
    let mut b = Both { r, c };
    for s in specs {
        let loc = if rng.below(3) == 0 { StageLoc::Begin } else { StageLoc::End };
        let rr = b.r.insert_stage(loc, s.rust(ctx)).is_ok();
        let cr = unsafe { cmsPipelineInsertStage(b.c, loc_c(loc), s.c()) } != 0;
        prop_assert_eq!(rr, cr);
        same_shape(&b)?;
    }
    Ok(b)
}

fn same_shape(b: &Both) -> Result<(), TestCaseError> {
    unsafe {
        prop_assert_eq!(b.r.input_channels(), cmsPipelineInputChannels(b.c));
        prop_assert_eq!(b.r.output_channels(), cmsPipelineOutputChannels(b.c));
        prop_assert_eq!(b.r.stage_count(), cmsPipelineStageCount(b.c));
        let f = cmsPipelineGetPtrToFirstStage(b.c);
        let l = cmsPipelineGetPtrToLastStage(b.c);
        match (b.r.first_stage(), b.r.last_stage()) {
            (Some(rf), Some(rl)) => {
                prop_assert_eq!(rf.stage_type().0, cmsStageType(f));
                prop_assert_eq!(rl.stage_type().0, cmsStageType(l));
            }
            _ => prop_assert!(f.is_null() && l.is_null()),
        }
    }
    Ok(())
}

fn consistent(b: &Both) -> bool {
    b.r.stages().windows(2).all(|w| w[0].n_out == w[1].n_in)
}

fn compare_eval(b: &Both, rng: &mut Rng, n: usize) -> Result<(), TestCaseError> {
    let ni = b.r.input_channels() as usize;
    let no = b.r.output_channels() as usize;
    // C evaluates through an uninitialised `Storage` array; output channels the last stage does not write (or, with
    // no stages, channels beyond the inputs) are indeterminate in C (UB, platform-dependent) and zero in Rust.
    // Compare only the defined ones (DIVERGENCES.md, lut-pipeline).
    let defined = no.min(b.r.last_stage().map_or(ni, |st| st.n_out as usize));
    for k in 0..n {
        let i16: Vec<u16> = (0..ni)
            .map(|_| match (k, rng.below(8)) {
                (_, 0) => 0,
                (_, 1) => 65535,
                _ => rng.next() as u16,
            })
            .collect();
        let mut or = vec![0u16; no.max(1)];
        let mut oc = vec![0u16; no.max(1)];
        b.r.eval16(&i16, &mut or);
        unsafe { cmsPipelineEval16(i16.as_ptr(), oc.as_mut_ptr(), b.c) };
        prop_assert_eq!(&or[..defined], &oc[..defined]);

        let f: Vec<f32> = (0..ni).map(|_| (rng.unit() * 1.4 - 0.2) as f32).collect();
        let mut fr = vec![0f32; no.max(1)];
        let mut fc = vec![0f32; no.max(1)];
        b.r.eval_f32(&f, &mut fr);
        unsafe { cmsPipelineEvalFloat(f.as_ptr(), fc.as_mut_ptr(), b.c) };
        let (br, bc): (Vec<u32>, Vec<u32>) =
            (fr[..defined].iter().map(|x| x.to_bits()).collect(), fc[..defined].iter().map(|x| x.to_bits()).collect());
        prop_assert_eq!(br, bc);
    }
    Ok(())
}

#[test]
fn alloc_channel_limits() {
    for &(i, o) in &[(0, 0), (1, 3), (15, 15), (16, 3), (3, 16), (100, 100)] {
        let r = Pipeline::new(i, o);
        let c = unsafe { cmsPipelineAlloc(null_mut(), i, o) };
        assert_eq!(r.is_ok(), !c.is_null(), "{} {}", i, o);
        if !c.is_null() {
            unsafe { cmsPipelineFree(c) };
        }
    }
}

#[test]
fn empty_pipeline_all_u16() {
    let r = Pipeline::new(1, 1).unwrap();
    let c = unsafe { cmsPipelineAlloc(null_mut(), 1, 1) };
    for v in 0..=65535u16 {
        let (mut a, mut b) = ([0u16], [0u16]);
        r.eval16(&[v], &mut a);
        unsafe { cmsPipelineEval16(&v, b.as_mut_ptr(), c) };
        assert_eq!(a, b);
    }
    unsafe { cmsPipelineFree(c) };
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    #[test]
    fn build_and_eval(seed in 1u64..u64::MAX, broken in proptest::bool::weighted(0.25)) {
        let ctx = Context::new();
        let mut rng = Rng(seed);
        let specs = gen_chain(&mut rng, broken);
        let (ni, no) = (rng.below(5) as u32, rng.below(5) as u32);
        let b = build(&ctx, &mut rng, &specs, ni, no)?;
        if consistent(&b) {
            compare_eval(&b, &mut rng, 24)?;
        }
    }

    #[test]
    fn unlink_dup_cat_flag(seed in 1u64..u64::MAX, broken in proptest::bool::weighted(0.2)) {
        let ctx = Context::new();
        let mut rng = Rng(seed);
        let sa = gen_chain(&mut rng, broken);
        let sb = gen_chain(&mut rng, false);
        let mut a = build(&ctx, &mut rng, &sa, 3, 3)?;
        let b = build(&ctx, &mut rng, &sb, 3, 3)?;

        // Dup
        if consistent(&a) {
            let d = a.r.dup().unwrap();
            let dc = unsafe { cmsPipelineDup(a.c) };
            prop_assert!(!dc.is_null());
            let db = Both { r: d, c: dc };
            same_shape(&db)?;
            compare_eval(&db, &mut rng, 8)?;
        }

        // Flag
        let on = rng.below(2) as i32;
        let pr = a.r.set_save_as_8bits(on != 0);
        let pc = unsafe { cmsPipelineSetSaveAs8bitsFlag(a.c, on) } != 0;
        prop_assert_eq!(pr, pc);

        // Unlink
        for _ in 0..2 {
            let loc = if rng.below(2) == 0 { StageLoc::Begin } else { StageLoc::End };
            let ur = a.r.unlink_stage(loc);
            let mut uc: CStage = null_mut();
            unsafe { cmsPipelineUnlinkStage(a.c, loc_c(loc), &mut uc) };
            prop_assert_eq!(ur.is_some(), !uc.is_null());
            if let Some(s) = &ur {
                prop_assert_eq!(s.stage_type().0, unsafe { cmsStageType(uc) });
            }
            if !uc.is_null() { unsafe { cmsStageFree(uc) }; }
            same_shape(&a)?;
        }

        // Cat
        let rr = a.r.cat(&b.r).is_ok();
        let cr = unsafe { cmsPipelineCat(a.c, b.c) } != 0;
        prop_assert_eq!(rr, cr);
        same_shape(&a)?;
        if consistent(&a) {
            compare_eval(&a, &mut rng, 16)?;
        }
    }
}

#[test]
fn cat_both_empty_inherits_channels() {
    let mut a = Pipeline::new(1, 1).unwrap();
    let b = Pipeline::new(3, 4).unwrap();
    assert!(a.cat(&b).is_ok());
    let ca = unsafe { cmsPipelineAlloc(null_mut(), 1, 1) };
    let cb = unsafe { cmsPipelineAlloc(null_mut(), 3, 4) };
    assert!(unsafe { cmsPipelineCat(ca, cb) } != 0);
    unsafe {
        assert_eq!(a.input_channels(), cmsPipelineInputChannels(ca));
        assert_eq!(a.output_channels(), cmsPipelineOutputChannels(ca));
        cmsPipelineFree(ca);
        cmsPipelineFree(cb);
    }
}

#[test]
fn check_and_retrieve() {
    let mut p = Pipeline::new(3, 3).unwrap();
    p.insert_stage(StageLoc::End, Stage::alloc_identity(3).unwrap()).unwrap();
    p.insert_stage(StageLoc::End, Stage::alloc_clip_negatives(3).unwrap()).unwrap();
    assert_eq!(p.check_and_retrieve(&[StageSig::IDENTITY, StageSig::CLIP_NEGATIVES]), Some(vec![0, 1]));
    assert!(p.check_and_retrieve(&[StageSig::IDENTITY]).is_none());
    assert!(p.check_and_retrieve(&[StageSig::CLIP_NEGATIVES, StageSig::IDENTITY]).is_none());
}
