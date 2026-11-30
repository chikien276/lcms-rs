//! Differential replay of testbed `CheckReverseInterpolation3x3/4x3` against the C reference (bit-exact).
extern crate lcms_diff;

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use lcms_core::context::Context;
use lcms_core::lut::{Pipeline, Stage, StageLoc};

extern "C" {
    fn cmsPipelineAlloc(ctx: *mut c_void, i: u32, o: u32) -> *mut c_void;
    fn cmsPipelineFree(p: *mut c_void);
    fn cmsPipelineInsertStage(p: *mut c_void, loc: u32, s: *mut c_void) -> i32;
    fn cmsPipelineEvalReverseFloat(t: *const f32, r: *mut f32, h: *const f32, p: *mut c_void) -> i32;
    fn cmsPipelineEvalFloat(i: *const f32, o: *mut f32, p: *mut c_void);
    fn cmsStageAllocCLut16bit(ctx: *mut c_void, g: u32, i: u32, o: u32, t: *const u16) -> *mut c_void;
}

#[rustfmt::skip]
const T3: [u16; 24] = [
    0,0,0, 0,0,0xffff, 0,0xffff,0, 0,0xffff,0xffff,
    0xffff,0,0, 0xffff,0,0xffff, 0xffff,0xffff,0, 0xffff,0xffff,0xffff,
];

fn t4() -> Vec<u16> {
    let mut v = Vec::new();
    for c in 0..8u32 {
        let px = [(c >> 2) & 1, (c >> 1) & 1, c & 1].map(|b| if b == 1 { 0xffffu16 } else { 0 });
        v.extend_from_slice(&px);
        v.extend_from_slice(&px);
    }
    v
}

fn build(n_in: u32, t: &[u16]) -> (Pipeline, *mut c_void) {
    let ctx = Context::new();
    let mut r = Pipeline::new(n_in, 3).unwrap();
    r.insert_stage(StageLoc::Begin, Stage::alloc_clut_16bit(&ctx, 2, n_in, 3, Some(t)).unwrap()).unwrap();
    let c = unsafe {
        let p = cmsPipelineAlloc(null_mut(), n_in, 3);
        assert!(cmsPipelineInsertStage(p, 0, cmsStageAllocCLut16bit(null_mut(), 2, n_in, 3, t.as_ptr())) != 0);
        p
    };
    (r, c)
}

fn rev(r: &Pipeline, c: *mut c_void, target: &[f32; 4], hint: Option<&[f32; 4]>, rr: &mut [f32; 4], rc: &mut [f32; 4]) {
    let okr = r.eval_reverse_f32(target, rr, hint.map(|h| &h[..]));
    let okc = unsafe {
        cmsPipelineEvalReverseFloat(target.as_ptr(), rc.as_mut_ptr(), hint.map_or(null(), |h| h.as_ptr()), c)
    } != 0;
    assert_eq!(okr, okc);
    let b = |v: &[f32; 4]| v.map(f32::to_bits);
    assert_eq!(b(rr), b(rc), "target {target:?} hint {hint:?}");
}

#[test]
fn replay_3x3() {
    let (r, c) = build(3, &T3);
    let (mut rr, mut rc) = ([0.0f32; 4], [0.0f32; 4]);
    rev(&r, c, &[0.0; 4], None, &mut rr, &mut rc);
    let mut hint = [0.0f32; 4];
    for i in 0..=100 {
        let t = [i as f32 / 100.0f32, 0.0, 0.0, 0.0];
        rev(&r, c, &t, Some(&hint), &mut rr, &mut rc);
        hint = rr;
    }
    unsafe { cmsPipelineFree(c) };
}

#[test]
fn replay_4x3() {
    let t = t4();
    let (r, c) = build(4, &t);
    let (mut rr, mut rc) = ([0.0f32; 4], [0.0f32; 4]);
    for i in 0..=100 {
        let t0 = i as f32 / 100.0f32;
        let tg = [t0, t0, 0.0, 12.0];
        let (mut o1, mut o2) = ([0.0f32; 3], [0.0f32; 3]);
        r.eval_f32(&tg, &mut o1);
        unsafe { cmsPipelineEvalFloat(tg.as_ptr(), o2.as_mut_ptr(), c) };
        assert_eq!(o1.map(f32::to_bits), o2.map(f32::to_bits));
    }
    let mut hint = [0.1f32, 0.1, 0.1, 0.0];
    rev(&r, c, &[0.0; 4], Some(&hint), &mut rr, &mut rc);
    assert_eq!(rr, [0.0; 4]);
    for i in 0..=100 {
        let tg = [i as f32 / 100.0f32, 0.0, 0.0, 0.0];
        rev(&r, c, &tg, Some(&hint), &mut rr, &mut rc);
        hint = rr;
    }
    unsafe { cmsPipelineFree(c) };
}
