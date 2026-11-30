//! Testbed port, curve joining checks (unit `test-gamma-join`).
//!
//! C: `testbed/testcms2.c` lines 2641-2875 (`CheckJointCurves`, `CheckJointCurvesDescending`,
//! `CheckFToneCurvePoint`, `CheckReverseDegenerated`, `Build_sRGBGamma`, `CombineGammaFloat`,
//! `CombineGamma16`, `CheckJointFloatCurves_sRGB`, `CheckJoint16Curves_sRGB`, `CheckJointCurvesSShaped`).
//! The differential comparison against the C library is in `lcms-diff/tests/testbed_gamma_join.rs`.
mod common;

use common::*;
use lcms_core::fixed::quantize_val;
use lcms_core::gamma::ToneCurve;
use lcms_core::Context;

fn e(x: lcms_core::Error) -> String {
    format!("{x:?}")
}

/// C: `CheckJointCurves`.
#[test]
fn check_joint_curves() {
    check("Join curves", |h| {
        let fwd = ToneCurve::build_gamma(&h.ctx, 3.0).map_err(e)?;
        let rev = ToneCurve::build_gamma(&h.ctx, 3.0).map_err(e)?;
        let res = ToneCurve::join(&h.ctx, &fwd, &rev, 256).map_err(e)?;
        if !res.is_linear() {
            return Err("Joining same curve twice does not result in a linear ramp".into());
        }
        Ok(())
    });
}

/// C: `CheckJointCurvesDescending`. The C test pokes `Table16` and `Segments[0].Type = 0`; a curve built
/// from the flipped table has no parametric segment, so reverse takes the same table path.
#[test]
fn check_joint_curves_descending() {
    check("Join curves descending", |h| {
        let g = ToneCurve::build_gamma(&h.ctx, 2.2).map_err(e)?;
        let flipped: Vec<u16> = g.table16()[..4096].iter().map(|&v| 0xffff - v).collect();
        let fwd = ToneCurve::build_tabulated16(&h.ctx, &flipped).map_err(e)?;
        let rev = fwd.reverse(&h.ctx).map_err(e)?;
        let res = ToneCurve::join(&h.ctx, &rev, &rev, 256).map_err(e)?;
        if !res.is_linear() {
            return Err("descending join is not linear".into());
        }
        Ok(())
    });
}

/// C: `CheckFToneCurvePoint`.
fn check_point(c: &ToneCurve, point: u16, value: i32) -> bool {
    (value - c.eval16(point) as i32).abs() < 2
}

/// C: `CheckReverseDegenerated`.
#[test]
fn check_reverse_degenerated() {
    check("Join curves degenerated", |h| {
        let tab: [u16; 16] = [
            0, 0, 0, 0, 0, 0x5555, 0x6666, 0x7777, 0x8888, 0x9999, 0xffff, 0xffff, 0xffff, 0xffff, 0xffff,
            0xffff,
        ];
        let p = ToneCurve::build_tabulated16(&h.ctx, &tab).map_err(e)?;
        let g = p.reverse(&h.ctx).map_err(e)?;
        if !check_point(&g, 0x5555, 0x5555) || !check_point(&g, 0x7777, 0x7777) {
            return Err("degenerated reverse: mid points".into());
        }
        if !check_point(&g, 0x0000, 0x4444) {
            return Err("degenerated reverse: first point".into());
        }
        if !check_point(&g, 0xFFFF, 0xFFFF) {
            return Err("degenerated reverse: last point".into());
        }
        Ok(())
    });
}

/// C: `Build_sRGBGamma`.
fn build_srgb_gamma(ctx: &Context) -> ToneCurve {
    let p = [2.4, 1. / 1.055, 0.055 / 1.055, 1. / 12.92, 0.04045];
    ToneCurve::build_parametric(ctx, 4, &p).expect("sRGB curve")
}

/// C: `CombineGammaFloat`. `f * 65535.0` is a double multiply of a float.
fn combine_gamma_float(ctx: &Context, g1: &ToneCurve, g2: &ToneCurve) -> ToneCurve {
    let mut tab = [0u16; 256];
    for (i, t) in tab.iter_mut().enumerate() {
        let f = i as f32 / 255.0f32;
        let f = g2.eval_f32(g1.eval_f32(f));
        *t = lcms_core::math::floor(f as f64 * 65535.0 + 0.5) as u16;
    }
    ToneCurve::build_tabulated16(ctx, &tab).expect("tabulated")
}

/// C: `CombineGamma16`.
fn combine_gamma16(ctx: &Context, g1: &ToneCurve, g2: &ToneCurve) -> ToneCurve {
    let mut tab = [0u16; 256];
    for (i, t) in tab.iter_mut().enumerate() {
        let w = quantize_val(i as f64, 256);
        *t = g2.eval16(g1.eval16(w));
    }
    ToneCurve::build_tabulated16(ctx, &tab).expect("tabulated")
}

/// C: `CheckJointFloatCurves_sRGB`.
#[test]
fn check_joint_float_curves_srgb() {
    check("Join curves sRGB (Float)", |h| {
        let fwd = build_srgb_gamma(&h.ctx);
        let rev = fwd.reverse(&h.ctx).map_err(e)?;
        let res = combine_gamma_float(&h.ctx, &fwd, &rev);
        if !res.is_linear() {
            return Err("sRGB float join is not linear".into());
        }
        Ok(())
    });
}

/// C: `CheckJoint16Curves_sRGB`.
#[test]
fn check_joint16_curves_srgb() {
    check("Join curves sRGB (16 bits)", |h| {
        let fwd = build_srgb_gamma(&h.ctx);
        let rev = fwd.reverse(&h.ctx).map_err(e)?;
        let res = combine_gamma16(&h.ctx, &fwd, &rev);
        if !res.is_linear() {
            return Err("sRGB 16-bit join is not linear".into());
        }
        Ok(())
    });
}

/// C: `CheckJointCurvesSShaped`. `Reverse` is computed but unused in C (only freed).
#[test]
fn check_joint_curves_sshaped() {
    check("Join curves sigmoidal", |h| {
        let fwd = ToneCurve::build_parametric(&h.ctx, 108, &[3.2]).map_err(e)?;
        let _rev = fwd.reverse(&h.ctx).map_err(e)?;
        let res = ToneCurve::join(&h.ctx, &fwd, &fwd, 4096).map_err(e)?;
        if !res.is_linear() {
            return Err("sigmoidal self-join is not linear".into());
        }
        Ok(())
    });
}
