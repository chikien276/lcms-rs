//! Differential tests for the optimization, intent and full-transform plug-ins (unit `test-plugin-opt-intent-xform`).
//!
//! C side: `c/shim_plugin_opt_intent_xform.c` holds the plug-ins of `testbed/testplugin.c` verbatim and the
//! bodies of `CheckOptimizationPlugin`, `CheckIntentPlugin` and `CheckTransformPlugin`. The Rust plug-ins are in
//! `lcms-core/tests/common/plugin_opt_intent_xform.rs`, included here by path. Outputs are compared bit-exactly.
#![allow(dead_code)]
#[path = "../../lcms-core/tests/common/plugin_opt_intent_xform.rs"]
mod plugin_opt_intent_xform;

use lcms_core::format::{TYPE_GRAY_8, TYPE_RGB_8};
use lcms_core::gamma::ToneCurve;
use lcms_core::sig::{ColorSpaceSig, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC};
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::create_linearization_device_link;
use lcms_core::xform::Transform;
use lcms_core::Context;
use plugin_opt_intent_xform::*;

extern "C" {
    fn poi_gray8(plugin: i32, g1: f64, g2: f64, intent: u32, input: *const u8, out: *mut u8, n: u32) -> i32;
    fn poi_rgb8(plugin: i32, intent: u32, input: *const u8, out: *mut u8, n: u32) -> i32;
}

fn code(s: Sample) -> i32 {
    match s {
        Sample::None => 0,
        Sample::Optimization => 1,
        Sample::Intent => 2,
        Sample::FullTransform => 3,
    }
}

fn chain(s: Sample) -> Context {
    let mut ctx = Context::new();
    install(&mut ctx, s);
    ctx.dup(None).dup(None)
}

fn rust_gray8(s: Sample, g1: f64, g2: Option<f64>, intent: u32, input: &[u8]) -> Vec<u8> {
    let ctx = chain(s);
    let h1 = create_linearization_device_link(&ctx, ColorSpaceSig::GRAY, &[ToneCurve::build_gamma(&ctx, g1).unwrap()]).unwrap();
    let h2 = g2.map(|g| {
        create_linearization_device_link(&ctx, ColorSpaceSig::GRAY, &[ToneCurve::build_gamma(&ctx, g).unwrap()]).unwrap()
    });
    let x = Transform::new(&ctx, &h1, TYPE_GRAY_8, Some(h2.as_ref().unwrap_or(&h1)), TYPE_GRAY_8, intent, 0).unwrap();
    let mut out = vec![0u8; input.len()];
    x.apply(input, &mut out, input.len() as u32);
    out
}

fn c_gray8(s: Sample, g1: f64, g2: Option<f64>, intent: u32, input: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; input.len()];
    let ok = unsafe { poi_gray8(code(s), g1, g2.unwrap_or(-1.0), intent, input.as_ptr(), out.as_mut_ptr(), input.len() as u32) };
    assert_eq!(ok, 1, "C transform creation failed");
    out
}

fn rgb_input() -> Vec<u8> {
    (0..=255u8).flat_map(|v| [v, v.wrapping_mul(3), v.wrapping_add(77)]).collect()
}

fn rust_rgb8(s: Sample, intent: u32, input: &[u8]) -> Vec<u8> {
    let ctx = chain(s);
    let p = create_srgb_profile(&ctx).unwrap();
    let x = Transform::new(&ctx, &p, TYPE_RGB_8, Some(&p), TYPE_RGB_8, intent, 0).unwrap();
    let mut out = vec![0u8; input.len()];
    x.apply(input, &mut out, (input.len() / 3) as u32);
    out
}

fn c_rgb8(s: Sample, intent: u32, input: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; input.len()];
    let ok = unsafe { poi_rgb8(code(s), intent, input.as_ptr(), out.as_mut_ptr(), (input.len() / 3) as u32) };
    assert_eq!(ok, 1);
    out
}

fn all_bytes() -> Vec<u8> {
    (0..=255).collect()
}

#[test]
fn optimization_plugin_matches_c() {
    let all = all_bytes();
    for g in [1.0, 0.5, 2.2, 3.0] {
        assert_eq!(
            rust_gray8(Sample::Optimization, g, None, INTENT_PERCEPTUAL, &all),
            c_gray8(Sample::Optimization, g, None, INTENT_PERCEPTUAL, &all),
            "gamma {g}"
        );
    }
    // CheckOptimizationPlugin input
    let i = [10u8, 20, 30, 40];
    assert_eq!(rust_gray8(Sample::Optimization, 1.0, None, 0, &i), c_gray8(Sample::Optimization, 1.0, None, 0, &i));
    assert_eq!(c_gray8(Sample::Optimization, 1.0, None, 0, &i), i);
}

#[test]
fn intent_plugin_gray_matches_c() {
    let all = all_bytes();
    for (g1, g2) in [(3.0, 0.1), (1.0, 1.0), (2.2, 0.45)] {
        for intent in [INTENT_DECEPTIVE, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC] {
            assert_eq!(
                rust_gray8(Sample::Intent, g1, Some(g2), intent, &all),
                c_gray8(Sample::Intent, g1, Some(g2), intent, &all),
                "g1={g1} g2={g2} intent={intent}"
            );
        }
    }
    let i = [10u8, 20, 30, 40];
    assert_eq!(c_gray8(Sample::Intent, 3.0, Some(0.1), INTENT_DECEPTIVE, &i), i);
}

#[test]
fn intent_plugin_rgb_fallthrough_matches_c() {
    let rgb = rgb_input();
    for intent in [INTENT_DECEPTIVE, INTENT_PERCEPTUAL] {
        assert_eq!(rust_rgb8(Sample::Intent, intent, &rgb), c_rgb8(Sample::Intent, intent, &rgb), "intent {intent}");
    }
}

#[test]
fn transform_plugin_matches_c() {
    let all = all_bytes();
    assert_eq!(
        rust_gray8(Sample::FullTransform, 1.0, None, INTENT_PERCEPTUAL, &all),
        c_gray8(Sample::FullTransform, 1.0, None, INTENT_PERCEPTUAL, &all)
    );
    let i = [10u8, 20, 30, 40];
    assert_eq!(c_gray8(Sample::FullTransform, 1.0, None, 0, &i), [0x42; 4]);
    // Non gray8 output: falls back to the default transform.
    let rgb = rgb_input();
    assert_eq!(rust_rgb8(Sample::FullTransform, 0, &rgb), c_rgb8(Sample::FullTransform, 0, &rgb));
}

#[test]
fn c_reference_linked() {
    assert!(unsafe { lcms_diff::ffi::cmsGetEncodedCMMversion() } > 0);
}
