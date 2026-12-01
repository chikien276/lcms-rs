//! Optimization, rendering-intent and full-transform plug-ins of `testbed/testplugin.c`
//! (unit `test-plugin-opt-intent-xform`).
//!
//! C: `FastEvaluateCurves`, `MyOptimize`, `MyNewIntent`, `TrancendentalTransform`, `TransformFactory`
//! and the three plug-in sample structs. The `Check*` bodies are in `plugin_opt_intent_xform.rs` (core) and
//! in the diff test, which includes this file by path.
#![allow(dead_code)]

use lcms_core::format::{PixelFormat, Stride, TYPE_GRAY_8};
use lcms_core::intents::link::default_icc_intents;
use lcms_core::intents::IntentLinker;
use lcms_core::lut::{OptimizedEval16, Pipeline, Stage, StageLoc};
use lcms_core::opt::Optimizer;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, StageSig, FLAGS_NOCACHE, INTENT_PERCEPTUAL};
use lcms_core::xform::{Transform, TransformFactory, TransformKernel};
use lcms_core::{Context, Plugin, Result};
use std::sync::Arc;

/// C: `INTENT_DECEPTIVE`
pub const INTENT_DECEPTIVE: u32 = 300;

/// C: `FastEvaluateCurves`
#[derive(Clone)]
pub struct FastEvaluateCurves;

impl OptimizedEval16 for FastEvaluateCurves {
    fn eval16(&self, input: &[u16], out: &mut [u16]) {
        out[0] = input[0];
    }
    fn box_clone(&self) -> Option<Box<dyn OptimizedEval16>> {
        // C passes a NULL DupDataFn: the evaluator does not survive a pipeline dup.
        None
    }
}

/// C: `MyOptimize`
pub struct MyOptimize;

impl Optimizer for MyOptimize {
    fn optimize(
        &self,
        _ctx: &Context,
        lut: &mut Pipeline,
        _intent: u32,
        _in_fmt: &mut PixelFormat,
        _out_fmt: &mut PixelFormat,
        flags: &mut u32,
    ) -> bool {
        // Only curves in this LUT? All are identities?
        for mpe in lut.stages() {
            if mpe.stage_type() != StageSig::CURVE_SET {
                return false;
            }
            let curves = match mpe.curve_set() {
                Some(c) => c,
                None => return false,
            };
            if curves.len() != 1 {
                return false;
            }
            if curves[0].estimate_gamma(0.1) > 1.0 {
                return false;
            }
        }
        *flags |= FLAGS_NOCACHE;
        lut.set_optimized(Box::new(FastEvaluateCurves));
        true
    }
}

/// C: `MyNewIntent`. The C `ICCIntents[256]` array becomes a `Vec`.
pub struct MyNewIntent;

impl IntentLinker for MyNewIntent {
    fn link(
        &self,
        ctx: &Context,
        intents: &[u32],
        profiles: &[&Profile],
        bpc: &[bool],
        adapt: &[f64],
        flags: u32,
    ) -> Result<Pipeline> {
        let icc: Vec<u32> =
            intents.iter().map(|&i| if i == INTENT_DECEPTIVE { INTENT_PERCEPTUAL } else { i }).collect();
        let n = profiles.len();
        if profiles[0].color_space() != ColorSpaceSig::GRAY || profiles[n - 1].color_space() != ColorSpaceSig::GRAY {
            return default_icc_intents(ctx, &icc, profiles, bpc, adapt, flags);
        }
        let mut result = Pipeline::new(1, 1)?;
        result.insert_stage(StageLoc::Begin, Stage::alloc_identity(1)?)?;
        Ok(result)
    }
}

/// C: `TrancendentalTransform`. Writes 0x42 per pixel (one byte per pixel: correct for Gray8 output only).
pub struct TrancendentalTransform;

impl TransformKernel for TrancendentalTransform {
    fn run(&self, _x: &Transform, _input: &[u8], out: &mut [u8], ppl: u32, lines: u32, _stride: &Stride) {
        // C is called once per line with Size = pixels per line; with one line this is `Size` bytes.
        let n = (ppl as usize * lines as usize).min(out.len());
        out[..n].fill(0x42);
    }
}

/// C: `TransformFactory`
pub struct TransformFactoryGray8;

impl TransformFactory for TransformFactoryGray8 {
    fn make(
        &self,
        _ctx: &Context,
        _lut: &mut Option<Pipeline>,
        _in_fmt: &mut PixelFormat,
        out_fmt: &mut PixelFormat,
        _flags: &mut u32,
    ) -> Option<Box<dyn TransformKernel>> {
        if *out_fmt == TYPE_GRAY_8 {
            Some(Box::new(TrancendentalTransform))
        } else {
            None
        }
    }
}

/// Which sample plug-in to install.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sample {
    None,
    Optimization,
    Intent,
    FullTransform,
}

/// Registers the sample plug-in in `ctx`, like `cmsPluginTHR(ctx, &XxxPluginSample)`.
pub fn install(ctx: &mut Context, s: Sample) {
    match s {
        Sample::None => {}
        Sample::Optimization => ctx.register(Plugin::Optimization(Arc::new(MyOptimize))).unwrap(),
        Sample::Intent => ctx
            .register(Plugin::RenderingIntent {
                intent: INTENT_DECEPTIVE,
                description: "bypass gray to gray rendering intent".into(),
                link: Arc::new(MyNewIntent),
            })
            .unwrap(),
        Sample::FullTransform => ctx.register(Plugin::Transform(Arc::new(TransformFactoryGray8))).unwrap(),
    }
}
