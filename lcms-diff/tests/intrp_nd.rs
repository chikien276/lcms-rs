//! Differential tests: 4..15 input interpolators (16-bit and float) vs the C reference (unit intrp-nd).
//! C 16-bit slot is taken from `_cmsComputeInterpParamsEx` (Interpolation union @208 on LP64); float via `ref_eval_float`.
use lcms_core::intrp::nd::*;
use lcms_core::intrp::{InterpParams, Interpolator};
use lcms_diff as _;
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
    fn ref_eval_float(
        ns: *const u32,
        n_in: u32,
        n_out: u32,
        flags: u32,
        table: *const f32,
        i: *const f32,
        o: *mut f32,
    ) -> i32;
}
type Lerp16 = unsafe extern "C" fn(*const u16, *mut u16, *const c_void);

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as u32
    }
}

fn mk<T>(samples: &[u32], n_out: u32, interp: Interpolator) -> InterpParams {
    let _ = std::marker::PhantomData::<T>;
    let n_in = samples.len();
    let mut p = InterpParams {
        flags: 0,
        n_inputs: n_in as u32,
        n_outputs: n_out,
        n_samples: [0; 15],
        domain: [0; 15],
        opta: [0; 15],
        interp,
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

const EDGE: [u16; 6] = [0, 1, 0x8000, 0xFFFE, 0xFFFF, 0x5555];

fn run16(samples: &[u32], n_out: u32, iters: usize) {
    let n_in = samples.len();
    let f = lerp16_for(n_in as u32).unwrap();
    let mut rng = Rng(0x9E3779B97F4A7C15 ^ (n_in as u64 * 7919));
    let len = samples.iter().product::<u32>() as usize * n_out as usize;
    for kind in 0..3 {
        let t: Vec<u16> = (0..len)
            .map(|i| match kind {
                0 => rng.next() as u16,
                1 => {
                    if rng.next() & 1 == 0 {
                        0
                    } else {
                        0xFFFF
                    }
                }
                _ => (i * 977) as u16,
            })
            .collect();
        let cp = unsafe {
            _cmsComputeInterpParamsEx(
                std::ptr::null_mut(),
                samples.as_ptr(),
                n_in as u32,
                n_out,
                t.as_ptr() as *const c_void,
                0,
            )
        };
        assert!(!cp.is_null());
        let cf: Lerp16 = unsafe { (*((cp as *const u8).add(208) as *const Option<Lerp16>)).unwrap() };
        let r = mk::<u16>(samples, n_out, Interpolator::L16(f));
        let check = |inp: &[u16]| {
            let mut oc = vec![0u16; n_out as usize];
            let mut or = vec![0u16; n_out as usize];
            unsafe { cf(inp.as_ptr(), oc.as_mut_ptr(), cp) };
            f(&r, &t, inp, &mut or);
            assert_eq!(oc, or, "samples {samples:?} out {n_out} kind {kind} input {inp:x?}");
        };
        for _ in 0..iters {
            let inp: Vec<u16> = (0..n_in).map(|_| rng.next() as u16).collect();
            check(&inp);
            let edge: Vec<u16> = (0..n_in).map(|_| EDGE[rng.next() as usize % EDGE.len()]).collect();
            check(&edge);
            let mut tie = inp.clone();
            for j in 1..n_in {
                if rng.next() & 1 == 0 {
                    tie[j] = tie[j - 1];
                }
            }
            check(&tie);
        }
        unsafe { _cmsFreeInterpParams(cp) };
    }
}

fn fval(rng: &mut Rng) -> f32 {
    match rng.next() % 12 {
        0 => 0.0,
        1 => 1.0,
        2 => -1.0,
        3 => 2.0,
        4 => f32::NAN,
        5 => f32::INFINITY,
        6 => 1e-10,
        7 => 0.5,
        8 => (rng.next() % 65) as f32 / 64.0,
        _ => (rng.next() % 100001) as f32 / 100000.0,
    }
}

fn hits_div(samples: &[u32], inp: &[f32]) -> bool {
    inp.iter().zip(samples).any(|(&v, &n)| {
        let c = lcms_core::fixed::fclamp(v);
        c < 1.0 && c * ((n - 1) as f32) >= (n - 1) as f32
    })
}

fn run_f(samples: &[u32], n_out: u32, iters: usize) {
    let n_in = samples.len();
    let f = lerp_f32_for(n_in as u32).unwrap();
    let mut rng = Rng(0xDEADBEEFCAFEF00D ^ (n_in as u64 * 104729));
    let len = samples.iter().product::<u32>() as usize * n_out as usize;
    let r = mk::<f32>(samples, n_out, Interpolator::F32(f));
    for _ in 0..3 {
        let t: Vec<f32> = (0..len).map(|_| (rng.next() % 40001) as f32 / 10000.0 - 2.0).collect();
        for _ in 0..iters {
            let inp: Vec<f32> = (0..n_in).map(|_| fval(&mut rng)).collect();
            if hits_div(samples, &inp) {
                continue;
            }
            let mut o_r = vec![0f32; n_out as usize];
            let mut o_c = vec![0f32; n_out as usize];
            f(&r, &t, &inp, &mut o_r);
            let ok = unsafe {
                ref_eval_float(
                    samples.as_ptr(),
                    n_in as u32,
                    n_out,
                    1,
                    t.as_ptr(),
                    inp.as_ptr(),
                    o_c.as_mut_ptr(),
                )
            };
            assert_eq!(ok, 1);
            for k in 0..n_out as usize {
                assert!(
                    o_r[k].to_bits() == o_c[k].to_bits() || (o_r[k].is_nan() && o_c[k].is_nan()),
                    "samples {samples:?} in {inp:?} out {k}: rust {} C {}",
                    o_r[k],
                    o_c[k]
                );
            }
        }
    }
}

fn shapes(n: usize) -> Vec<Vec<u32>> {
    let mut v = vec![vec![2u32; n]];
    if n <= 6 {
        v.push(vec![3; n]);
    }
    if n <= 4 {
        v.push(vec![5; n]);
        v.push(vec![9; n]);
    }
    if n >= 4 && n <= 8 {
        v.push((0..n).map(|i| 2 + (i as u32 % 3)).collect());
    }
    v
}

#[test]
fn diff_16() {
    for n in 4..=15usize {
        for s in shapes(n) {
            let iters = if s.iter().product::<u32>() > 100_000 { 800 } else { 3000 };
            for &o in &[1u32, 3, 4] {
                run16(&s, o, iters / 3);
            }
        }
    }
}

#[test]
fn diff_float() {
    for n in 4..=15usize {
        for s in shapes(n) {
            let iters = if s.iter().product::<u32>() > 100_000 { 800 } else { 3000 };
            for &o in &[1u32, 3, 4] {
                run_f(&s, o, iters / 3);
            }
        }
    }
}
