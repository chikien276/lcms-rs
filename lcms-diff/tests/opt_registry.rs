//! Differential tests for opt-registry: `_cmsOptimizePipeline` and the optimizer registry (src/cmsopt.c), against the
//! C reference through `lcms-diff/c/shim_opt.c`. Pipelines are built identically on both sides. The C side runs
//! `_cmsOptimizePipeline` (directly, or on a context with C plug-ins), and the Rust side runs `optimize_pipeline`
//! (with Rust plug-ins). Compared: return value, formats, flags, stage list, and 16-bit evaluation of the result.
//!
//! Built-in optimizers that have not landed yet are reached only by the cases that ignore a `STUB(...)`.
extern crate lcms_diff;

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use lcms_core::context::Context;
use lcms_core::format::{PixelFormat, TYPE_RGB_16, TYPE_RGB_8, TYPE_RGB_FLT};
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::named::NamedColorList;
use lcms_core::opt::{dup_plugin_optimization_list, optimize_pipeline, register_optimization, Optimizer};
use lcms_core::sig::{FLAGS_FORCE_CLUT, FLAGS_NOCACHE, FLAGS_NOOPTIMIZE};
use lcms_diff::cmp::bits_eq;
use proptest::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

type CStage = *mut c_void;
type CPipe = *mut c_void;

extern "C" {
    fn cmsPipelineAlloc(ctx: *mut c_void, i: u32, o: u32) -> CPipe;
    fn cmsPipelineFree(p: CPipe);
    fn cmsPipelineInsertStage(p: CPipe, loc: u32, s: CStage) -> i32;
    fn cmsPipelineEval16(i: *const u16, o: *mut u16, p: CPipe);
    fn cmsStageAllocIdentity(ctx: *mut c_void, n: u32) -> CStage;
    fn cmsStageAllocMatrix(ctx: *mut c_void, r: u32, c: u32, m: *const f64, off: *const f64) -> CStage;
    fn _cmsStageClipNegatives(ctx: *mut c_void, n: u32) -> CStage;

    // lcms-diff/c/shim_opt.c
    fn ref_OptimizePipeline(lut: *mut CPipe, intent: u32, input: *mut u32, output: *mut u32, flags: *mut u32) -> i32;
    fn ref_OptimizePipelinePlugins(
        use_b: i32,
        lut: *mut CPipe,
        intent: u32,
        input: *mut u32,
        output: *mut u32,
        flags: *mut u32,
    ) -> i32;
    fn ref_insert_named(p: CPipe, use_pcs: u32) -> i32;
    fn ref_insert_gamma(p: CPipe, gamma: f64, n: u32) -> i32;
    fn ref_DumpStages(p: CPipe, meta: *mut u32, vals: *mut f64, cap: u32) -> u32;
}

const CAP: usize = 64;
const SET_NOOPT: u32 = FLAGS_NOOPTIMIZE;

/// A pipeline on both sides. `c` is replaced by the C optimizer when it rebuilds, so `Drop` frees whatever is current.
struct Both {
    r: Pipeline,
    c: CPipe,
    n_in: u32,
    n_out: u32,
}

impl Drop for Both {
    fn drop(&mut self) {
        unsafe { cmsPipelineFree(self.c) }
    }
}

/// One stage of a generated chain. Built the same way on both sides.
#[derive(Clone, Debug)]
enum Item {
    Id,
    /// Row-major 3x3 matrix.
    Mat { m: [f64; 9] },
    Clip,
    /// Three gamma curves. C uses `cmsBuildGamma`.
    Gamma(f64),
}

impl Item {
    fn rust(&self, ctx: &Context) -> Stage {
        match self {
            Item::Id => Stage::alloc_identity(3).unwrap(),
            Item::Mat { m } => Stage::alloc_matrix(3, 3, m, None).unwrap(),
            Item::Clip => Stage::alloc_clip_negatives(3).unwrap(),
            Item::Gamma(g) => {
                let c = ToneCurve::build_gamma(ctx, *g).unwrap();
                let cs = [c.clone(), c.clone(), c];
                Stage::alloc_tone_curves(ctx, 3, Some(&cs)).unwrap()
            }
        }
    }

    fn c(&self) -> CStage {
        unsafe {
            match self {
                Item::Id => cmsStageAllocIdentity(null_mut(), 3),
                Item::Mat { m } => cmsStageAllocMatrix(null_mut(), 3, 3, m.as_ptr(), null()),
                Item::Clip => _cmsStageClipNegatives(null_mut(), 3),
                // Built by the shim, so the C side inserts the stage itself. Returned as null here.
                Item::Gamma(_) => null_mut(),
            }
        }
    }
}

fn build(ctx: &Context, items: &[Item]) -> Both {
    let mut r = Pipeline::new(3, 3).unwrap();
    let c = unsafe { cmsPipelineAlloc(null_mut(), 3, 3) };
    assert!(!c.is_null());
    for it in items {
        r.insert_stage(StageLoc::End, it.rust(ctx)).unwrap();
        match it {
            Item::Gamma(g) => {
                let ok = unsafe { ref_insert_gamma(c, *g, 3) };
                assert!(ok != 0, "C gamma insert failed");
            }
            _ => {
                let ok = unsafe { cmsPipelineInsertStage(c, 1, it.c()) };
                assert!(ok != 0, "C insert failed");
            }
        }
    }
    Both { r, c, n_in: 3, n_out: 3 }
}

/// Flattened stage list: meta is [implements, n_in, n_out, has_offset] per stage. vals holds 32 doubles per stage
/// (matrix coefficients, then the offset). Only matrix payloads have values.
type Dump = (Vec<u32>, Vec<f64>);

fn dump_rust(p: &Pipeline) -> Dump {
    use lcms_core::lut::StageData;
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

/// Outcome of one optimization on one side, for comparison.
#[derive(Debug, PartialEq)]
struct Outcome {
    ret: bool,
    input: u32,
    output: u32,
    flags: u32,
}

/// Runs the optimizer on the C side and returns the outcome. `both.c` is updated to the rebuilt pipeline.
fn run_c(both: &mut Both, intent: u32, input: u32, output: u32, flags: u32) -> Outcome {
    let (mut i, mut o, mut f) = (input, output, flags);
    let mut p = both.c;
    let ret = unsafe { ref_OptimizePipeline(&mut p, intent, &mut i, &mut o, &mut f) } != 0;
    both.c = p;
    Outcome { ret, input: i, output: o, flags: f }
}

fn run_c_plugins(both: &mut Both, use_b: bool, intent: u32, input: u32, output: u32, flags: u32) -> Outcome {
    let (mut i, mut o, mut f) = (input, output, flags);
    let mut p = both.c;
    let ret = unsafe { ref_OptimizePipelinePlugins(use_b as i32, &mut p, intent, &mut i, &mut o, &mut f) } != 0;
    both.c = p;
    Outcome { ret, input: i, output: o, flags: f }
}

fn run_rust(ctx: &Context, both: &mut Both, intent: u32, input: u32, output: u32, flags: u32) -> Outcome {
    let (mut i, mut o, mut f) = (PixelFormat(input), PixelFormat(output), flags);
    let ret = optimize_pipeline(ctx, &mut both.r, intent, &mut i, &mut o, &mut f);
    Outcome { ret, input: i.0, output: o.0, flags: f }
}

/// Compares the stage lists and channel counts of both sides after optimization.
fn same_stages(both: &Both) -> Result<(), TestCaseError> {
    let (mr, vr) = dump_rust(&both.r);
    let (mc, vc) = dump_c(both.c);
    prop_assert!(bits_eq(&mr, &mc).is_ok(), "stage meta differs: rust {:?} c {:?}", mr, mc);
    prop_assert!(bits_eq(&vr, &vc).is_ok(), "matrix values differ: {:?}", bits_eq(&vr, &vc));
    Ok(())
}

/// Compares 16-bit evaluation of both sides on the given vectors. Each side is evaluated through its own
/// optimized evaluator (C `cmsPipelineEval16`, Rust `Pipeline::eval16`).
fn same_eval(both: &Both, inputs: &[[u16; 3]]) -> Result<(), TestCaseError> {
    for v in inputs {
        let mut ro = [0u16; 3];
        let mut co = [0u16; 3];
        both.r.eval16(&v[..both.n_in as usize], &mut ro[..both.n_out as usize]);
        unsafe { cmsPipelineEval16(v.as_ptr(), co.as_mut_ptr(), both.c) };
        prop_assert!(ro == co, "eval differs at {:?}: rust {:?} c {:?}", v, ro, co);
    }
    Ok(())
}

/// Probe inputs: corners, the 0x7f00 alarm-like values, and random values from the proptest seed.
fn probes(seed: &[[u16; 3]]) -> Vec<[u16; 3]> {
    let mut v = vec![[0, 0, 0], [0xffff, 0xffff, 0xffff], [0xffff, 0, 0x8000], [1, 0x7f00, 0xfe01]];
    v.extend_from_slice(seed);
    v
}

const FORMATS: [u32; 3] = [TYPE_RGB_8.0, TYPE_RGB_16.0, TYPE_RGB_FLT.0];

fn diag(s: f64) -> [f64; 9] {
    [s, 0.0, 0.0, 0.0, s, 0.0, 0.0, 0.0, s]
}

fn arb_probe() -> impl Strategy<Value = [u16; 3]> {
    (any::<u16>(), any::<u16>(), any::<u16>()).prop_map(|(a, b, c)| [a, b, c])
}

/// Chain of identities, clip stages and 3x3 matrices (some within the 1e-5 identity threshold).
fn arb_chain() -> impl Strategy<Value = Vec<Item>> {
    let item = prop_oneof![
        3 => Just(Item::Id),
        2 => (0.5f64..2.0).prop_map(|s| Item::Mat { m: diag(s) }),
        1 => Just(Item::Mat { m: [1.0, 2e-6, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0] }),
        2 => Just(Item::Clip),
    ];
    prop::collection::vec(item, 0..6)
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    /// With NOOPTIMIZE set, the only pipelines that come back as `true` are empty ones after PreOptimize. Any
    /// other chain returns `false` after the pre-optimizer, with the same stage list on both sides.
    #[test]
    fn noopt_matches_c(
        items in arb_chain(),
        fmt in 0usize..3,
        out_fmt in 0usize..3,
        intent in 0u32..4,
        extra_flags in any::<u32>(),
        seeds in prop::collection::vec(arb_probe(), 0..6),
    ) {
        let ctx = Context::new();
        let mut both = build(&ctx, &items);
        let flags = SET_NOOPT | (extra_flags & !(FLAGS_FORCE_CLUT | SET_NOOPT));
        let input = FORMATS[fmt];
        let output = FORMATS[out_fmt];
        let c = run_c(&mut both, intent, input, output, flags);
        let r = run_rust(&ctx, &mut both, intent, input, output, flags);
        prop_assert_eq!(&r, &c);
        same_stages(&both)?;
        same_eval(&both, &probes(&seeds))?;
    }

    /// A chain that PreOptimize empties (identities, and inverse diagonal pairs) gives the identity evaluator
    /// on both sides, without reaching a built-in optimizer.
    #[test]
    fn emptied_by_pre_matches_c(
        s in 0.5f64..2.0,
        pairs in 0usize..3,
        ids in 0usize..3,
        fmt in 0usize..3,
        seeds in prop::collection::vec(arb_probe(), 0..8),
    ) {
        let ctx = Context::new();
        let mut items = Vec::new();
        for _ in 0..pairs {
            items.push(Item::Mat { m: diag(s) });
            items.push(Item::Mat { m: diag(1.0 / s) });
        }
        for _ in 0..ids {
            items.push(Item::Id);
        }
        let mut both = build(&ctx, &items);
        let c = run_c(&mut both, 0, FORMATS[fmt], FORMATS[fmt], 0);
        let r = run_rust(&ctx, &mut both, 0, FORMATS[fmt], FORMATS[fmt], 0);
        prop_assert_eq!(&r, &c);
        prop_assert!(c.ret);
        prop_assert_eq!(both.r.stage_count(), 0);
        same_stages(&both)?;
        same_eval(&both, &probes(&seeds))?;
    }

    /// A named-color stage makes `_cmsOptimizePipeline` return FALSE before PreOptimize runs, so an identity in
    /// front of it stays. Both sides agree on the flags, formats and stages.
    #[test]
    fn named_color_matches_c(
        leading_id in any::<bool>(),
        use_pcs in any::<bool>(),
        flags in any::<u32>(),
    ) {
        let ctx = Context::new();
        let list = NamedColorList::alloc(2, 3, b"", b"").unwrap();
        let mut r = Pipeline::new(1, 3).unwrap();
        let c = unsafe { cmsPipelineAlloc(null_mut(), 1, 3) };
        if leading_id {
            r.insert_stage(StageLoc::End, Stage::alloc_identity(1).unwrap()).unwrap();
            let ok = unsafe { cmsPipelineInsertStage(c, 1, cmsStageAllocIdentity(null_mut(), 1)) };
            prop_assert!(ok != 0);
        }
        r.insert_stage(StageLoc::End, Stage::alloc_named_color(&list, use_pcs)).unwrap();
        let ok = unsafe { ref_insert_named(c, use_pcs as u32) };
        prop_assert!(ok != 0);
        let mut both = Both { r, c, n_in: 1, n_out: 3 };
        let (ri, ro, rf) = (TYPE_RGB_8.0, TYPE_RGB_8.0, flags & !FLAGS_FORCE_CLUT);
        let cr = run_c(&mut both, 0, ri, ro, rf);
        let rr = run_rust(&ctx, &mut both, 0, ri, ro, rf);
        prop_assert_eq!(&rr, &cr);
        prop_assert!(!cr.ret);
        same_stages(&both)?;
    }

    /// Plug-ins run after the pre-optimizer and before the built-ins. The newest one wins and ends the search.
    /// Both sides see the same flags, formats and stage list.
    #[test]
    fn plugin_chain_matches_c(
        use_b in any::<bool>(),
        with_id in any::<bool>(),
        base_flags in 0u32..0x100,
    ) {
        let mut ctx = Context::new();
        let (a_calls, b_calls) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        register_optimization(&mut ctx, Some(Arc::new(RustMarker { bit: 0x1000, calls: a_calls.clone() }))).unwrap();
        if use_b {
            register_optimization(&mut ctx, Some(Arc::new(RustMarker { bit: 0x2000, calls: b_calls.clone() }))).unwrap();
        }
        let mut items = vec![Item::Clip];
        if with_id {
            items.insert(0, Item::Id);
        }
        let mut both = build(&ctx, &items);
        let (ri, ro) = (TYPE_RGB_8.0, TYPE_RGB_8.0);
        // FORCE_CLUT and NOOPTIMIZE would skip the plug-ins, so they are not part of this case.
        let flags = base_flags & !(FLAGS_FORCE_CLUT | SET_NOOPT);
        let cr = run_c_plugins(&mut both, use_b, 0, ri, ro, flags);
        let rr = run_rust(&ctx, &mut both, 0, ri, ro, flags);
        prop_assert_eq!(&rr, &cr);
        prop_assert!(cr.ret);
        // The newest plug-in returns true, so only it runs.
        prop_assert_eq!(b_calls.load(Ordering::SeqCst), use_b as u32);
        prop_assert_eq!(a_calls.load(Ordering::SeqCst), (!use_b) as u32);
        same_stages(&both)?;
    }

    /// A gamma curve set and 8/16-bit formats: the first built-in (joining curves) succeeds, so the result is one
    /// curve-set stage with NOCACHE. The registry must return that result and install the same evaluator as C.
    #[test]
    fn joined_gamma_matches_c(
        g in prop::sample::select(vec![2.2f64, 1.8, 0.45, 3.0]),
        fmt_in in prop::sample::select(vec![TYPE_RGB_8.0, TYPE_RGB_16.0]),
        fmt_out in prop::sample::select(vec![TYPE_RGB_8.0, TYPE_RGB_16.0]),
        flags in 0u32..0x100,
        seeds in prop::collection::vec(arb_probe(), 0..8),
    ) {
        let ctx = Context::new();
        let mut both = build(&ctx, &[Item::Gamma(g)]);
        let cr = run_c(&mut both, 0, fmt_in, fmt_out, flags & !(FLAGS_FORCE_CLUT | SET_NOOPT));
        let rr = run_rust(&ctx, &mut both, 0, fmt_in, fmt_out, flags & !(FLAGS_FORCE_CLUT | SET_NOOPT));
        prop_assert_eq!(&rr, &cr);
        prop_assert!(cr.ret);
        prop_assert!(cr.flags & FLAGS_NOCACHE != 0);
        prop_assert_eq!(both.r.stage_count(), 1);
        same_stages(&both)?;
        same_eval(&both, &probes(&seeds))?;
    }
}

/// Rust plug-in that ORs a marker bit into the flags and returns true. Counts its calls.
struct RustMarker {
    bit: u32,
    calls: Arc<AtomicU32>,
}

impl Optimizer for RustMarker {
    fn optimize(
        &self,
        _ctx: &Context,
        _lut: &mut Pipeline,
        _intent: u32,
        _in: &mut PixelFormat,
        _out: &mut PixelFormat,
        flags: &mut u32,
    ) -> bool {
        self.calls.fetch_add(1, Ordering::SeqCst);
        *flags |= self.bit;
        true
    }
}

#[test]
fn dup_plugin_list_has_no_extra_entries() {
    let ctx = Context::new();
    assert!(dup_plugin_optimization_list(&ctx).is_empty());
}

#[test]
fn force_clut_matches_c() {
    let ctx = Context::new();
    let mut both = build(&ctx, &[Item::Clip]);
    let f = FLAGS_FORCE_CLUT;
    let cr = run_c(&mut both, 0, TYPE_RGB_8.0, TYPE_RGB_8.0, f);
    let rr = run_rust(&ctx, &mut both, 0, TYPE_RGB_8.0, TYPE_RGB_8.0, f);
    assert_eq!(rr, cr);
}

#[test]
fn clip_chain_falls_through_all_builtins_matches_c() {
    let ctx = Context::new();
    let mut both = build(&ctx, &[Item::Clip]);
    let cr = run_c(&mut both, 0, TYPE_RGB_8.0, TYPE_RGB_8.0, 0);
    let rr = run_rust(&ctx, &mut both, 0, TYPE_RGB_8.0, TYPE_RGB_8.0, 0);
    assert_eq!(rr, cr);
}
