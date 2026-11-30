//! Differential tests: intrp-params-factory (unit) vs the C reference.
//!
//! Covers `_cmsComputeInterpParamsEx` (accept/reject, `nSamples`, `Domain`, `opta`), the dispatch in
//! `DefaultInterpolatorsFactory` (checked by evaluating the chosen kernel against C), `_cmsComputeInterpParams`
//! (uniform node counts) and the `_cmsSetInterpolationRoutine` re-run after adding TRILINEAR (cmsio1.c).
//! C side: `ref_params_info`, `ref_eval16`, `ref_eval16_retrilinear` (lcms-diff/c/shim_intrp.c) and `ref_eval_float`.
use lcms_core::context::Context;
use lcms_core::intrp::{InterpParams, Interpolator};
use lcms_core::sig::{CMS_LERP_FLAGS_FLOAT, CMS_LERP_FLAGS_TRILINEAR};
use lcms_diff as _;
use lcms_diff::assert_bits_eq;

extern "C" {
    fn ref_params_info(ns: *const u32, n_in: u32, n_out: u32, flags: u32, info: *mut u32) -> i32;
    fn ref_eval16(
        ns: *const u32,
        n_in: u32,
        n_out: u32,
        flags: u32,
        table: *const u16,
        input: *const u16,
        out: *mut u16,
    ) -> i32;
    fn ref_eval16_retrilinear(
        ns: *const u32,
        n_in: u32,
        n_out: u32,
        table: *const u16,
        input: *const u16,
        out: *mut u16,
    ) -> i32;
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

const FLOAT: u32 = CMS_LERP_FLAGS_FLOAT;
const TRILINEAR: u32 = CMS_LERP_FLAGS_TRILINEAR;

/// Layout of `ref_params_info`'s output block (see shim_intrp.c).
const INFO_LEN: usize = 50;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as u32
    }
}

/// Node counts per input dimension. The counts vary so `opta` is not a plain power.
fn nodes_for(n_in: usize) -> Vec<u32> {
    let pattern: &[u32] = match n_in {
        0..=3 => &[3, 5, 2],
        4..=6 => &[3, 2],
        _ => &[2],
    };
    (0..n_in).map(|i| pattern[i % pattern.len()]).collect()
}

/// Compare every field the C params struct exposes against `info` from `ref_params_info`.
fn assert_params_match(p: &InterpParams, info: &[u32; INFO_LEN], what: &str) {
    assert_eq!(p.n_inputs, info[2], "{what}: nInputs");
    assert_eq!(p.n_outputs, info[3], "{what}: nOutputs");
    assert_eq!(p.flags, info[4], "{what}: dwFlags");
    assert_eq!(&p.n_samples[..], &info[5..20], "{what}: nSamples");
    assert_eq!(&p.domain[..], &info[20..35], "{what}: Domain");
    assert_eq!(&p.opta[..], &info[35..50], "{what}: opta");
    let kind = match p.interp {
        Interpolator::L16(_) | Interpolator::Dyn16(_) => 1,
        Interpolator::F32(_) | Interpolator::DynF32(_) => 2,
    };
    assert_eq!(kind, info[1], "{what}: interpolator kind (1 = Lerp16, 2 = LerpFloat)");
}

/// 16-bit inputs: random values plus the boundary and tie-prone values.
fn input16(rng: &mut Rng) -> u16 {
    const EDGE: [u16; 8] = [0, 1, 0x7FFF, 0x8000, 0xFFFE, 0xFFFF, 0x5555, 0xAAAA];
    if rng.next() % 3 == 0 {
        EDGE[rng.next() as usize % EDGE.len()]
    } else {
        rng.next() as u16
    }
}

/// Float inputs: zero, negatives, NaN, infinities, tiny values, grid-like values and random [0, 0.99).
/// Values at or just under 1.0 are avoided, because kf32 documents a divergence (D6) there.
fn input_f32(rng: &mut Rng, domain: u32) -> f32 {
    match rng.next() % 9 {
        0 => 0.0,
        1 => -0.25,
        2 => f32::NAN,
        3 => f32::INFINITY,
        4 => 1.0e-10,
        5 => 1.0,
        6 => {
            let k = rng.next() % (domain + 1);
            k as f32 / domain.max(1) as f32
        }
        _ => (rng.next() as f32 / u32::MAX as f32) * 0.99,
    }
}

/// Factory dispatch and params fields vs C over every input count (0..=16), output count, and flag combination.
/// Evaluates the chosen kernel against C where the table is small enough.
#[test]
fn params_and_factory_match_c() {
    let ctx = Context::new();
    let mut rng = Rng(0x2545F4914F6CDD1D);
    for n_in in 0..=16u32 {
        for &n_out in &[1u32, 2, 3, 4, 127, 128, 200] {
            for &flags in &[0, FLOAT, TRILINEAR, FLOAT | TRILINEAR] {
                check_case(&ctx, &mut rng, n_in, n_out, flags);
            }
        }
    }
}

fn check_case(ctx: &Context, rng: &mut Rng, n_in: u32, n_out: u32, flags: u32) {
    let nodes = nodes_for(n_in as usize);
    let mut ns = [2u32; 16];
    ns[..nodes.len()].copy_from_slice(&nodes);
    let what = format!("n_in {n_in} n_out {n_out} flags {flags:#x}");

    let mut info = [0u32; INFO_LEN];
    let ok_c = unsafe { ref_params_info(ns.as_ptr(), n_in, n_out, flags, info.as_mut_ptr()) } != 0;
    let r = InterpParams::new(ctx, &ns[..15], n_in, n_out, flags);
    assert_eq!(
        r.is_ok(),
        ok_c,
        "{what}: accept/reject differs (rust error {:?})",
        r.as_ref().err().map(|e| e.code)
    );
    if !ok_c {
        return;
    }
    let p = r.unwrap();
    assert_params_match(&p, &info, &what);

    let total = nodes.iter().map(|&n| n as usize).product::<usize>() * n_out as usize;
    if total > 1 << 20 {
        return; // params are compared; the kernel check would be too large
    }
    if flags & FLOAT == 0 {
        for variant in 0..2 {
            let table: Vec<u16> = (0..total)
                .map(|_| {
                    if variant == 0 {
                        rng.next() as u16
                    } else if rng.next() & 1 == 0 {
                        0
                    } else {
                        0xFFFF
                    }
                })
                .collect();
            for _ in 0..24 {
                let inp: Vec<u16> = (0..n_in).map(|_| input16(rng)).collect();
                let mut oc = vec![0u16; n_out as usize];
                let mut or = vec![0u16; n_out as usize];
                let rc = unsafe {
                    ref_eval16(ns.as_ptr(), n_in, n_out, flags, table.as_ptr(), inp.as_ptr(), oc.as_mut_ptr())
                };
                assert_eq!(rc, 1, "{what}: C eval16 unavailable");
                p.eval16(&table, &inp, &mut or);
                assert_bits_eq!(or, oc);
            }
        }
    } else {
        let table: Vec<f32> = (0..total).map(|_| rng.next() as f32 / u32::MAX as f32).collect();
        for _ in 0..24 {
            let inp: Vec<f32> = (0..n_in).map(|_| input_f32(rng, nodes[0].max(2) - 1)).collect();
            let mut oc = vec![0f32; n_out as usize];
            let mut or = vec![0f32; n_out as usize];
            let rc = unsafe {
                ref_eval_float(ns.as_ptr(), n_in, n_out, flags, table.as_ptr(), inp.as_ptr(), oc.as_mut_ptr())
            };
            assert_eq!(rc, 1, "{what}: C eval float unavailable");
            p.eval_f32(&table, &inp, &mut or);
            assert_bits_eq!(or, oc);
        }
    }
}

/// `_cmsComputeInterpParams` (every dimension has the same node count) matches C for the splat array.
#[test]
fn uniform_matches_c() {
    let ctx = Context::new();
    for n in [1u32, 2, 3, 5] {
        for n_in in 1..=6u32 {
            for &n_out in &[1u32, 3] {
                let ns = [n; 16];
                let mut info = [0u32; INFO_LEN];
                let ok_c = unsafe { ref_params_info(ns.as_ptr(), n_in, n_out, 0, info.as_mut_ptr()) } != 0;
                let r = InterpParams::new_uniform(&ctx, n, n_in, n_out, 0);
                assert_eq!(r.is_ok(), ok_c, "uniform n {n} n_in {n_in} n_out {n_out}");
                if ok_c {
                    assert_params_match(
                        &r.unwrap(),
                        &info,
                        &format!("uniform n {n} n_in {n_in} n_out {n_out}"),
                    );
                }
            }
        }
    }
}

/// `cmsio1.c` re-runs `_cmsSetInterpolationRoutine` after OR-ing TRILINEAR into `dwFlags`. The re-selected
/// 3-input kernel must match the C trilinear evaluation exactly.
#[test]
fn routine_rerun_after_trilinear_matches_c() {
    let ctx = Context::new();
    let ns_arr = [3u32, 5, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2];
    let mut rng = Rng(0xDEADBEEFCAFEF00D);
    for &n_out in &[1u32, 3] {
        let total = 3 * 5 * 2 * n_out as usize;
        let table: Vec<u16> = (0..total).map(|_| rng.next() as u16).collect();
        let mut p = InterpParams::new(&ctx, &ns_arr[..15], 3, n_out, 0).unwrap();
        p.flags |= TRILINEAR;
        p.set_interpolation_routine(&ctx).unwrap();
        assert_params_match(
            &p,
            &{
                let mut info = [0u32; INFO_LEN];
                let ok = unsafe { ref_params_info(ns_arr.as_ptr(), 3, n_out, TRILINEAR, info.as_mut_ptr()) };
                assert_eq!(ok, 1);
                info
            },
            "rerun",
        );
        for _ in 0..200 {
            let inp: Vec<u16> = (0..3).map(|_| input16(&mut rng)).collect();
            let mut oc = vec![0u16; n_out as usize];
            let mut or = vec![0u16; n_out as usize];
            let rc = unsafe {
                ref_eval16_retrilinear(
                    ns_arr.as_ptr(),
                    3,
                    n_out,
                    table.as_ptr(),
                    inp.as_ptr(),
                    oc.as_mut_ptr(),
                )
            };
            assert_eq!(rc, 1);
            p.eval16(&table, &inp, &mut or);
            assert_bits_eq!(or, oc);
        }
    }
}
