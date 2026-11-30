//! Testbed port, 3D interpolation checks (unit `test-interp3d`).
//!
//! C: `testbed/testcms2.c` lines 1160-1536 (`Check3DinterpolationFloatTetrahedral`,
//! `...FloatTrilinear`, `...Tetrahedral16`, `...Trilinear16` and the `Ex(h)austive` variants).
//! The exhaustive checks (255^3 evaluations) are `#[ignore]`, matching the C `--exhaustive` switch.
//! Bit-exact comparison against the C kernels lives in `lcms-diff/tests/testbed_interp3d.rs`.
mod common;

use common::*;
use lcms_core::intrp::InterpParams;
use lcms_core::sig::{CMS_LERP_FLAGS_16BITS, CMS_LERP_FLAGS_FLOAT, CMS_LERP_FLAGS_TRILINEAR};

#[rustfmt::skip]
const FLOAT_TABLE: [f32; 24] = [
    0.0, 0.0, 0.0,   0.0, 0.0, 0.25,
    0.0, 0.5, 0.0,   0.0, 0.5, 0.25,
    1.0, 0.0, 0.0,   1.0, 0.0, 0.25,
    1.0, 0.5, 0.0,   1.0, 0.5, 0.25,
];

#[rustfmt::skip]
const TABLE16: [u16; 24] = [
    0, 0, 0,          0, 0, 0xffff,
    0, 0xffff, 0,     0, 0xffff, 0xffff,
    0xffff, 0, 0,     0xffff, 0, 0xffff,
    0xffff, 0xffff, 0, 0xffff, 0xffff, 0xffff,
];

fn float_params(h: &Harness, flags: u32) -> Result<InterpParams, String> {
    InterpParams::new_uniform(&h.ctx, 2, 3, 3, flags).map_err(|e| format!("{e:?}"))
}

fn check_float_point(h: &mut Harness, p: &InterpParams, input: [f32; 3]) -> TestResult {
    let mut out = [0f32; 3];
    p.eval_f32(&FLOAT_TABLE, &input, &mut out);
    h.is_good_fixed15_16("Channel 1", out[0] as f64, input[0] as f64)?;
    h.is_good_fixed15_16("Channel 2", out[1] as f64, (input[1] / 2.0) as f64)?;
    h.is_good_fixed15_16("Channel 3", out[2] as f64, (input[2] / 4.0) as f64)
}

fn check_word_point(h: &mut Harness, p: &InterpParams, input: [u16; 3]) -> TestResult {
    let mut out = [0u16; 3];
    p.eval16(&TABLE16, &input, &mut out);
    h.is_good_word("Channel 1", out[0], input[0])?;
    h.is_good_word("Channel 2", out[1], input[1])?;
    h.is_good_word("Channel 3", out[2], input[2])
}

fn float_diagonal(flags: u32) {
    check("3D interpolation (float)", |h| {
        let p = float_params(h, flags)?;
        h.max_err = 0.0;
        for i in 0..0xffffu32 {
            let v = i as f32 / 65535.0f32;
            check_float_point(h, &p, [v, v, v])?;
        }
        Ok(())
    });
}

fn word_diagonal(flags: u32) {
    check("3D interpolation (16)", |h| {
        let p = float_params(h, flags)?;
        h.max_err = 0.0;
        for i in 0..0xffffu32 {
            let v = i as u16;
            check_word_point(h, &p, [v, v, v])?;
        }
        Ok(())
    });
}

fn float_exhaustive(flags: u32) {
    check("Exhaustive 3D interpolation (float)", |h| {
        let p = float_params(h, flags)?;
        h.max_err = 0.0;
        for r in 0..0xffu32 {
            for g in 0..0xffu32 {
                for b in 0..0xffu32 {
                    let input = [r as f32 / 255.0f32, g as f32 / 255.0f32, b as f32 / 255.0f32];
                    check_float_point(h, &p, input)?;
                }
            }
        }
        Ok(())
    });
}

fn word_exhaustive(flags: u32) {
    check("Exhaustive 3D interpolation (16)", |h| {
        let p = float_params(h, flags)?;
        for r in 0..0xffu16 {
            for g in 0..0xffu16 {
                for b in 0..0xffu16 {
                    check_word_point(h, &p, [r, g, b])?;
                }
            }
        }
        Ok(())
    });
}

/// C: `Check3DinterpolationFloatTetrahedral`
#[test]
fn interp3d_float_tetrahedral() {
    float_diagonal(CMS_LERP_FLAGS_FLOAT);
}
/// C: `Check3DinterpolationFloatTrilinear`
#[test]
fn interp3d_float_trilinear() {
    float_diagonal(CMS_LERP_FLAGS_FLOAT | CMS_LERP_FLAGS_TRILINEAR);
}
/// C: `Check3DinterpolationTetrahedral16`
#[test]
fn interp3d_tetrahedral16() {
    word_diagonal(CMS_LERP_FLAGS_16BITS);
}
/// C: `Check3DinterpolationTrilinear16`
#[test]
fn interp3d_trilinear16() {
    word_diagonal(CMS_LERP_FLAGS_TRILINEAR);
}
/// C: `ExaustiveCheck3DinterpolationFloatTetrahedral`
#[test]
#[ignore = "exhaustive (255^3), run with --ignored"]
fn interp3d_exhaustive_float_tetrahedral() {
    float_exhaustive(CMS_LERP_FLAGS_FLOAT);
}
/// C: `ExaustiveCheck3DinterpolationFloatTrilinear`
#[test]
#[ignore = "exhaustive (255^3), run with --ignored"]
fn interp3d_exhaustive_float_trilinear() {
    float_exhaustive(CMS_LERP_FLAGS_FLOAT | CMS_LERP_FLAGS_TRILINEAR);
}
/// C: `ExhaustiveCheck3DinterpolationTetrahedral16`
#[test]
#[ignore = "exhaustive (255^3), run with --ignored"]
fn interp3d_exhaustive_tetrahedral16() {
    word_exhaustive(CMS_LERP_FLAGS_16BITS);
}
/// C: `ExhaustiveCheck3DinterpolationTrilinear16`
#[test]
#[ignore = "exhaustive (255^3), run with --ignored"]
fn interp3d_exhaustive_trilinear16() {
    word_exhaustive(CMS_LERP_FLAGS_TRILINEAR);
}
