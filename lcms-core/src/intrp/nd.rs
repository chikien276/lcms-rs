//! N-input interpolators, 4 to 15 inputs (unit intrp-nd). C: cmsintrp.c `Eval4Inputs`, `Eval4InputsFloat`,
//! `EVAL_FNS(5..15)` (16-bit and float).
//!
//! The C code builds a copy of the params with `Domain` shifted by one entry (`opta` and the table pointer
//! are handled separately) and recurses. Here one generic recursion works over `(table, domain, opta)` slices.
// DIVERGENCE(intrp-nd): table reads are bounds-safe (clamped to the last entry, like k16). In the float path the
// upper-node offset is dropped when `floor(fclamp(in) * Domain)` already reached `Domain` (same guard as
// kf32); the interpolation weight is 0 there, so results match a C build that reads a finite value.

use super::{kf32, InterpParams, Interpolator};
use crate::fixed::{fclamp, fixed_rest_to_int, fixed_to_int, lerp_u16, to_fixed_domain};
use crate::math;
use crate::types::MAX_STAGE_CHANNELS;

#[inline(always)]
fn at(t: &[u16], i: i32) -> i32 {
    match t.get(i as u32 as usize) {
        Some(v) => *v as i32,
        None => match t.last() {
            Some(v) => *v as i32,
            None => 0,
        },
    }
}

/// C: `Eval4Inputs` body on slices. `domain` starts at the (shifted) first dimension; `opta` is the full array.
fn eval4_16(table: &[u16], input: &[u16], output: &mut [u16], domain: &[u32], opta: &[u32], n_out: usize) {
    let fk = to_fixed_domain((input[0] as u32).wrapping_mul(domain[0]) as i32);
    let fx = to_fixed_domain((input[1] as u32).wrapping_mul(domain[1]) as i32);
    let fy = to_fixed_domain((input[2] as u32).wrapping_mul(domain[2]) as i32);
    let fz = to_fixed_domain((input[3] as u32).wrapping_mul(domain[3]) as i32);

    let k0 = fixed_to_int(fk);
    let x0 = fixed_to_int(fx);
    let y0 = fixed_to_int(fy);
    let z0 = fixed_to_int(fz);
    let rk = fixed_rest_to_int(fk);
    let rx = fixed_rest_to_int(fx);
    let ry = fixed_rest_to_int(fy);
    let rz = fixed_rest_to_int(fz);

    let kk0 = opta[3].wrapping_mul(k0 as u32) as i32;
    let kk1 = kk0.wrapping_add(if input[0] == 0xFFFF { 0 } else { opta[3] as i32 });
    let xx0 = opta[2].wrapping_mul(x0 as u32) as i32;
    let xx1 = xx0.wrapping_add(if input[1] == 0xFFFF { 0 } else { opta[2] as i32 });
    let yy0 = opta[1].wrapping_mul(y0 as u32) as i32;
    let yy1 = yy0.wrapping_add(if input[2] == 0xFFFF { 0 } else { opta[1] as i32 });
    let zz0 = opta[0].wrapping_mul(z0 as u32) as i32;
    let zz1 = zz0.wrapping_add(if input[3] == 0xFFFF { 0 } else { opta[0] as i32 });

    let mut tmp1 = [0u16; MAX_STAGE_CHANNELS];
    let mut tmp2 = [0u16; MAX_STAGE_CHANNELS];

    for (base, tmp) in [(kk0, &mut tmp1), (kk1, &mut tmp2)] {
        for oc in 0..n_out {
            let d = |i: i32, j: i32, k: i32| {
                at(table, base.wrapping_add(i).wrapping_add(j).wrapping_add(k).wrapping_add(oc as i32))
            };
            let c0 = d(xx0, yy0, zz0);
            let (c1, c2, c3);
            if rx >= ry && ry >= rz {
                c1 = d(xx1, yy0, zz0).wrapping_sub(c0);
                c2 = d(xx1, yy1, zz0).wrapping_sub(d(xx1, yy0, zz0));
                c3 = d(xx1, yy1, zz1).wrapping_sub(d(xx1, yy1, zz0));
            } else if rx >= rz && rz >= ry {
                c1 = d(xx1, yy0, zz0).wrapping_sub(c0);
                c2 = d(xx1, yy1, zz1).wrapping_sub(d(xx1, yy0, zz1));
                c3 = d(xx1, yy0, zz1).wrapping_sub(d(xx1, yy0, zz0));
            } else if rz >= rx && rx >= ry {
                c1 = d(xx1, yy0, zz1).wrapping_sub(d(xx0, yy0, zz1));
                c2 = d(xx1, yy1, zz1).wrapping_sub(d(xx1, yy0, zz1));
                c3 = d(xx0, yy0, zz1).wrapping_sub(c0);
            } else if ry >= rx && rx >= rz {
                c1 = d(xx1, yy1, zz0).wrapping_sub(d(xx0, yy1, zz0));
                c2 = d(xx0, yy1, zz0).wrapping_sub(c0);
                c3 = d(xx1, yy1, zz1).wrapping_sub(d(xx1, yy1, zz0));
            } else if ry >= rz && rz >= rx {
                c1 = d(xx1, yy1, zz1).wrapping_sub(d(xx0, yy1, zz1));
                c2 = d(xx0, yy1, zz0).wrapping_sub(c0);
                c3 = d(xx0, yy1, zz1).wrapping_sub(d(xx0, yy1, zz0));
            } else if rz >= ry && ry >= rx {
                c1 = d(xx1, yy1, zz1).wrapping_sub(d(xx0, yy1, zz1));
                c2 = d(xx0, yy1, zz1).wrapping_sub(d(xx0, yy0, zz1));
                c3 = d(xx0, yy0, zz1).wrapping_sub(c0);
            } else {
                c1 = 0;
                c2 = 0;
                c3 = 0;
            }
            let rest = c1
                .wrapping_mul(rx)
                .wrapping_add(c2.wrapping_mul(ry))
                .wrapping_add(c3.wrapping_mul(rz))
                .wrapping_add(0x8001);
            tmp[oc] = (c0 as u16 as i32).wrapping_add(rest.wrapping_add(rest >> 16) >> 16) as u16;
        }
    }

    for i in 0..n_out {
        output[i] = lerp_u16(rk, tmp1[i] as i32, tmp2[i] as i32);
    }
}

/// C: `Eval<N>Inputs` generic step: `n` inputs (4..=15).
fn eval_n_16(
    n: usize,
    table: &[u16],
    input: &[u16],
    output: &mut [u16],
    domain: &[u32],
    opta: &[u32],
    n_out: usize,
) {
    if n == 4 {
        return eval4_16(table, input, output, domain, opta, n_out);
    }
    let nm = n - 1;
    let fk = to_fixed_domain((input[0] as u32).wrapping_mul(domain[0]) as i32);
    let k0 = fixed_to_int(fk);
    let rk = fixed_rest_to_int(fk);
    let kk0 = opta[nm].wrapping_mul(k0 as u32);
    let kk1 = opta[nm].wrapping_mul(k0.wrapping_add(if input[0] != 0xFFFF { 1 } else { 0 }) as u32);

    let sub = |k: u32| -> &[u16] {
        match table.get(k as usize..) {
            Some(s) => s,
            None => &[],
        }
    };
    let mut tmp1 = [0u16; MAX_STAGE_CHANNELS];
    let mut tmp2 = [0u16; MAX_STAGE_CHANNELS];
    eval_n_16(nm, sub(kk0), &input[1..], &mut tmp1, &domain[1..], opta, n_out);
    eval_n_16(nm, sub(kk1), &input[1..], &mut tmp2, &domain[1..], opta, n_out);
    for i in 0..n_out {
        output[i] = lerp_u16(rk, tmp1[i] as i32, tmp2[i] as i32);
    }
}

/// C: `Eval4InputsFloat` body on slices.
fn eval_n_f32(
    n: usize,
    table: &[f32],
    input: &[f32],
    output: &mut [f32],
    domain: &[u32],
    opta: &[u32],
    n_out: usize,
) {
    let nm = n - 1;
    let pk = fclamp(input[0]) * (domain[0] as f32);
    let k0 = math::floor(pk as f64) as i32;
    let rest = pk - (k0 as f32);

    let kk0 = (opta[nm] as i32).wrapping_mul(k0);
    // DIVERGENCE(intrp-nd): also drop the offset when the cell already is the last node.
    let up = if fclamp(input[0]) >= 1.0 || (k0 as i64) >= domain[0] as i64 { 0 } else { opta[nm] as i32 };
    let kk1 = kk0.wrapping_add(up);

    let sub = |k: i32| -> &[f32] {
        match table.get(k as u32 as usize..) {
            Some(s) => s,
            None => &[],
        }
    };
    let mut tmp1 = [0f32; MAX_STAGE_CHANNELS];
    let mut tmp2 = [0f32; MAX_STAGE_CHANNELS];
    if n == 4 {
        // p1: Domain shifted by one, opta/n_outputs unchanged.
        let mut p1 = InterpParams {
            flags: 0,
            n_inputs: 3,
            n_outputs: n_out as u32,
            n_samples: [0; crate::types::MAX_INPUT_DIMENSIONS],
            domain: [0; crate::types::MAX_INPUT_DIMENSIONS],
            opta: [0; crate::types::MAX_INPUT_DIMENSIONS],
            interp: Interpolator::F32(kf32::tetrahedral_interp_float),
        };
        p1.domain[..3].copy_from_slice(&domain[1..4]);
        p1.opta[..opta.len().min(crate::types::MAX_INPUT_DIMENSIONS)]
            .copy_from_slice(&opta[..opta.len().min(crate::types::MAX_INPUT_DIMENSIONS)]);
        kf32::tetrahedral_interp_float(&p1, sub(kk0), &input[1..], &mut tmp1);
        kf32::tetrahedral_interp_float(&p1, sub(kk1), &input[1..], &mut tmp2);
    } else {
        eval_n_f32(nm, sub(kk0), &input[1..], &mut tmp1, &domain[1..], opta, n_out);
        eval_n_f32(nm, sub(kk1), &input[1..], &mut tmp2, &domain[1..], opta, n_out);
    }
    for i in 0..n_out {
        let y0 = tmp1[i];
        let y1 = tmp2[i];
        output[i] = y0 + (y1 - y0) * rest;
    }
}

macro_rules! nd_fns {
    ($( $n:literal $f16:ident $ff:ident ),*) => {$(
        #[doc = concat!("C: `Eval", stringify!($n), "Inputs`.")]
        pub fn $f16(p: &InterpParams, table: &[u16], input: &[u16], output: &mut [u16]) {
            eval_n_16($n, table, input, output, &p.domain, &p.opta, p.n_outputs as usize)
        }
        #[doc = concat!("C: `Eval", stringify!($n), "InputsFloat`.")]
        pub fn $ff(p: &InterpParams, table: &[f32], input: &[f32], output: &mut [f32]) {
            eval_n_f32($n, table, input, output, &p.domain, &p.opta, p.n_outputs as usize)
        }
    )*};
}

nd_fns!(
    4 eval_4_inputs eval_4_inputs_float,
    5 eval_5_inputs eval_5_inputs_float,
    6 eval_6_inputs eval_6_inputs_float,
    7 eval_7_inputs eval_7_inputs_float,
    8 eval_8_inputs eval_8_inputs_float,
    9 eval_9_inputs eval_9_inputs_float,
    10 eval_10_inputs eval_10_inputs_float,
    11 eval_11_inputs eval_11_inputs_float,
    12 eval_12_inputs eval_12_inputs_float,
    13 eval_13_inputs eval_13_inputs_float,
    14 eval_14_inputs eval_14_inputs_float,
    15 eval_15_inputs eval_15_inputs_float
);

/// 16-bit evaluator for `n` inputs (4..=15), as picked by `DefaultInterpolatorsFactory`.
pub fn lerp16_for(n: u32) -> Option<fn(&InterpParams, &[u16], &[u16], &mut [u16])> {
    Some(match n {
        4 => eval_4_inputs,
        5 => eval_5_inputs,
        6 => eval_6_inputs,
        7 => eval_7_inputs,
        8 => eval_8_inputs,
        9 => eval_9_inputs,
        10 => eval_10_inputs,
        11 => eval_11_inputs,
        12 => eval_12_inputs,
        13 => eval_13_inputs,
        14 => eval_14_inputs,
        15 => eval_15_inputs,
        _ => return None,
    })
}

/// Float evaluator for `n` inputs (4..=15).
pub fn lerp_f32_for(n: u32) -> Option<fn(&InterpParams, &[f32], &[f32], &mut [f32])> {
    Some(match n {
        4 => eval_4_inputs_float,
        5 => eval_5_inputs_float,
        6 => eval_6_inputs_float,
        7 => eval_7_inputs_float,
        8 => eval_8_inputs_float,
        9 => eval_9_inputs_float,
        10 => eval_10_inputs_float,
        11 => eval_11_inputs_float,
        12 => eval_12_inputs_float,
        13 => eval_13_inputs_float,
        14 => eval_14_inputs_float,
        15 => eval_15_inputs_float,
        _ => return None,
    })
}
