//! Differential tests for the testbed N-D interpolation checks (unit `test-interp-nd`).
//! The same pipelines as `testcms2.c` 1696-2200 are built with the C library (cmsStageAllocCLut16bit[Granular],
//! cmsStageSampleCLut16bit, cmsPipelineEval16, `_cmsOptimizePipeline` through the opt shim) and compared bit for bit
//! with the Rust pipelines, on the C probe points plus random inputs.
extern crate lcms_diff;

use core::ffi::c_void;
use core::ptr::null_mut;
use lcms_core::context::Context;
use lcms_core::format::{TYPE_CMYK_16, TYPE_RGB_16};
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::opt::optimize_pipeline;
use lcms_core::sig::{flags_gridpoints, FLAGS_FORCE_CLUT, INTENT_RELATIVE_COLORIMETRIC};
use proptest::prelude::*;

type CPipe = *mut c_void;
type CStage = *mut c_void;

extern "C" {
    fn cmsPipelineAlloc(ctx: *mut c_void, i: u32, o: u32) -> CPipe;
    fn cmsPipelineFree(p: CPipe);
    fn cmsPipelineInsertStage(p: CPipe, loc: u32, s: CStage) -> i32;
    fn cmsPipelineEval16(i: *const u16, o: *mut u16, p: CPipe);
    fn cmsStageAllocCLut16bit(ctx: *mut c_void, n: u32, i: u32, o: u32, t: *const u16) -> CStage;
    fn cmsStageAllocCLut16bitGranular(ctx: *mut c_void, pts: *const u32, i: u32, o: u32, t: *const u16) -> CStage;
    fn cmsStageSampleCLut16bit(
        s: CStage,
        f: unsafe extern "C" fn(*const u16, *mut u16, *mut c_void) -> i32,
        cargo: *mut c_void,
        flags: u32,
    ) -> i32;
    fn ref_OptimizePipeline(lut: *mut CPipe, intent: u32, i: *mut u32, o: *mut u32, flags: *mut u32) -> i32;
}

const BEGIN: u32 = 0; // cmsAT_BEGIN

fn fn8d(a: &[u16; 8], m: u32) -> [u16; 3] {
    let s = |w: [u32; 8]| -> u32 { a.iter().zip(w).map(|(&x, w)| x as u32 * w).sum() };
    [
        (s([1; 8]) / m) as u16,
        (s([1, 3, 3, 1, 1, 1, 1, 1]) / (m + 4)) as u16,
        (s([3, 2, 3, 1, 1, 1, 1, 1]) / (m + 5)) as u16,
    ]
}

fn sampler(n: usize, i: &[u16], o: &mut [u16]) {
    let mut a = [0u16; 8];
    a[..n].copy_from_slice(&i[..n]);
    o[..3].copy_from_slice(&fn8d(&a, n as u32));
}

macro_rules! c_sampler {
    ($name:ident, $n:expr) => {
        unsafe extern "C" fn $name(i: *const u16, o: *mut u16, _c: *mut c_void) -> i32 {
            // SAFETY: C passes $n inputs and 3 outputs.
            unsafe { sampler($n, core::slice::from_raw_parts(i, $n), core::slice::from_raw_parts_mut(o, 3)) };
            1
        }
    };
}
c_sampler!(s3, 3);
c_sampler!(s4, 4);
c_sampler!(s5, 5);
c_sampler!(s6, 6);
c_sampler!(s7, 7);
c_sampler!(s8, 8);

fn c_sampler_for(n: usize) -> unsafe extern "C" fn(*const u16, *mut u16, *mut c_void) -> i32 {
    match n {
        3 => s3,
        4 => s4,
        5 => s5,
        6 => s6,
        7 => s7,
        _ => s8,
    }
}

fn c_build(dims: &[u32], uniform: bool) -> CPipe {
    let n = dims.len();
    unsafe {
        let lut = cmsPipelineAlloc(null_mut(), n as u32, 3);
        let mpe = if uniform {
            cmsStageAllocCLut16bit(null_mut(), dims[0], n as u32, 3, core::ptr::null())
        } else {
            cmsStageAllocCLut16bitGranular(null_mut(), dims.as_ptr(), n as u32, 3, core::ptr::null())
        };
        assert!(!mpe.is_null());
        assert_eq!(cmsStageSampleCLut16bit(mpe, c_sampler_for(n), null_mut(), 0), 1);
        assert_eq!(cmsPipelineInsertStage(lut, BEGIN, mpe), 1);
        lut
    }
}

fn r_build(ctx: &Context, dims: &[u32], uniform: bool) -> Pipeline {
    let n = dims.len();
    let mut lut = Pipeline::new(n as u32, 3).unwrap();
    let mut mpe = if uniform {
        Stage::alloc_clut_16bit(ctx, dims[0], n as u32, 3, None)
    } else {
        Stage::alloc_clut_16bit_granular(ctx, dims, n as u32, 3, None)
    }
    .unwrap();
    assert!(mpe.sample_clut_16bit(&mut |i, o| {
        sampler(n, i, o);
        true
    }, 0));
    lut.insert_stage(StageLoc::Begin, mpe).unwrap();
    lut
}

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

fn compare(r: &Pipeline, c: CPipe, input: &[u16], what: &str) {
    let mut ro = [0u16; 3];
    r.eval16(input, &mut ro);
    let mut co = [0u16; 3];
    unsafe { cmsPipelineEval16(input.as_ptr(), co.as_mut_ptr(), c) };
    assert_eq!(ro, co, "{what} in={input:04x?}");
}

fn run(dims: &[u32], uniform: bool) {
    let ctx = Context::new();
    let r = r_build(&ctx, dims, uniform);
    let c = c_build(dims, uniform);
    for p in PROBES.iter() {
        compare(&r, c, &p[..dims.len()], "probe");
    }
    // Neighbourhood of the nodes and a deterministic pseudo-random sweep.
    let mut x = 0x1234_5678u32;
    for _ in 0..20000 {
        let mut inp = [0u16; 8];
        for v in inp.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *v = (x >> 8) as u16;
        }
        compare(&r, c, &inp[..dims.len()], "random");
    }
    unsafe { cmsPipelineFree(c) };
}

#[test]
fn interp3d() {
    run(&[9, 9, 9], true);
}
#[test]
fn interp3d_granular() {
    run(&[7, 8, 9], false);
}
#[test]
fn interp4d() {
    run(&[9, 9, 9, 9], true);
}
#[test]
fn interp4d_granular() {
    run(&[9, 8, 7, 6], false);
}
#[test]
fn interp5d_granular() {
    run(&[3, 2, 2, 2, 2], false);
}
#[test]
fn interp6d_granular() {
    run(&[4, 3, 3, 2, 2, 2], false);
}
#[test]
fn interp7d_granular() {
    run(&[4, 3, 3, 2, 2, 2, 2], false);
}
#[test]
fn interp8d_granular() {
    run(&[4, 3, 3, 2, 2, 2, 2, 2], false);
}

#[test]
fn interp4d_resampled() {
    let ctx = Context::new();
    let mut r = r_build(&ctx, &[9, 9, 9, 9], true);
    let mut c = c_build(&[9, 9, 9, 9], true);
    let (mut ri, mut ro, mut rf) = (TYPE_CMYK_16, TYPE_RGB_16, FLAGS_FORCE_CLUT | flags_gridpoints(9));
    let (mut ci, mut co, mut cf) = (ri.0, ro.0, rf);
    let rr = optimize_pipeline(&ctx, &mut r, INTENT_RELATIVE_COLORIMETRIC, &mut ri, &mut ro, &mut rf);
    let cr = unsafe { ref_OptimizePipeline(&mut c, INTENT_RELATIVE_COLORIMETRIC, &mut ci, &mut co, &mut cf) };
    assert!(rr);
    assert_eq!(cr, 1);
    assert_eq!((ri.0, ro.0, rf), (ci, co, cf));
    for p in PROBES.iter() {
        compare(&r, c, &p[..4], "resampled probe");
    }
    let mut x = 0x9e37_79b9u32;
    for _ in 0..20000 {
        let mut inp = [0u16; 4];
        for v in inp.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *v = (x >> 8) as u16;
        }
        compare(&r, c, &inp, "resampled random");
    }
    unsafe { cmsPipelineFree(c) };
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]
    #[test]
    fn interp5d_random(a in prop::array::uniform5(any::<u16>())) {
        let ctx = Context::new();
        let r = r_build(&ctx, &[3, 2, 2, 2, 2], false);
        let c = c_build(&[3, 2, 2, 2, 2], false);
        compare(&r, c, &a, "prop5");
        unsafe { cmsPipelineFree(c) };
    }
}
