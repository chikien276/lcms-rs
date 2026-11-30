//! Differential tests for lcms_core::intrp::k16 against the C library (cmsintrp.c).
//! The C interpolator is obtained from `_cmsComputeInterpParamsEx` and its `Interpolation.Lerp16` slot
//! (layout of cmsInterpParams on LP64: 8 ctx, 3x u32, 3x[15] u32, ptr Table @200, Interpolation @208).
use lcms_core::intrp::k16::*;
use lcms_core::intrp::{InterpParams, Interpolator};
use std::ffi::c_void;

extern "C" {
    fn _cmsComputeInterpParamsEx(
        ctx: *mut c_void,
        samples: *const u32,
        n_in: u32,
        n_out: u32,
        table: *const c_void,
        flags: u32,
    ) -> *mut c_void;
    fn _cmsFreeInterpParams(p: *mut c_void);
}
type Lerp16 = unsafe extern "C" fn(*const u16, *mut u16, *const c_void);

struct CParams(*mut c_void);
impl CParams {
    fn new(samples: &[u32], n_out: u32, table: &[u16], flags: u32) -> Self {
        let p = unsafe {
            _cmsComputeInterpParamsEx(
                std::ptr::null_mut(),
                samples.as_ptr(),
                samples.len() as u32,
                n_out,
                table.as_ptr() as *const c_void,
                flags,
            )
        };
        assert!(!p.is_null());
        CParams(p)
    }
    fn eval(&self, i: &[u16], o: &mut [u16]) {
        unsafe {
            let f: Option<Lerp16> = *((self.0 as *const u8).add(208) as *const Option<Lerp16>);
            (f.unwrap())(i.as_ptr(), o.as_mut_ptr(), self.0);
        }
    }
}
impl Drop for CParams {
    fn drop(&mut self) {
        unsafe { _cmsFreeInterpParams(self.0) }
    }
}

fn rp(samples: &[u32], n_out: u32, f: fn(&InterpParams, &[u16], &[u16], &mut [u16])) -> InterpParams {
    let n_in = samples.len();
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
        p.n_samples[i] = samples[i];
        p.domain[i] = samples[i] - 1;
    }
    p.opta[0] = n_out;
    for i in 1..n_in {
        p.opta[i] = p.opta[i - 1] * samples[n_in - i];
    }
    p
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as u32
    }
}
const EDGE: [u16; 8] = [0, 1, 0x7FFF, 0x8000, 0xFFFE, 0xFFFF, 0x5555, 0xAAAA];

fn table(kind: u32, len: usize, rng: &mut Rng) -> Vec<u16> {
    (0..len)
        .map(|i| match kind {
            0 => rng.next() as u16,
            1 => {
                if i % 2 == 0 {
                    0
                } else {
                    0xFFFF
                }
            }
            2 => {
                if rng.next() & 1 == 0 {
                    0
                } else {
                    0xFFFF
                }
            }
            _ => (i * 977) as u16,
        })
        .collect()
}

fn run(
    samples: &[u32],
    n_out: u32,
    flags: u32,
    f: fn(&InterpParams, &[u16], &[u16], &mut [u16]),
    exhaustive_axis0: bool,
) {
    let mut rng = Rng(0x9E3779B97F4A7C15);
    let len = samples.iter().product::<u32>() as usize * n_out as usize;
    for kind in 0..4 {
        let t = table(kind, len, &mut rng);
        let c = CParams::new(samples, n_out, &t, flags);
        let r = rp(samples, n_out, f);
        let n_in = samples.len();
        let check = |inp: &[u16]| {
            let mut oc = vec![0u16; n_out as usize];
            let mut or = vec![0u16; n_out as usize];
            c.eval(inp, &mut oc);
            f(&r, &t, inp, &mut or);
            assert_eq!(oc, or, "samples {:?} out {} kind {} input {:x?}", samples, n_out, kind, inp);
        };
        if exhaustive_axis0 {
            for v in 0..=0xFFFFu32 {
                check(&[v as u16]);
            }
        }
        // corners
        let combos = EDGE.len().pow(n_in as u32);
        for c_i in 0..combos {
            let mut k = c_i;
            let inp: Vec<u16> = (0..n_in)
                .map(|_| {
                    let v = EDGE[k % EDGE.len()];
                    k /= EDGE.len();
                    v
                })
                .collect();
            check(&inp);
        }
        for _ in 0..20000 {
            let inp: Vec<u16> = (0..n_in).map(|_| rng.next() as u16).collect();
            check(&inp);
            // force ties
            let mut tie = inp.clone();
            if n_in > 1 {
                tie[1] = tie[0];
            }
            if n_in > 2 {
                tie[2] = if rng.next() & 1 == 0 { tie[0] } else { tie[2] };
            }
            check(&tie);
        }
    }
}

#[test]
fn diff_1d() {
    for &n in &[1u32, 2, 3, 17, 256, 4096, 32768] {
        run(&[n], 1, 0, lin_lerp_1d, true);
        run(&[n], 3, 0, eval_1_input, n < 256);
    }
}

#[test]
fn diff_2d() {
    for &n in &[2u32, 3, 5, 9, 17, 33, 255] {
        for &o in &[1u32, 3, 4, 7] {
            run(&[n, n], o, 0, bilinear_interp_16, false);
        }
    }
    run(&[3, 7], 3, 0, bilinear_interp_16, false);
    run(&[1, 4], 3, 0, bilinear_interp_16, false);
}

#[test]
fn diff_3d() {
    for &n in &[2u32, 3, 5, 9, 17, 33] {
        for &o in &[1u32, 3, 4, 7] {
            run(&[n, n, n], o, 0, tetrahedral_interp_16, false);
            run(&[n, n, n], o, 0x100, trilinear_interp_16, false);
        }
    }
    run(&[3, 5, 7], 3, 0, tetrahedral_interp_16, false);
    run(&[3, 5, 7], 3, 0x100, trilinear_interp_16, false);
    run(&[2, 1, 3], 3, 0, tetrahedral_interp_16, false);
}

#[test]
fn link_anchor() {
    // Forces linking of the C reference archive through lcms_diff.
    assert!(lcms_diff::ffi::cmsCreate_sRGBProfile as usize != 0);
}
