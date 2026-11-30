//! Testbed port, reverse interpolation (unit `test-reverse-interp`).
//! C: `testbed/testcms2.c` `CheckReverseInterpolation3x3`, `CheckReverseInterpolation4x3`.
//! Bit-exact comparison against the C library lives in `lcms-diff/tests/test_reverse_interp.rs`.
mod common;

use common::*;
use lcms_core::lut::{Pipeline, Stage, StageLoc};

#[rustfmt::skip]
const TABLE_3X3: [u16; 24] = [
    0, 0, 0,             0, 0, 0xffff,
    0, 0xffff, 0,        0, 0xffff, 0xffff,
    0xffff, 0, 0,        0xffff, 0, 0xffff,
    0xffff, 0xffff, 0,   0xffff, 0xffff, 0xffff,
];

/// 4 -> 3, output is the first 3 channels; the K channel is ignored.
#[rustfmt::skip]
const TABLE_4X3: [u16; 48] = [
    0, 0, 0,  0, 0, 0,
    0, 0, 0xffff,  0, 0, 0xffff,
    0, 0xffff, 0,  0, 0xffff, 0,
    0, 0xffff, 0xffff,  0, 0xffff, 0xffff,
    0xffff, 0, 0,  0xffff, 0, 0,
    0xffff, 0, 0xffff,  0xffff, 0, 0xffff,
    0xffff, 0xffff, 0,  0xffff, 0xffff, 0,
    0xffff, 0xffff, 0xffff,  0xffff, 0xffff, 0xffff,
];

fn build(h: &Harness, n_in: u32, table: &[u16]) -> Result<Pipeline, String> {
    let mut lut = Pipeline::new(n_in, 3).map_err(|e| format!("{e:?}"))?;
    let clut = Stage::alloc_clut_16bit(&h.ctx, 2, n_in, 3, Some(table)).map_err(|e| format!("{e:?}"))?;
    lut.insert_stage(StageLoc::Begin, clut).map_err(|e| format!("{e:?}"))?;
    Ok(lut)
}

#[test]
fn check_reverse_interpolation_3x3() {
    check("Reverse interpolation 3x3", |h| {
        let lut = build(h, 3, &TABLE_3X3)?;
        let mut result = [0.0f32; 4];
        let mut hint = [0.0f32; 4];

        let target = [0.0f32; 4];
        lut.eval_reverse_f32(&target, &mut result, None);
        if result[0] != 0.0 || result[1] != 0.0 || result[2] != 0.0 {
            return Err("Reverse interpolation didn't find zero".into());
        }

        // Transverse identity
        let mut max = 0.0f32;
        for i in 0..=100 {
            let inp = i as f32 / 100.0f32;
            let target = [inp, 0.0, 0.0, 0.0];
            lut.eval_reverse_f32(&target, &mut result, Some(&hint));
            let err = (inp - result[0]).abs();
            if err > max {
                max = err;
            }
            hint = result;
        }
        if (max as f64) > FLOAT_PRECISSION {
            return Err(format!("max error {max}"));
        }
        Ok(())
    });
}

#[test]
fn check_reverse_interpolation_4x3() {
    check("Reverse interpolation 4x3", |h| {
        let lut = build(h, 4, &TABLE_4X3)?;
        let mut result = [0.0f32; 4];

        h.sub_test("4->3 feasibility");
        for i in 0..=100 {
            let t0 = i as f32 / 100.0f32;
            let target = [t0, t0, 0.0, 12.0];
            let mut out = [0.0f32; 3];
            lut.eval_f32(&target, &mut out);
            h.is_good_fixed15_16("0", target[0] as f64, out[0] as f64)?;
            h.is_good_fixed15_16("1", target[1] as f64, out[1] as f64)?;
            h.is_good_fixed15_16("2", target[2] as f64, out[2] as f64)?;
        }

        h.sub_test("4->3 zero");
        // Target[3] holds the fixed K; the hint is a big lie.
        let target = [0.0f32; 4];
        let mut hint = [0.1f32, 0.1, 0.1, 0.0];
        lut.eval_reverse_f32(&target, &mut result, Some(&hint));
        if result != [0.0; 4] {
            return Err("Reverse interpolation didn't find zero".into());
        }

        h.sub_test("4->3 find CMY");
        let mut max = 0.0f32;
        for i in 0..=100 {
            let inp = i as f32 / 100.0f32;
            let target = [inp, 0.0, 0.0, 0.0];
            lut.eval_reverse_f32(&target, &mut result, Some(&hint));
            let err = (inp - result[0]).abs();
            if err > max {
                max = err;
            }
            hint = result;
        }
        if (max as f64) > FLOAT_PRECISSION {
            return Err(format!("max error {max}"));
        }
        Ok(())
    });
}
