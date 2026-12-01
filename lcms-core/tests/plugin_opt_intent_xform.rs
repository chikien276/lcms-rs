//! Testbed port, optimization / rendering intent / full-transform plug-ins (unit `test-plugin-opt-intent-xform`).
//!
//! C: `testbed/testplugin.c` `CheckOptimizationPlugin`, `CheckIntentPlugin`, `CheckTransformPlugin`.
//! Each installs a plug-in in a context, dups it twice (the plug-in must survive), builds Gray8 linearization
//! device links with `cmsBuildGamma` curves and transforms the bytes `{10, 20, 30, 40}`. Bit-exact comparison
//! against C is in `lcms-diff/tests/testbed_plugin_opt_intent_xform.rs`.
mod common;

use common::plugin_opt_intent_xform::*;
use lcms_core::format::{TYPE_GRAY_8, TYPE_RGB_8};
use lcms_core::gamma::ToneCurve;
use lcms_core::sig::{ColorSpaceSig, INTENT_PERCEPTUAL};
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::create_linearization_device_link;
use lcms_core::xform::Transform;
use lcms_core::Context;

/// Builds the context chain of the C checks: ctx -> dup -> dup.
fn chain(s: Sample) -> Context {
    let mut ctx = Context::new();
    install(&mut ctx, s);
    let cpy = ctx.dup(None);
    cpy.dup(None)
}

/// Gray8 transform from a `g1` link to a `g2` link (`g2 == None` reuses the first profile).
fn gray8(s: Sample, g1: f64, g2: Option<f64>, intent: u32, input: &[u8]) -> Vec<u8> {
    let ctx = chain(s);
    let l1 = ToneCurve::build_gamma(&ctx, g1).unwrap();
    let h1 = create_linearization_device_link(&ctx, ColorSpaceSig::GRAY, &[l1]).unwrap();
    let h2 = g2.map(|g| {
        let l2 = ToneCurve::build_gamma(&ctx, g).unwrap();
        create_linearization_device_link(&ctx, ColorSpaceSig::GRAY, &[l2]).unwrap()
    });
    let x = Transform::new(&ctx, &h1, TYPE_GRAY_8, Some(h2.as_ref().unwrap_or(&h1)), TYPE_GRAY_8, intent, 0).unwrap();
    let mut out = vec![0u8; input.len()];
    x.apply(input, &mut out, input.len() as u32);
    out
}

const IN: [u8; 4] = [10, 20, 30, 40];

/// C: `CheckOptimizationPlugin`
#[test]
fn check_optimization_plugin() {
    assert_eq!(gray8(Sample::Optimization, 1.0, None, INTENT_PERCEPTUAL, &IN), IN);
}

/// Negative case: gamma 2.2 is rejected by `MyOptimize`, so the regular path is used (still no plug-in output).
#[test]
fn optimization_plugin_declines_non_identity() {
    let all: Vec<u8> = (0..=255).collect();
    let with = gray8(Sample::Optimization, 2.2, None, INTENT_PERCEPTUAL, &all);
    let without = gray8(Sample::None, 2.2, None, INTENT_PERCEPTUAL, &all);
    assert_eq!(with, without);
}

/// All 256 inputs through the identity optimization.
#[test]
fn optimization_plugin_identity_all_bytes() {
    let all: Vec<u8> = (0..=255).collect();
    assert_eq!(gray8(Sample::Optimization, 1.0, None, INTENT_PERCEPTUAL, &all), all);
}

/// C: `CheckIntentPlugin`. Intent 300 between gray profiles bypasses the data.
#[test]
fn check_intent_plugin() {
    assert_eq!(gray8(Sample::Intent, 3.0, Some(0.1), INTENT_DECEPTIVE, &IN), IN);
}

/// Without the bypass (perceptual intent), the same links do change the data.
#[test]
fn intent_plugin_perceptual_uses_default_path() {
    let all: Vec<u8> = (0..=255).collect();
    let with = gray8(Sample::Intent, 3.0, Some(0.1), INTENT_PERCEPTUAL, &all);
    let without = gray8(Sample::None, 3.0, Some(0.1), INTENT_PERCEPTUAL, &all);
    assert_eq!(with, without);
    assert_ne!(with, all);
}

/// Intent 300 with RGB profiles falls through to the default intents (perceptual).
#[test]
fn intent_plugin_rgb_falls_through() {
    let rgb: Vec<u8> = (0..=255u8).flat_map(|v| [v, v.wrapping_mul(3), v.wrapping_add(77)]).collect();
    let run = |s: Sample, intent: u32| {
        let ctx = chain(s);
        let p = create_srgb_profile(&ctx).unwrap();
        let x = Transform::new(&ctx, &p, TYPE_RGB_8, Some(&p), TYPE_RGB_8, intent, 0).unwrap();
        let mut out = vec![0u8; rgb.len()];
        x.apply(&rgb, &mut out, 256);
        out
    };
    assert_eq!(run(Sample::Intent, INTENT_DECEPTIVE), run(Sample::None, INTENT_PERCEPTUAL));
}

/// C: `CheckTransformPlugin`
#[test]
fn check_transform_plugin() {
    assert_eq!(gray8(Sample::FullTransform, 1.0, None, INTENT_PERCEPTUAL, &IN), [0x42; 4]);
}

/// The factory only claims Gray8 output: RGB8 output falls back to the default transform.
#[test]
fn transform_plugin_declines_rgb8() {
    let rgb: Vec<u8> = (0..=255u8).flat_map(|v| [v, v ^ 0x55, v.wrapping_add(9)]).collect();
    let run = |s: Sample| {
        let ctx = chain(s);
        let p = create_srgb_profile(&ctx).unwrap();
        let x = Transform::new(&ctx, &p, TYPE_RGB_8, Some(&p), TYPE_RGB_8, INTENT_PERCEPTUAL, 0).unwrap();
        let mut out = vec![0u8; rgb.len()];
        x.apply(&rgb, &mut out, 256);
        out
    };
    assert_eq!(run(Sample::FullTransform), run(Sample::None));
}
