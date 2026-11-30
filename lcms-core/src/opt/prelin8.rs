//! 8-bit Shaper-CLUT optimization (3 inputs) of `cmsopt.c` (unit opt-prelin8).
//!
//! C: `Prelin8Data`, `PrelinOpt8alloc`, `Prelin8free` (Drop), `Prelin8dup` (Clone), `PrelinEval8`.
//! The C struct holds a not-owned pointer to the interpolation parameters. Here the evaluator owns a
//! [`Lerp16Table`] (parameters plus a shared `Arc<[u16]>` table), so `Clone` shares the table.

use crate::cms_err;
use crate::error::Result;
use crate::fixed::{from_8_to_16, to_fixed_domain};
use crate::gamma::ToneCurve;
use crate::lut::OptimizedEval16;
use crate::opt::eval::Lerp16Table;
use alloc::boxed::Box;
use alloc::vec::Vec;

/// C: `Prelin8Data`. Precomputed nodes and offsets for 8-bit input data (heap allocated, ~9 KB).
#[derive(Clone)]
pub struct Prelin8 {
    clut: Lerp16Table,
    rx: Box<[u16]>,
    ry: Box<[u16]>,
    rz: Box<[u16]>,
    x0: Box<[u32]>,
    y0: Box<[u32]>,
    z0: Box<[u32]>,
}

impl Prelin8 {
    /// C: `PrelinOpt8alloc`. `g` of `None` is C's NULL curve array (identity prelinearization).
    // DIVERGENCE(opt-prelin8): C assumes a 3-input CLUT and `G` with 3 curves (undefined behaviour otherwise).
    // Rust returns `Err(Range)` when the CLUT does not have 3 inputs or `g` has fewer than 3 curves.
    pub fn alloc(clut: Lerp16Table, g: Option<&[ToneCurve]>) -> Result<Self> {
        if clut.params.n_inputs != 3 {
            return Err(cms_err!(Range, "prelin8 needs a 3 input CLUT, got {}", clut.params.n_inputs));
        }
        if let Some(g) = g {
            if g.len() < 3 {
                return Err(cms_err!(Range, "prelin8 needs 3 curves, got {}", g.len()));
            }
        }
        let p = &clut.params;
        let mut rx = Vec::with_capacity(256);
        let mut ry = Vec::with_capacity(256);
        let mut rz = Vec::with_capacity(256);
        let mut x0 = Vec::with_capacity(256);
        let mut y0 = Vec::with_capacity(256);
        let mut z0 = Vec::with_capacity(256);
        for i in 0..256usize {
            let v16 = from_8_to_16(i as u8);
            let input = match g {
                Some(g) => [g[0].eval16(v16), g[1].eval16(v16), g[2].eval16(v16)],
                None => [v16, v16, v16],
            };
            // Move to 0..1.0 in fixed domain. u16 * u32 is u32 in C, then cast to int.
            let v1 = to_fixed_domain((input[0] as u32).wrapping_mul(p.domain[0]) as i32);
            let v2 = to_fixed_domain((input[1] as u32).wrapping_mul(p.domain[1]) as i32);
            let v3 = to_fixed_domain((input[2] as u32).wrapping_mul(p.domain[2]) as i32);

            // FIXED_TO_INT is x >> 16 (arithmetic); u32 * int is a wrapping u32 multiply.
            x0.push(p.opta[2].wrapping_mul((v1 >> 16) as u32));
            y0.push(p.opta[1].wrapping_mul((v2 >> 16) as u32));
            z0.push(p.opta[0].wrapping_mul((v3 >> 16) as u32));
            rx.push((v1 & 0xFFFF) as u16);
            ry.push((v2 & 0xFFFF) as u16);
            rz.push((v3 & 0xFFFF) as u16);
        }
        Ok(Prelin8 {
            clut,
            rx: rx.into_boxed_slice(),
            ry: ry.into_boxed_slice(),
            rz: rz.into_boxed_slice(),
            x0: x0.into_boxed_slice(),
            y0: y0.into_boxed_slice(),
            z0: z0.into_boxed_slice(),
        })
    }

    /// The six precomputed tables (X0, Y0, Z0, rx, ry, rz), for tests.
    pub fn tables(&self) -> (&[u32], &[u32], &[u32], &[u16], &[u16], &[u16]) {
        (&self.x0, &self.y0, &self.z0, &self.rx, &self.ry, &self.rz)
    }

    /// C: `PrelinEval8`. `input` needs 3 entries and `output` needs `n_outputs` entries.
    pub fn eval16(&self, input: &[u16], output: &mut [u16]) {
        let p = &self.clut.params;
        let lut = &self.clut.table;
        let total_out = p.n_outputs as usize;

        let r = (input[0] >> 8) as usize;
        let g = (input[1] >> 8) as usize;
        let b = (input[2] >> 8) as usize;

        let x0 = self.x0[r] as i32;
        let y0 = self.y0[g] as i32;
        let z0 = self.z0[b] as i32;

        let rx = self.rx[r] as i32;
        let ry = self.ry[g] as i32;
        let rz = self.rz[b] as i32;

        let x1 = x0.wrapping_add(if rx == 0 { 0 } else { p.opta[2] } as i32);
        let y1 = y0.wrapping_add(if ry == 0 { 0 } else { p.opta[1] } as i32);
        let z1 = z0.wrapping_add(if rz == 0 { 0 } else { p.opta[0] } as i32);

        for out_chan in 0..total_out {
            let dens = |i: i32, j: i32, k: i32| -> i32 {
                lut[i.wrapping_add(j).wrapping_add(k).wrapping_add(out_chan as i32) as usize] as i32
            };
            let c0 = dens(x0, y0, z0);
            let (c1, c2, c3);
            if rx >= ry && ry >= rz {
                c1 = dens(x1, y0, z0).wrapping_sub(c0);
                c2 = dens(x1, y1, z0).wrapping_sub(dens(x1, y0, z0));
                c3 = dens(x1, y1, z1).wrapping_sub(dens(x1, y1, z0));
            } else if rx >= rz && rz >= ry {
                c1 = dens(x1, y0, z0).wrapping_sub(c0);
                c2 = dens(x1, y1, z1).wrapping_sub(dens(x1, y0, z1));
                c3 = dens(x1, y0, z1).wrapping_sub(dens(x1, y0, z0));
            } else if rz >= rx && rx >= ry {
                c1 = dens(x1, y0, z1).wrapping_sub(dens(x0, y0, z1));
                c2 = dens(x1, y1, z1).wrapping_sub(dens(x1, y0, z1));
                c3 = dens(x0, y0, z1).wrapping_sub(c0);
            } else if ry >= rx && rx >= rz {
                c1 = dens(x1, y1, z0).wrapping_sub(dens(x0, y1, z0));
                c2 = dens(x0, y1, z0).wrapping_sub(c0);
                c3 = dens(x1, y1, z1).wrapping_sub(dens(x1, y1, z0));
            } else if ry >= rz && rz >= rx {
                c1 = dens(x1, y1, z1).wrapping_sub(dens(x0, y1, z1));
                c2 = dens(x0, y1, z0).wrapping_sub(c0);
                c3 = dens(x0, y1, z1).wrapping_sub(dens(x0, y1, z0));
            } else if rz >= ry && ry >= rx {
                c1 = dens(x1, y1, z1).wrapping_sub(dens(x0, y1, z1));
                c2 = dens(x0, y1, z1).wrapping_sub(dens(x0, y0, z1));
                c3 = dens(x0, y0, z1).wrapping_sub(c0);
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
            output[out_chan] = c0.wrapping_add(rest.wrapping_add(rest >> 16) >> 16) as u16;
        }
    }
}

impl OptimizedEval16 for Prelin8 {
    fn eval16(&self, input: &[u16], out: &mut [u16]) {
        Prelin8::eval16(self, input, out)
    }

    fn box_clone(&self) -> Option<Box<dyn OptimizedEval16>> {
        Some(Box::new(self.clone()))
    }
}
