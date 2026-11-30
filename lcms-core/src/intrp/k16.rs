//! 16-bit fixed point interpolators for 1, 2 and 3 inputs (unit intrp-16-1d-3d).
//! C: cmsintrp.c `LinLerp1D`, `Eval1Input`, `BilinearInterp16`, `TrilinearInterp16`, `TetrahedralInterp16`.
//!
//! All arithmetic mirrors the C integer types (wrapping where C relies on signed/unsigned overflow).
//! Table reads go through [`at`], which clamps an out-of-range index to the last table entry.
// DIVERGENCE(intrp-16-1d-3d): C reads out of bounds when a single-node (Domain == 0) dimension adds a stride to
// X1, or when a caller supplies a too-small table. Rust clamps the index to the last element (0 if the table is
// empty). The affected neighbour is multiplied by a zero fraction in the Domain == 0 case, so results match C.

use super::InterpParams;
use crate::fixed::{fixed_rest_to_int, fixed_to_int, lerp_u16, round_fixed_to_int, to_fixed_domain};

/// Bounds-safe table read; `i` is a C 32-bit index (negative/wrapped values clamp too).
#[inline(always)]
fn at(t: &[u16], i: u32) -> i32 {
    match t.get(i as usize) {
        Some(v) => *v as i32,
        None => match t.last() {
            Some(v) => *v as i32,
            None => 0,
        },
    }
}

/// C: `LERP(a,l,h)` macro of the bilinear/trilinear 16-bit kernels (arithmetic shift, result truncated to u16).
#[inline(always)]
fn lerp_macro(a: i32, l: i32, h: i32) -> i32 {
    l.wrapping_add(round_fixed_to_int(h.wrapping_sub(l).wrapping_mul(a))) as u16 as i32
}

/// C: `LinLerp1D`. 1 input, 1 output. (`p.opta[0] == nOutputs == 1` is assumed, as in C.)
pub fn lin_lerp_1d(p: &InterpParams, table: &[u16], value: &[u16], output: &mut [u16]) {
    if value[0] == 0xffff || p.domain[0] == 0 {
        output[0] = at(table, p.domain[0]) as u16;
    } else {
        let val3 = p.domain[0].wrapping_mul(value[0] as u32) as i32;
        let val3 = to_fixed_domain(val3);
        let cell0 = fixed_to_int(val3);
        let rest = fixed_rest_to_int(val3);
        let y0 = at(table, cell0 as u32);
        let y1 = at(table, (cell0 as u32).wrapping_add(1));
        output[0] = lerp_u16(rest, y0, y1);
    }
}

/// C: `Eval1Input`. 1 input, N outputs.
pub fn eval_1_input(p: &InterpParams, table: &[u16], input: &[u16], output: &mut [u16]) {
    let n_out = p.n_outputs as usize;
    if input[0] == 0xffff || p.domain[0] == 0 {
        let y0 = p.domain[0].wrapping_mul(p.opta[0]);
        for oc in 0..n_out {
            output[oc] = at(table, y0.wrapping_add(oc as u32)) as u16;
        }
    } else {
        let v = (input[0] as u32).wrapping_mul(p.domain[0]) as i32;
        let fk = to_fixed_domain(v);
        let k0 = fixed_to_int(fk);
        let rk = fixed_rest_to_int(fk) as u16 as i32;
        let k1 = k0.wrapping_add(if input[0] != 0xFFFF { 1 } else { 0 });
        let kk0 = p.opta[0].wrapping_mul(k0 as u32);
        let kk1 = p.opta[0].wrapping_mul(k1 as u32);
        for oc in 0..n_out {
            output[oc] =
                lerp_u16(rk, at(table, kk0.wrapping_add(oc as u32)), at(table, kk1.wrapping_add(oc as u32)));
        }
    }
}

/// C: `BilinearInterp16`. 2 inputs.
pub fn bilinear_interp_16(p: &InterpParams, table: &[u16], input: &[u16], output: &mut [u16]) {
    let total_out = p.n_outputs as usize;

    let fx = to_fixed_domain((input[0] as u32).wrapping_mul(p.domain[0]) as i32);
    let x0 = fixed_to_int(fx);
    let rx = fixed_rest_to_int(fx);

    let fy = to_fixed_domain((input[1] as u32).wrapping_mul(p.domain[1]) as i32);
    let y0 = fixed_to_int(fy);
    let ry = fixed_rest_to_int(fy);

    let xx0 = p.opta[1].wrapping_mul(x0 as u32) as i32;
    let xx1 = xx0.wrapping_add(if input[0] == 0xFFFF { 0 } else { p.opta[1] as i32 });
    let yy0 = p.opta[0].wrapping_mul(y0 as u32) as i32;
    let yy1 = yy0.wrapping_add(if input[1] == 0xFFFF { 0 } else { p.opta[0] as i32 });

    for oc in 0..total_out {
        let dens = |i: i32, j: i32| at(table, i.wrapping_add(j).wrapping_add(oc as i32) as u32);
        let d00 = dens(xx0, yy0);
        let d01 = dens(xx0, yy1);
        let d10 = dens(xx1, yy0);
        let d11 = dens(xx1, yy1);

        let dx0 = lerp_macro(rx, d00, d10);
        let dx1 = lerp_macro(rx, d01, d11);
        let dxy = lerp_macro(ry, dx0, dx1);
        output[oc] = dxy as u16;
    }
}

/// C: `TrilinearInterp16`. 3 inputs.
pub fn trilinear_interp_16(p: &InterpParams, table: &[u16], input: &[u16], output: &mut [u16]) {
    let total_out = p.n_outputs as usize;

    let fx = to_fixed_domain((input[0] as u32).wrapping_mul(p.domain[0]) as i32);
    let x0 = fixed_to_int(fx);
    let rx = fixed_rest_to_int(fx);
    let fy = to_fixed_domain((input[1] as u32).wrapping_mul(p.domain[1]) as i32);
    let y0 = fixed_to_int(fy);
    let ry = fixed_rest_to_int(fy);
    let fz = to_fixed_domain((input[2] as u32).wrapping_mul(p.domain[2]) as i32);
    let z0 = fixed_to_int(fz);
    let rz = fixed_rest_to_int(fz);

    let xx0 = p.opta[2].wrapping_mul(x0 as u32) as i32;
    let xx1 = xx0.wrapping_add(if input[0] == 0xFFFF { 0 } else { p.opta[2] as i32 });
    let yy0 = p.opta[1].wrapping_mul(y0 as u32) as i32;
    let yy1 = yy0.wrapping_add(if input[1] == 0xFFFF { 0 } else { p.opta[1] as i32 });
    let zz0 = p.opta[0].wrapping_mul(z0 as u32) as i32;
    let zz1 = zz0.wrapping_add(if input[2] == 0xFFFF { 0 } else { p.opta[0] as i32 });

    for oc in 0..total_out {
        let dens = |i: i32, j: i32, k: i32| {
            at(table, i.wrapping_add(j).wrapping_add(k).wrapping_add(oc as i32) as u32)
        };
        let d000 = dens(xx0, yy0, zz0);
        let d001 = dens(xx0, yy0, zz1);
        let d010 = dens(xx0, yy1, zz0);
        let d011 = dens(xx0, yy1, zz1);
        let d100 = dens(xx1, yy0, zz0);
        let d101 = dens(xx1, yy0, zz1);
        let d110 = dens(xx1, yy1, zz0);
        let d111 = dens(xx1, yy1, zz1);

        let dx00 = lerp_macro(rx, d000, d100);
        let dx01 = lerp_macro(rx, d001, d101);
        let dx10 = lerp_macro(rx, d010, d110);
        let dx11 = lerp_macro(rx, d011, d111);

        let dxy0 = lerp_macro(ry, dx00, dx10);
        let dxy1 = lerp_macro(ry, dx01, dx11);

        let dxyz = lerp_macro(rz, dxy0, dxy1);
        output[oc] = dxyz as u16;
    }
}

/// C: `TetrahedralInterp16`. 3 inputs, pointer-walking form (tie order differs from `Eval4Inputs`).
pub fn tetrahedral_interp_16(p: &InterpParams, table: &[u16], input: &[u16], output: &mut [u16]) {
    let total_out = p.n_outputs as usize;

    let fx = to_fixed_domain((input[0] as u32).wrapping_mul(p.domain[0]) as i32);
    let fy = to_fixed_domain((input[1] as u32).wrapping_mul(p.domain[1]) as i32);
    let fz = to_fixed_domain((input[2] as u32).wrapping_mul(p.domain[2]) as i32);

    let x0 = fixed_to_int(fx);
    let y0 = fixed_to_int(fy);
    let z0 = fixed_to_int(fz);

    let rx = fixed_rest_to_int(fx);
    let ry = fixed_rest_to_int(fy);
    let rz = fixed_rest_to_int(fz);

    let xx0 = p.opta[2].wrapping_mul(x0 as u32);
    let mut x1: u32 = if input[0] == 0xFFFF { 0 } else { p.opta[2] };
    let yy0 = p.opta[1].wrapping_mul(y0 as u32);
    let mut y1: u32 = if input[1] == 0xFFFF { 0 } else { p.opta[1] };
    let zz0 = p.opta[0].wrapping_mul(z0 as u32);
    let mut z1: u32 = if input[2] == 0xFFFF { 0 } else { p.opta[0] };

    // `LutTable += X0+Y0+Z0`
    let base = xx0.wrapping_add(yy0).wrapping_add(zz0);

    // Which of the 6 tetrahedra; `perm` selects the c1/c2/c3 differencing order.
    // Offsets are accumulated exactly as in C.
    let branch: u8;
    if rx >= ry {
        if ry >= rz {
            y1 = y1.wrapping_add(x1);
            z1 = z1.wrapping_add(y1);
            branch = 0;
        } else if rz >= rx {
            x1 = x1.wrapping_add(z1);
            y1 = y1.wrapping_add(x1);
            branch = 1;
        } else {
            z1 = z1.wrapping_add(x1);
            y1 = y1.wrapping_add(z1);
            branch = 2;
        }
    } else if rx >= rz {
        x1 = x1.wrapping_add(y1);
        z1 = z1.wrapping_add(x1);
        branch = 3;
    } else if ry >= rz {
        z1 = z1.wrapping_add(y1);
        x1 = x1.wrapping_add(z1);
        branch = 4;
    } else {
        y1 = y1.wrapping_add(z1);
        x1 = x1.wrapping_add(y1);
        branch = 5;
    }

    for oc in 0..total_out {
        let cur = base.wrapping_add(oc as u32);
        let mut c1 = at(table, cur.wrapping_add(x1));
        let mut c2 = at(table, cur.wrapping_add(y1));
        let mut c3 = at(table, cur.wrapping_add(z1));
        let c0 = at(table, cur);
        match branch {
            0 => {
                c3 = c3.wrapping_sub(c2);
                c2 = c2.wrapping_sub(c1);
                c1 = c1.wrapping_sub(c0);
            }
            1 => {
                c2 = c2.wrapping_sub(c1);
                c1 = c1.wrapping_sub(c3);
                c3 = c3.wrapping_sub(c0);
            }
            2 => {
                c2 = c2.wrapping_sub(c3);
                c3 = c3.wrapping_sub(c1);
                c1 = c1.wrapping_sub(c0);
            }
            3 => {
                c3 = c3.wrapping_sub(c1);
                c1 = c1.wrapping_sub(c2);
                c2 = c2.wrapping_sub(c0);
            }
            4 => {
                c1 = c1.wrapping_sub(c3);
                c3 = c3.wrapping_sub(c2);
                c2 = c2.wrapping_sub(c0);
            }
            _ => {
                c1 = c1.wrapping_sub(c2);
                c2 = c2.wrapping_sub(c3);
                c3 = c3.wrapping_sub(c0);
            }
        }
        let rest = c1
            .wrapping_mul(rx)
            .wrapping_add(c2.wrapping_mul(ry))
            .wrapping_add(c3.wrapping_mul(rz))
            .wrapping_add(0x8001);
        output[oc] = (c0 as u16 as i32).wrapping_add(rest.wrapping_add(rest >> 16) >> 16) as u16;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intrp::Interpolator;

    /// Build params the way `_cmsComputeInterpParamsEx` does (test helper; the real constructor is another unit).
    pub(crate) fn mk(
        n_samples: &[u32],
        n_out: u32,
        f: fn(&InterpParams, &[u16], &[u16], &mut [u16]),
    ) -> InterpParams {
        let n_in = n_samples.len();
        let mut p = InterpParams {
            flags: 0,
            n_inputs: n_in as u32,
            n_outputs: n_out,
            n_samples: [0; 15],
            domain: [0; 15],
            opta: [0; 15],
            interp: Interpolator::L16(f),
        };
        for i in 0..n_in {
            p.n_samples[i] = n_samples[i];
            p.domain[i] = n_samples[i] - 1;
        }
        p.opta[0] = n_out;
        for i in 1..n_in {
            p.opta[i] = p.opta[i - 1] * n_samples[n_in - i];
        }
        p
    }

    fn rng(s: &mut u64) -> u32 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        (*s >> 16) as u32
    }

    #[test]
    fn lerp_1d_identity_ramp() {
        let t: [u16; 2] = [0, 0xFFFF];
        let p = mk(&[2], 1, lin_lerp_1d);
        let mut o = [0u16];
        for v in [0u16, 1, 0x7FFF, 0x8000, 0xFFFE, 0xFFFF] {
            lin_lerp_1d(&p, &t, &[v], &mut o);
            assert_eq!(o[0], v);
        }
        // Negative slope
        let t: [u16; 2] = [0xFFFF, 0];
        lin_lerp_1d(&p, &t, &[0x4000], &mut o);
        assert_eq!(o[0], 0xFFFF - 0x4000);
    }

    #[test]
    fn single_node_does_not_panic() {
        let t = [1234u16, 5, 6];
        let p = mk(&[1], 3, eval_1_input);
        let mut o = [0u16; 3];
        eval_1_input(&p, &t, &[0x1234], &mut o);
        assert_eq!(o, [1234, 5, 6]);
        let p = mk(&[1, 1, 1], 3, tetrahedral_interp_16);
        tetrahedral_interp_16(&p, &t, &[0x1234, 0, 7], &mut o);
        assert_eq!(o, [1234, 5, 6]);
    }

    #[test]
    fn tetra_corner_and_gray() {
        // 2x2x2 identity-ish CLUT, 3 outputs
        let mut t = alloc::vec::Vec::new();
        for x in 0..2u16 {
            for y in 0..2u16 {
                for z in 0..2u16 {
                    t.extend_from_slice(&[x * 0xFFFF, y * 0xFFFF, z * 0xFFFF]);
                }
            }
        }
        let p = mk(&[2, 2, 2], 3, tetrahedral_interp_16);
        let mut o = [0u16; 3];
        for v in [0u16, 0x1000, 0x8000, 0xFFFF] {
            tetrahedral_interp_16(&p, &t, &[v, v, v], &mut o);
            assert_eq!(o, [v, v, v]);
            trilinear_interp_16(&p, &t, &[v, v, v], &mut o);
            assert_eq!(o, [v, v, v]);
        }
        let p2 = mk(&[2, 2], 3, bilinear_interp_16);
        let t2: alloc::vec::Vec<u16> =
            [0u16, 0, 0, 0, 0xFFFF, 0, 0xFFFF, 0, 0, 0xFFFF, 0xFFFF, 0].into_iter().collect();
        bilinear_interp_16(&p2, &t2, &[0xFFFF, 0x8000], &mut o);
        assert_eq!(o[0], 0xFFFF);
    }

    #[test]
    fn random_no_panic_edges() {
        let mut s = 0x1234_5678_9abc_def1u64;
        for &n in &[2u32, 3, 5, 17] {
            let len = (n * n * n * 3) as usize;
            let t: alloc::vec::Vec<u16> = (0..len).map(|i| if i % 2 == 0 { 0 } else { 0xFFFF }).collect();
            let p = mk(&[n, n, n], 3, tetrahedral_interp_16);
            let mut o = [0u16; 3];
            for _ in 0..2000 {
                let i = [rng(&mut s) as u16, rng(&mut s) as u16, 0xFFFF];
                tetrahedral_interp_16(&p, &t, &i, &mut o);
                trilinear_interp_16(&p, &t, &i, &mut o);
            }
        }
    }
}
