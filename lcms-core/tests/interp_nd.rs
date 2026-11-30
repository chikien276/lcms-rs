//! Testbed port, N-dimensional interpolation checks (unit `test-interp-nd`).
//!
//! C: `testbed/testcms2.c` lines 1696-2200 (`Fn8D1..3`, `Sampler3D..8D`, `CheckOne3D..8D`, `Check3Dinterp`,
//! `Check3DinterpGranular`, `Check4Dinterp`, `Check4DinterpGranular`, `Check4DinterpResampled`,
//! `Check5DinterpGranular`..`Check8DinterpGranular`). Bit-exact comparison against the C pipelines lives in
//! `lcms-diff/tests/testbed_interp_nd.rs`.
mod common;

use common::*;
use lcms_core::format::{TYPE_CMYK_16, TYPE_RGB_16};
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::opt::optimize_pipeline;
use lcms_core::sig::{flags_gridpoints, FLAGS_FORCE_CLUT, INTENT_RELATIVE_COLORIMETRIC};

fn fmt_err(e: lcms_core::Error) -> String {
    format!("{e:?}")
}

/// C: `Fn8D1`. The sum is done in `int` (u16 operands promote), the quotient truncated to u16.
fn fn8d1(a: [u16; 8], m: u32) -> u16 {
    let s: u32 = a.iter().map(|&x| x as u32).sum();
    (s / m) as u16
}

/// C: `Fn8D2`.
fn fn8d2(a: [u16; 8], m: u32) -> u16 {
    let w = [1u32, 3, 3, 1, 1, 1, 1, 1];
    let s: u32 = a.iter().zip(w).map(|(&x, w)| x as u32 * w).sum();
    (s / (m + 4)) as u16
}

/// C: `Fn8D3`.
fn fn8d3(a: [u16; 8], m: u32) -> u16 {
    let w = [3u32, 2, 3, 1, 1, 1, 1, 1];
    let s: u32 = a.iter().zip(w).map(|(&x, w)| x as u32 * w).sum();
    (s / (m + 5)) as u16
}

/// C: `Sampler3D`..`Sampler8D` (N = `input.len()`, the missing inputs are zero).
fn sampler_nd(input: &[u16], out: &mut [u16]) -> bool {
    let mut a = [0u16; 8];
    a[..input.len()].copy_from_slice(input);
    let m = input.len() as u32;
    out[0] = fn8d1(a, m);
    out[1] = fn8d2(a, m);
    out[2] = fn8d3(a, m);
    true
}

/// C: `CheckOne3D`..`CheckOne8D`: interpolated pipeline output against the real function, tolerance 2.
fn check_one(h: &mut Harness, lut: &Pipeline, input: &[u16]) -> TestResult {
    let mut out1 = [0u16; 3];
    lut.eval16(input, &mut out1);
    let mut out2 = [0u16; 3];
    sampler_nd(input, &mut out2);
    h.is_good_word_prec("Channel 1", out1[0], out2[0], 2)?;
    h.is_good_word_prec("Channel 2", out1[1], out2[1], 2)?;
    h.is_good_word_prec("Channel 3", out1[2], out2[2], 2)
}

/// Builds the `cmsPipelineAlloc` + CLUT + `cmsStageSampleCLut16bit` + insert-at-begin pipeline.
fn build(h: &Harness, dims: &[u32], uniform: bool) -> Result<Pipeline, String> {
    let n = dims.len() as u32;
    let mut lut = Pipeline::new(n, 3).map_err(fmt_err)?;
    let mut mpe = if uniform {
        Stage::alloc_clut_16bit(&h.ctx, dims[0], n, 3, None)
    } else {
        Stage::alloc_clut_16bit_granular(&h.ctx, dims, n, 3, None)
    }
    .map_err(fmt_err)?;
    mpe.sample_clut_16bit(&mut |i, o| sampler_nd(i, o), 0);
    lut.insert_stage(StageLoc::Begin, mpe).map_err(fmt_err)?;
    Ok(lut)
}

/// The 8 probe points of the C checks, extended with the extra coordinates used by the 5D..8D versions.
const PROBES: [[u16; 8]; 8] = [
    [0, 0, 0, 0, 0, 0, 0, 0],
    [0xffff; 8],
    [0x8080, 0x8080, 0x8080, 0x8080, 0x1234, 0x1122, 0x0056, 0x0011],
    [0x0000, 0xFE00, 0x80FF, 0x8888, 0x8078, 0x2233, 0x0088, 0x2020],
    [0x1111, 0x2222, 0x3333, 0x4444, 0x1455, 0x3344, 0x1987, 0x4532],
    [0x0000, 0x0012, 0x0013, 0x0014, 0x2333, 0x4455, 0x9988, 0x1200],
    [0x3141, 0x1415, 0x1592, 0x9261, 0x4567, 0x5566, 0xfe56, 0x6666],
    [0xFF00, 0xFF01, 0xFF12, 0xFF13, 0xF344, 0x6677, 0xbabe, 0xface],
];

/// Slots 0..N of every row match the C literals of the N-dimensional check; slicing works for N = 3..8.
fn run_probes(h: &mut Harness, lut: &Pipeline, n: usize) -> TestResult {
    for p in PROBES.iter() {
        check_one(h, lut, &p[..n])?;
    }
    Ok(())
}

fn nd(title: &str, dims: &[u32], uniform: bool) {
    check(title, |h| {
        let lut = build(h, dims, uniform)?;
        run_probes(h, &lut, dims.len())
    });
}

#[test]
fn fn8d_arithmetic() {
    assert_eq!(fn8d1([0xffff; 8], 8), 0xffff);
    assert_eq!(fn8d1([1, 2, 3, 0, 0, 0, 0, 0], 3), 2);
    assert_eq!(fn8d2([1, 1, 1, 1, 0, 0, 0, 0], 3), 8 / 7);
    assert_eq!(fn8d3([1, 1, 1, 1, 0, 0, 0, 0], 3), 9 / 8);
    // weights sum to 13 = m + 5, so the all-ones input saturates exactly
    assert_eq!(fn8d3([0xffff; 8], 8), 0xffff);
}

#[test]
fn check_3d_interp() {
    nd("3D interpolation", &[9, 9, 9], true);
}

#[test]
fn check_3d_interp_granular() {
    nd("3D interpolation Granular", &[7, 8, 9], false);
}

#[test]
fn check_4d_interp() {
    nd("4D interpolation", &[9, 9, 9, 9], true);
}

#[test]
fn check_4d_interp_granular() {
    nd("4D interpolation Granular", &[9, 8, 7, 6], false);
}

#[test]
fn check_5d_interp_granular() {
    nd("5D interpolation Granular", &[3, 2, 2, 2, 2], false);
}

#[test]
fn check_6d_interp_granular() {
    nd("6D interpolation Granular", &[4, 3, 3, 2, 2, 2], false);
}

#[test]
fn check_7d_interp_granular() {
    nd("7D interpolation Granular", &[4, 3, 3, 2, 2, 2, 2], false);
}

#[test]
fn check_8d_interp_granular() {
    nd("8D interpolation Granular", &[4, 3, 3, 2, 2, 2, 2, 2], false);
}

#[test]
fn check_4d_interp_resampled() {
    check("4D interpolation Resampled", |h| {
        let mut lut = build(h, &[9, 9, 9, 9], true)?;
        let mut in_fmt = TYPE_CMYK_16;
        let mut out_fmt = TYPE_RGB_16;
        let mut flags = FLAGS_FORCE_CLUT | flags_gridpoints(9);
        if !optimize_pipeline(&h.ctx, &mut lut, INTENT_RELATIVE_COLORIMETRIC, &mut in_fmt, &mut out_fmt, &mut flags) {
            return Err("Cannot resample 4D CLUT".into());
        }
        run_probes(h, &lut, 4)
    });
}
