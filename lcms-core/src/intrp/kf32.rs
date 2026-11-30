//! Float (f32) interpolators for 1, 2 and 3 inputs. C: cmsintrp.c (unit intrp-float-1d-3d).
//!
//! All arithmetic is single precision with the C association order and no fused operations.
//! DIVERGENCE(intrp-float-1d-3d): the C code reads one node past the table when `fclamp(in) < 1.0` but
//! `fclamp(in) * Domain` rounds up to exactly `Domain` (for example 0.99999994 with Domain 33). The weight
//! `fx` is 0 in that case, so here the second node offset is dropped when the cell index already is the
//! last node: same result as a C build that happens to read a finite value, no out of bounds access.

use super::InterpParams;
use crate::fixed::fclamp;
use crate::math;

/// Cell index `(int) floor(v)` as C does it (promotion to double, floor, truncating cast).
#[inline]
fn floor_i(v: f32) -> i32 {
    math::floor(v as f64) as i32
}

#[inline]
fn lerp(a: f32, l: f32, h: f32) -> f32 {
    l + ((h - l) * a)
}

/// Offset of the upper node for one dimension: C `(fclamp(in) >= 1.0 ? 0 : opta)`, with the DIVERGENCE(intrp-float-1d-3d) guard.
#[inline]
fn upper_off(clamped: f32, cell: i32, domain: u32, opta: u32) -> i32 {
    // DIVERGENCE(intrp-float-1d-3d): cell >= Domain means the next node would be out of bounds.
    if clamped >= 1.0 || (cell as i64) >= domain as i64 {
        0
    } else {
        opta as i32
    }
}

/// C: `LinLerp1Dfloat` (src/cmsintrp.c)
pub fn lin_lerp_1d_float(p: &InterpParams, table: &[f32], value: &[f32], output: &mut [f32]) {
    let val2 = fclamp(value[0]);
    if val2 == 1.0 || p.domain[0] == 0 {
        output[0] = table[p.domain[0] as usize];
    } else {
        let val2 = val2 * (p.domain[0] as f32);
        let cell0 = floor_i(val2);
        let cell1 = math::ceil(val2 as f64) as i32;
        let rest = val2 - (cell0 as f32);
        let y0 = table[cell0 as usize];
        let y1 = table[cell1 as usize];
        output[0] = y0 + (y1 - y0) * rest;
    }
}

/// C: `Eval1InputFloat` (src/cmsintrp.c)
pub fn eval_1_input_float(p: &InterpParams, table: &[f32], value: &[f32], output: &mut [f32]) {
    let val2 = fclamp(value[0]);
    if val2 == 1.0 || p.domain[0] == 0 {
        let start = p.domain[0].wrapping_mul(p.opta[0]) as usize;
        for oc in 0..p.n_outputs as usize {
            output[oc] = table[start + oc];
        }
    } else {
        let val2 = val2 * (p.domain[0] as f32);
        let cell0 = floor_i(val2);
        let cell1 = math::ceil(val2 as f64) as i32;
        let rest = val2 - (cell0 as f32);
        let cell0 = (cell0 as u32).wrapping_mul(p.opta[0]) as usize;
        let cell1 = (cell1 as u32).wrapping_mul(p.opta[0]) as usize;
        for oc in 0..p.n_outputs as usize {
            let y0 = table[cell0 + oc];
            let y1 = table[cell1 + oc];
            output[oc] = y0 + (y1 - y0) * rest;
        }
    }
}

/// C: `BilinearInterpFloat` (src/cmsintrp.c)
pub fn bilinear_interp_float(p: &InterpParams, table: &[f32], input: &[f32], output: &mut [f32]) {
    let c0 = fclamp(input[0]);
    let c1 = fclamp(input[1]);
    let px = c0 * (p.domain[0] as f32);
    let py = c1 * (p.domain[1] as f32);

    let x0 = floor_i(px);
    let fx = px - (x0 as f32);
    let y0 = floor_i(py);
    let fy = py - (y0 as f32);

    let xa = (p.opta[1] as i32).wrapping_mul(x0);
    let xb = xa.wrapping_add(upper_off(c0, x0, p.domain[0], p.opta[1]));
    let ya = (p.opta[0] as i32).wrapping_mul(y0);
    let yb = ya.wrapping_add(upper_off(c1, y0, p.domain[1], p.opta[0]));

    for oc in 0..p.n_outputs as i32 {
        let d = |i: i32, j: i32| table[i.wrapping_add(j).wrapping_add(oc) as usize];
        let d00 = d(xa, ya);
        let d01 = d(xa, yb);
        let d10 = d(xb, ya);
        let d11 = d(xb, yb);

        let dx0 = lerp(fx, d00, d10);
        let dx1 = lerp(fx, d01, d11);
        output[oc as usize] = lerp(fy, dx0, dx1);
    }
}

/// C: `TrilinearInterpFloat` (src/cmsintrp.c)
pub fn trilinear_interp_float(p: &InterpParams, table: &[f32], input: &[f32], output: &mut [f32]) {
    let c0 = fclamp(input[0]);
    let c1 = fclamp(input[1]);
    let c2 = fclamp(input[2]);
    let px = c0 * (p.domain[0] as f32);
    let py = c1 * (p.domain[1] as f32);
    let pz = c2 * (p.domain[2] as f32);

    let x0 = floor_i(px);
    let fx = px - (x0 as f32);
    let y0 = floor_i(py);
    let fy = py - (y0 as f32);
    let z0 = floor_i(pz);
    let fz = pz - (z0 as f32);

    let xa = (p.opta[2] as i32).wrapping_mul(x0);
    let xb = xa.wrapping_add(upper_off(c0, x0, p.domain[0], p.opta[2]));
    let ya = (p.opta[1] as i32).wrapping_mul(y0);
    let yb = ya.wrapping_add(upper_off(c1, y0, p.domain[1], p.opta[1]));
    let za = (p.opta[0] as i32).wrapping_mul(z0);
    let zb = za.wrapping_add(upper_off(c2, z0, p.domain[2], p.opta[0]));

    for oc in 0..p.n_outputs as i32 {
        let d = |i: i32, j: i32, k: i32| table[i.wrapping_add(j).wrapping_add(k).wrapping_add(oc) as usize];
        let d000 = d(xa, ya, za);
        let d001 = d(xa, ya, zb);
        let d010 = d(xa, yb, za);
        let d011 = d(xa, yb, zb);

        let d100 = d(xb, ya, za);
        let d101 = d(xb, ya, zb);
        let d110 = d(xb, yb, za);
        let d111 = d(xb, yb, zb);

        let dx00 = lerp(fx, d000, d100);
        let dx01 = lerp(fx, d001, d101);
        let dx10 = lerp(fx, d010, d110);
        let dx11 = lerp(fx, d011, d111);

        let dxy0 = lerp(fy, dx00, dx10);
        let dxy1 = lerp(fy, dx01, dx11);

        output[oc as usize] = lerp(fz, dxy0, dxy1);
    }
}

/// C: `TetrahedralInterpFloat` (src/cmsintrp.c)
pub fn tetrahedral_interp_float(p: &InterpParams, table: &[f32], input: &[f32], output: &mut [f32]) {
    let c_x = fclamp(input[0]);
    let c_y = fclamp(input[1]);
    let c_z = fclamp(input[2]);
    let px = c_x * (p.domain[0] as f32);
    let py = c_y * (p.domain[1] as f32);
    let pz = c_z * (p.domain[2] as f32);

    let x0 = floor_i(px);
    let rx = px - (x0 as f32);
    let y0 = floor_i(py);
    let ry = py - (y0 as f32);
    let z0 = floor_i(pz);
    let rz = pz - (z0 as f32);

    let xa = (p.opta[2] as i32).wrapping_mul(x0);
    let x1 = xa.wrapping_add(upper_off(c_x, x0, p.domain[0], p.opta[2]));
    let ya = (p.opta[1] as i32).wrapping_mul(y0);
    let y1 = ya.wrapping_add(upper_off(c_y, y0, p.domain[1], p.opta[1]));
    let za = (p.opta[0] as i32).wrapping_mul(z0);
    let z1 = za.wrapping_add(upper_off(c_z, z0, p.domain[2], p.opta[0]));

    for oc in 0..p.n_outputs as i32 {
        let d = |i: i32, j: i32, k: i32| table[i.wrapping_add(j).wrapping_add(k).wrapping_add(oc) as usize];
        let (x0, y0, z0) = (xa, ya, za);

        let c0 = d(x0, y0, z0);
        let (c1, c2, c3);

        if rx >= ry && ry >= rz {
            c1 = d(x1, y0, z0) - c0;
            c2 = d(x1, y1, z0) - d(x1, y0, z0);
            c3 = d(x1, y1, z1) - d(x1, y1, z0);
        } else if rx >= rz && rz >= ry {
            c1 = d(x1, y0, z0) - c0;
            c2 = d(x1, y1, z1) - d(x1, y0, z1);
            c3 = d(x1, y0, z1) - d(x1, y0, z0);
        } else if rz >= rx && rx >= ry {
            c1 = d(x1, y0, z1) - d(x0, y0, z1);
            c2 = d(x1, y1, z1) - d(x1, y0, z1);
            c3 = d(x0, y0, z1) - c0;
        } else if ry >= rx && rx >= rz {
            c1 = d(x1, y1, z0) - d(x0, y1, z0);
            c2 = d(x0, y1, z0) - c0;
            c3 = d(x1, y1, z1) - d(x1, y1, z0);
        } else if ry >= rz && rz >= rx {
            c1 = d(x1, y1, z1) - d(x0, y1, z1);
            c2 = d(x0, y1, z0) - c0;
            c3 = d(x0, y1, z1) - d(x0, y1, z0);
        } else if rz >= ry && ry >= rx {
            c1 = d(x1, y1, z1) - d(x0, y1, z1);
            c2 = d(x0, y1, z1) - d(x0, y0, z1);
            c3 = d(x0, y0, z1) - c0;
        } else {
            c1 = 0.0;
            c2 = 0.0;
            c3 = 0.0;
        }

        output[oc as usize] = c0 + c1 * rx + c2 * ry + c3 * rz;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intrp::Interpolator;
    use crate::types::MAX_INPUT_DIMENSIONS;

    fn params(samples: &[u32], n_out: u32, f: fn(&InterpParams, &[f32], &[f32], &mut [f32])) -> InterpParams {
        let n_in = samples.len();
        let mut n_samples = [0u32; MAX_INPUT_DIMENSIONS];
        let mut domain = [0u32; MAX_INPUT_DIMENSIONS];
        let mut opta = [0u32; MAX_INPUT_DIMENSIONS];
        opta[0] = n_out;
        for i in 1..n_in {
            opta[i] = opta[i - 1] * samples[n_in - i];
        }
        for i in 0..n_in {
            n_samples[i] = samples[i];
            domain[i] = samples[i] - 1;
        }
        InterpParams {
            flags: 0,
            n_inputs: n_in as u32,
            n_outputs: n_out,
            n_samples,
            domain,
            opta,
            interp: Interpolator::F32(f),
        }
    }

    #[test]
    fn lin1d() {
        let p = params(&[3], 1, lin_lerp_1d_float);
        let t = [0.0f32, 1.0, 4.0];
        let mut o = [0.0f32];
        p.eval_f32(&t, &[0.25], &mut o);
        assert_eq!(o[0], 0.5);
        p.eval_f32(&t, &[0.75], &mut o);
        assert_eq!(o[0], 2.5);
        p.eval_f32(&t, &[1.5], &mut o);
        assert_eq!(o[0], 4.0);
        p.eval_f32(&t, &[f32::NAN], &mut o);
        assert_eq!(o[0], 0.0);
        p.eval_f32(&t, &[0.99999994], &mut o);
        assert!(o[0] > 3.99 && o[0] <= 4.0);
    }

    #[test]
    fn eval1_multi() {
        let p = params(&[2], 2, eval_1_input_float);
        let t = [0.0f32, 10.0, 1.0, 20.0];
        let mut o = [0.0f32; 2];
        p.eval_f32(&t, &[0.5], &mut o);
        assert_eq!(o, [0.5, 15.0]);
        p.eval_f32(&t, &[1.0], &mut o);
        assert_eq!(o, [1.0, 20.0]);
    }

    /// Table where value = linear function of the node position: all multilinear/tetra schemes reproduce it exactly.
    fn linear_table(n: u32, n_out: u32, dims: usize) -> alloc::vec::Vec<f32> {
        let mut v = alloc::vec::Vec::new();
        let total = (n as usize).pow(dims as u32);
        for idx in 0..total {
            let mut rem = idx;
            let mut coords = [0usize; 3];
            for d in (0..dims).rev() {
                coords[d] = rem % n as usize;
                rem /= n as usize;
            }
            for oc in 0..n_out {
                let s = coords[0] as f32 * 1.0 + coords[1] as f32 * 2.0 + coords[2] as f32 * 4.0;
                v.push(s * (oc + 1) as f32);
            }
        }
        v
    }

    #[test]
    fn bilinear_trilinear_tetra_linear_function() {
        let n = 5u32;
        let dom = (n - 1) as f32;
        for &(x, y, z) in
            &[(0.1f32, 0.7, 0.3), (0.0, 0.0, 0.0), (1.0, 1.0, 1.0), (0.5, 0.25, 0.9), (0.3, 0.3, 0.3)]
        {
            let p2 = params(&[n, n], 2, bilinear_interp_float);
            let t2 = linear_table(n, 2, 2);
            let mut o = [0.0f32; 2];
            p2.eval_f32(&t2, &[x, y], &mut o);
            let e = x * dom + y * 2.0 * dom;
            assert!((o[0] - e).abs() < 1e-4 && (o[1] - 2.0 * e).abs() < 1e-3, "{o:?} {e}");

            let t3 = linear_table(n, 3, 3);
            let e = x * dom + y * 2.0 * dom + z * 4.0 * dom;
            for f in [
                trilinear_interp_float as fn(&InterpParams, &[f32], &[f32], &mut [f32]),
                tetrahedral_interp_float,
            ] {
                let p3 = params(&[n, n, n], 3, f);
                let mut o = [0.0f32; 3];
                p3.eval_f32(&t3, &[x, y, z], &mut o);
                for c in 0..3 {
                    assert!((o[c] - e * (c + 1) as f32).abs() < 1e-3, "{o:?} {e}");
                }
            }
        }
    }

    #[test]
    fn one_past_end_is_clamped() {
        // 0.99999994 * 32 == 32.0 in f32 while fclamp(in) < 1: C would read node 33.
        let n = 33u32;
        let t = linear_table(n, 1, 3);
        let p = params(&[n, n, n], 1, tetrahedral_interp_float);
        let mut o = [0.0f32];
        p.eval_f32(&t, &[0.99999994, 0.99999994, 0.99999994], &mut o);
        assert!(o[0].is_finite());
        let p = params(&[n, n, n], 1, trilinear_interp_float);
        p.eval_f32(&t, &[0.99999994, 0.99999994, 0.99999994], &mut o);
        assert!(o[0].is_finite());
        let t2 = linear_table(n, 1, 2);
        let p = params(&[n, n], 1, bilinear_interp_float);
        p.eval_f32(&t2, &[0.99999994, 0.99999994], &mut o);
        assert!(o[0].is_finite());
    }
}
