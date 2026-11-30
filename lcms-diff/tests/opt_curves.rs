//! Differential tests for lcms_core::opt::curves (opt-join-curves) against `OptimizeByJoiningCurves` in src/cmsopt.c,
//! reached through `ref_join_curves` in lcms-diff/c/shim_opt.c.
extern crate lcms_diff;

use lcms_core::context::Context;
use lcms_core::format::{PixelFormat, TYPE_GRAY_8, TYPE_RGB_16, TYPE_RGB_8, TYPE_RGB_FLT};
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::opt::curves::optimize_by_joining_curves;
use proptest::prelude::*;

extern "C" {
    fn ref_join_curves(
        n: u32,
        n_stages: u32,
        len: u32,
        tab: *const u16,
        fmt_in: u32,
        fmt_out: u32,
        flags_io: *mut u32,
        nstages_out: *mut u32,
        count: u32,
        i: *const u16,
        o: *mut u16,
        fin: *const f32,
        fout: *mut f32,
    ) -> i32;
}

fn run_case(n: usize, n_stages: usize, len: usize, tab: &[u16], fmt: PixelFormat, fmt_out: PixelFormat, ins: &[u16], fins: &[f32]) {
    let count = ins.len() / n;
    // C
    let mut flags_c = 0u32;
    let mut ns_c = 0u32;
    let mut out_c = vec![0u16; ins.len()];
    let mut fout_c = vec![0f32; ins.len()];
    let r_c = unsafe {
        ref_join_curves(
            n as u32, n_stages as u32, len as u32, tab.as_ptr(), fmt.0, fmt_out.0, &mut flags_c, &mut ns_c,
            count as u32, ins.as_ptr(), out_c.as_mut_ptr(), fins.as_ptr(), fout_c.as_mut_ptr(),
        )
    } != 0;
    // Rust
    let ctx = Context::new();
    let mut p = Pipeline::new(n as u32, n as u32).unwrap();
    for s in 0..n_stages {
        let cs: Vec<ToneCurve> = (0..n)
            .map(|c| {
                let o = (s * n + c) * len;
                ToneCurve::build_tabulated16(&ctx, &tab[o..o + len]).unwrap()
            })
            .collect();
        p.insert_stage(StageLoc::End, Stage::alloc_tone_curves(&ctx, n as u32, Some(&cs)).unwrap()).unwrap();
    }
    let (mut fi, mut fo, mut flags_r) = (fmt, fmt_out, 0u32);
    let r_r = optimize_by_joining_curves(&ctx, &mut p, 0, &mut fi, &mut fo, &mut flags_r);
    assert_eq!(r_r, r_c);
    assert_eq!(flags_r, flags_c);
    assert_eq!(p.stage_count() as u32, ns_c);
    let mut o16 = vec![0u16; n];
    let mut of = vec![0f32; n];
    for k in 0..count {
        p.eval16(&ins[k * n..(k + 1) * n], &mut o16);
        assert_eq!(&o16[..], &out_c[k * n..(k + 1) * n], "eval16 at {k}");
        p.eval_f32(&fins[k * n..(k + 1) * n], &mut of);
        for j in 0..n {
            assert_eq!(of[j].to_bits(), fout_c[k * n + j].to_bits(), "float at {k},{j}");
        }
    }
}

fn table(len: usize) -> impl Strategy<Value = Vec<u16>> {
    prop_oneof![
        prop::collection::vec(any::<u16>(), len),
        // monotone tables hit the near-linear and degenerate paths
        prop::collection::vec(any::<u16>(), len).prop_map(|mut v| {
            v.sort();
            v
        }),
    ]
}

fn case_strategy() -> impl Strategy<Value = (usize, usize, usize, usize, Vec<u16>)> {
    (1usize..=4, 0usize..=3, 2usize..=64, 0usize..3).prop_flat_map(|(n, st, len, f)| {
        table(n * st.max(1) * len).prop_map(move |t| (n, st, len, f, t))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]
    #[test]
    fn join_matches_c((n, n_stages, len, fmt_sel, tab) in case_strategy()) {
        let fmt = [TYPE_RGB_16, TYPE_RGB_8, TYPE_GRAY_8][fmt_sel];
        let ins: Vec<u16> = (0..n * 64).map(|i| (i as u32).wrapping_mul(2654435761u32).wrapping_shr(8) as u16).collect();
        let fins: Vec<f32> = ins.iter().map(|&v| v as f32 / 65535.0).collect();
        run_case(n, n_stages, len, &tab, fmt, fmt, &ins, &fins);
    }
}

#[test]
fn linear_gives_identity() {
    for n in 1..=4usize {
        let tab: Vec<u16> = (0..n * 2).flat_map(|_| [0u16, 65535]).collect();
        let ins: Vec<u16> = (0..n * 100).map(|i| (i * 977) as u16).collect();
        let fins: Vec<f32> = ins.iter().map(|&v| v as f32 / 65535.0).collect();
        run_case(n, 2, 2, &tab, TYPE_RGB_16, TYPE_RGB_16, &ins, &fins);
        run_case(n, 1, 2, &tab, TYPE_RGB_8, TYPE_RGB_8, &ins, &fins);
    }
}

#[test]
fn float_formats_rejected() {
    let tab = [0u16, 65535, 0, 65535, 0, 65535];
    let ins = [1u16, 2, 3];
    let fins = [0.1f32, 0.2, 0.3];
    run_case(3, 1, 2, &tab, TYPE_RGB_FLT, TYPE_RGB_16, &ins, &fins);
    run_case(3, 1, 2, &tab, TYPE_RGB_16, TYPE_RGB_FLT, &ins, &fins);
}

#[test]
fn exhaustive_single_gamma_16bit_and_8bit() {
    // One 1-channel curve, every 16-bit input.
    let tab: Vec<u16> = (0..256u32).map(|i| ((i * i) >> 0).min(65535) as u16).collect();
    let ins: Vec<u16> = (0..=65535u32).map(|v| v as u16).collect();
    let fins: Vec<f32> = ins.iter().map(|&v| v as f32 / 65535.0).collect();
    run_case(1, 1, 256, &tab, TYPE_RGB_16, TYPE_RGB_16, &ins, &fins);
    run_case(1, 1, 256, &tab, TYPE_GRAY_8, TYPE_GRAY_8, &ins, &fins);
}
