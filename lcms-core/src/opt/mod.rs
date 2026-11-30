//! Optimizations. C: cmsopt.c. Units: opt-simple (pre), opt-evaluators-basic (eval), opt-prelin8, opt-resample-support/opt-resample
//! (resample), opt-join-curves (curves), opt-linearize, opt-matshaper, opt-registry (this file).
//!
//! This file holds the optimizer registry and the entry point `optimize_pipeline` (C: `_cmsOptimizePipeline`). The
//! built-in list keeps the C order: joining curves, matrix-shaper, linearization, resampling. Each built-in lives in
//! its own module; the forwarders below name them until those units land.
use crate::context::{Context, Plugin};
use crate::error::Result;
use crate::format::PixelFormat;
use crate::lut::Pipeline;
use crate::sig::{StageSig, FLAGS_FORCE_CLUT, FLAGS_NOOPTIMIZE};
use alloc::boxed::Box;
use alloc::sync::Arc;
use alloc::vec::Vec;

pub mod curves;
pub mod eval;
pub mod linearize;
pub mod matshaper;
pub mod pre;
pub mod prelin8;
pub mod resample;

use eval::OptEval;

pub trait Optimizer: Send + Sync {
    /// Returns true if it optimized. May replace the pipeline and change the formats or flags (C in/out params).
    fn optimize(
        &self,
        ctx: &Context,
        lut: &mut Pipeline,
        intent: u32,
        in_fmt: &mut PixelFormat,
        out_fmt: &mut PixelFormat,
        flags: &mut u32,
    ) -> bool;
}

/// C: `_cmsOPToptimizeFn` for the built-in optimizations (the plugin trait above has the same contract).
pub type OptimizeFn = fn(&Context, &mut Pipeline, u32, &mut PixelFormat, &mut PixelFormat, &mut u32) -> bool;

/// C: `DefaultOptimization`, in C order. The first one that returns true wins.
const DEFAULT_OPTIMIZATIONS: [OptimizeFn; 4] = [
    curves::optimize_by_joining_curves,
    matshaper::optimize_matrix_shaper,
    builtin_computing_linearization,
    builtin_resampling,
];

fn builtin_computing_linearization(
    ctx: &Context,
    lut: &mut Pipeline,
    intent: u32,
    in_fmt: &mut PixelFormat,
    out_fmt: &mut PixelFormat,
    flags: &mut u32,
) -> bool {
    linearize::optimize_by_computing_linearization(ctx, lut, intent, in_fmt, out_fmt, flags)
}

/// C: `OptimizeByResampling` as a built-in optimizer.
fn builtin_resampling(
    ctx: &Context,
    lut: &mut Pipeline,
    intent: u32,
    in_fmt: &mut PixelFormat,
    out_fmt: &mut PixelFormat,
    flags: &mut u32,
) -> bool {
    resample::optimize_by_resampling(ctx, lut, intent, in_fmt, out_fmt, flags)
}

/// Installs the identity evaluator on an empty pipeline. C: `_cmsPipelineSetOptimizationParameters(Lut, FastIdentity16, ...)`.
fn install_identity(lut: &mut Pipeline) {
    let n_channels = lut.input_channels();
    lut.set_optimized(Box::new(OptEval::Identity { n_channels }));
}

/// C: `_cmsOptimizePipeline` (src/cmsopt.c). Rewrites `lut` in place, and may change `in_fmt`, `out_fmt` and `flags`.
///
/// Order of checks, as in C:
/// 1. `FLAGS_FORCE_CLUT`: run the pre-optimizer (its result is ignored), then the resampling optimizer only.
/// 2. An empty pipeline gets the identity evaluator and the result is `true`.
/// 3. A pipeline holding a named-color stage is not optimized (`false`). The pre-optimizer has not run yet.
/// 4. The pre-optimizer runs. If that leaves an empty pipeline, the identity evaluator is installed (`true`).
/// 5. `FLAGS_NOOPTIMIZE` gives `false`, keeping all precision.
/// 6. Plugin optimizers, newest first, then the built-ins. The first one that succeeds gives `true`.
/// 7. Otherwise the result is the pre-optimizer's result, as in C (`AnySuccess`).
pub fn optimize_pipeline(
    ctx: &Context,
    lut: &mut Pipeline,
    intent: u32,
    in_fmt: &mut PixelFormat,
    out_fmt: &mut PixelFormat,
    flags: &mut u32,
) -> bool {
    if *flags & FLAGS_FORCE_CLUT != 0 {
        pre::pre_optimize(lut);
        return builtin_resampling(ctx, lut, intent, in_fmt, out_fmt, flags);
    }

    if lut.stage_count() == 0 {
        install_identity(lut);
        return true;
    }

    // Named color pipelines cannot be optimized.
    if lut.stages().iter().any(|s| s.ty == StageSig::NAMED_COLOR) {
        return false;
    }

    let any_success = pre::pre_optimize(lut);

    if lut.stage_count() == 0 {
        install_identity(lut);
        return true;
    }

    // Do not optimize, keep all precision.
    if *flags & FLAGS_NOOPTIMIZE != 0 {
        return false;
    }

    // Plug-in optimizations, most recently registered first. The first success ends the search.
    for o in ctx.optimizer_plugins() {
        if o.optimize(ctx, lut, intent, in_fmt, out_fmt, flags) {
            return true;
        }
    }

    // Built-in optimizations, in C order.
    for f in DEFAULT_OPTIMIZATIONS {
        if f(ctx, lut, intent, in_fmt, out_fmt, flags) {
            return true;
        }
    }

    // Only the simple (pre-) optimizations succeeded.
    any_success
}

/// C: `_cmsRegisterOptimizationPlugin` (src/cmsopt.c). `Some` prepends the optimizer, so the newest is tried first.
/// `None` is C's NULL `Data`, which clears the optimizer list. Registering needs no separate failure path in Rust.
pub fn register_optimization(ctx: &mut Context, o: Option<Arc<dyn Optimizer>>) -> Result<()> {
    match o {
        None => {
            Arc::make_mut(&mut ctx.0).optimizers.clear();
            Ok(())
        }
        Some(o) => ctx.register(Plugin::Optimization(o)),
    }
}

/// C: `DupPluginOptimizationList` and `_cmsAllocOptimizationPluginChunk` (src/cmsopt.c). The C context copy walks the
/// linked list node by node. Here the list is a `Vec` of shared `Arc`s, so the copy is a `Vec` clone with the same order.
/// `Context::clone` and `Context::dup` already do this, so this function is only a named view of that copy.
pub fn dup_plugin_optimization_list(src: &Context) -> Vec<Arc<dyn Optimizer>> {
    src.optimizer_plugins().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{TYPE_RGB_8, TYPE_RGB_FLT};
    use crate::gamma::ToneCurve;
    use crate::lut::{Stage, StageLoc};
    use core::sync::atomic::{AtomicU32, Ordering};

    /// A plug-in that ORs a marker bit into the flags and returns a fixed result. Counts its calls.
    struct Marker {
        bit: u32,
        ret: bool,
        calls: Arc<AtomicU32>,
    }
    impl Optimizer for Marker {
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
            self.ret
        }
    }

    fn clip_pipe() -> Pipeline {
        let mut p = Pipeline::new(3, 3).unwrap();
        p.insert_stage(StageLoc::End, Stage::alloc_clip_negatives(3).unwrap()).unwrap();
        p
    }

    fn gamma_pipe(ctx: &Context) -> Pipeline {
        let g = ToneCurve::build_gamma(ctx, 2.2).unwrap();
        let curves = [g.clone(), g.clone(), g];
        let mut p = Pipeline::new(3, 3).unwrap();
        p.insert_stage(StageLoc::End, Stage::alloc_tone_curves(ctx, 3, Some(&curves)).unwrap()).unwrap();
        p
    }

    #[test]
    fn empty_pipeline_gets_identity() {
        let ctx = Context::new();
        let mut p = Pipeline::new(3, 3).unwrap();
        let (mut i, mut o, mut f) = (TYPE_RGB_8, TYPE_RGB_8, 0u32);
        assert!(optimize_pipeline(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!((i, o, f), (TYPE_RGB_8, TYPE_RGB_8, 0));
        let mut out = [0u16; 3];
        p.eval16(&[1, 2, 0xffff], &mut out);
        assert_eq!(out, [1, 2, 0xffff]);
    }

    #[test]
    fn identity_stages_collapse_to_identity() {
        let ctx = Context::new();
        let mut p = Pipeline::new(3, 3).unwrap();
        p.insert_stage(StageLoc::End, Stage::alloc_identity(3).unwrap()).unwrap();
        let (mut i, mut o, mut f) = (TYPE_RGB_8, TYPE_RGB_8, 0u32);
        assert!(optimize_pipeline(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!(p.stage_count(), 0);
    }

    #[test]
    fn named_color_is_rejected_before_pre_optimize() {
        let ctx = Context::new();
        // A named-color stage takes one input channel, so the chain starts at one channel.
        let mut p = Pipeline::new(1, 3).unwrap();
        p.insert_stage(StageLoc::End, Stage::alloc_identity(1).unwrap()).unwrap();
        let list = crate::named::NamedColorList::alloc(1, 3, b"", b"").unwrap();
        p.insert_stage(StageLoc::End, Stage::alloc_named_color(&list, false)).unwrap();
        let (mut i, mut o, mut f) = (TYPE_RGB_8, TYPE_RGB_8, 0u32);
        assert!(!optimize_pipeline(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        // PreOptimize did not run, so the identity is still there.
        assert_eq!(p.stage_count(), 2);
    }

    #[test]
    fn noopt_keeps_pipeline_after_pre_optimize() {
        let ctx = Context::new();
        let mut p = clip_pipe();
        let (mut i, mut o, mut f) = (TYPE_RGB_8, TYPE_RGB_8, FLAGS_NOOPTIMIZE);
        assert!(!optimize_pipeline(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!(p.stage_count(), 1);
        assert_eq!(f, FLAGS_NOOPTIMIZE);
    }

    #[test]
    fn plugin_newest_first_and_short_circuits() {
        let mut ctx = Context::new();
        let (a_calls, b_calls) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        register_optimization(&mut ctx, Some(Arc::new(Marker { bit: 0x1000, ret: true, calls: a_calls.clone() }))).unwrap();
        register_optimization(&mut ctx, Some(Arc::new(Marker { bit: 0x2000, ret: true, calls: b_calls.clone() }))).unwrap();
        let mut p = clip_pipe();
        let (mut i, mut o, mut f) = (TYPE_RGB_8, TYPE_RGB_8, 0u32);
        assert!(optimize_pipeline(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!(f, 0x2000, "newest plug-in ran and its success ended the chain");
        assert_eq!(b_calls.load(Ordering::SeqCst), 1);
        assert_eq!(a_calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn plugin_false_falls_through_to_builtin() {
        let mut ctx = Context::new();
        let calls = Arc::new(AtomicU32::new(0));
        register_optimization(&mut ctx, Some(Arc::new(Marker { bit: 0x1000, ret: false, calls: calls.clone() }))).unwrap();
        // A gamma curve set is joined by the first built-in, so the matrix-shaper stub is never reached.
        let mut p = gamma_pipe(&ctx);
        let (mut i, mut o, mut f) = (TYPE_RGB_8, TYPE_RGB_8, 0u32);
        assert!(optimize_pipeline(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(f & 0x1000, 0x1000);
        assert_ne!(f & crate::sig::FLAGS_NOCACHE, 0, "joined curves set NOCACHE");
    }

    #[test]
    fn register_none_clears_optimizers() {
        let mut ctx = Context::new();
        let calls = Arc::new(AtomicU32::new(0));
        register_optimization(&mut ctx, Some(Arc::new(Marker { bit: 1, ret: true, calls: calls.clone() }))).unwrap();
        assert_eq!(ctx.optimizer_plugins().len(), 1);
        register_optimization(&mut ctx, None).unwrap();
        assert!(ctx.optimizer_plugins().is_empty());
        assert_eq!(dup_plugin_optimization_list(&ctx).len(), 0);
    }

    #[test]
    fn dup_keeps_order_and_is_independent() {
        let mut ctx = Context::new();
        let calls = Arc::new(AtomicU32::new(0));
        register_optimization(&mut ctx, Some(Arc::new(Marker { bit: 1, ret: true, calls: calls.clone() }))).unwrap();
        let copy = ctx.dup(None);
        register_optimization(&mut ctx, None).unwrap();
        assert_eq!(copy.optimizer_plugins().len(), 1);
        assert_eq!(dup_plugin_optimization_list(&copy).len(), 1);
    }

    #[test]
    fn float_plugin_success_ends_search_before_builtins() {
        // Float formats make every built-in return false, and a plug-in success never reaches them.
        let mut ctx = Context::new();
        let calls = Arc::new(AtomicU32::new(0));
        register_optimization(&mut ctx, Some(Arc::new(Marker { bit: 4, ret: true, calls: calls.clone() }))).unwrap();
        let mut p = gamma_pipe(&ctx);
        let (mut i, mut o, mut f) = (TYPE_RGB_FLT, TYPE_RGB_FLT, 0u32);
        assert!(optimize_pipeline(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
        assert_eq!(f, 4);
        assert_eq!(p.stage_count(), 1);
    }

    #[test]
    fn force_clut_runs_resampling() {
        let ctx = Context::new();
        let mut p = clip_pipe();
        let (mut i, mut o, mut f) = (TYPE_RGB_8, TYPE_RGB_8, FLAGS_FORCE_CLUT);
        let _ = optimize_pipeline(&ctx, &mut p, 0, &mut i, &mut o, &mut f);
    }

    #[test]
    fn non_optimizable_falls_to_any_success() {
        let ctx = Context::new();
        let mut p = clip_pipe();
        let (mut i, mut o, mut f) = (TYPE_RGB_8, TYPE_RGB_8, 0u32);
        let _ = optimize_pipeline(&ctx, &mut p, 0, &mut i, &mut o, &mut f);
    }
}
