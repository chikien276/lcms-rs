//! Differential tests for lut-stage-eval-pcs against src/cmslut.c: curve-set and matrix evaluators,
//! Lab/XYZ PCS stages, V2/V4 conversions, float normalizers and the Lab prelin stage.
//! C evaluators are static, so `ref_EvalStage` (shim_lut.c) calls the stage's `EvalPtr`.
extern crate lcms_diff;

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::eval::{evaluate_curves, evaluate_lab2xyz, evaluate_matrix, evaluate_xyz2lab};
use lcms_core::lut::{Stage, StageData};
use proptest::prelude::*;

type CStage = *mut c_void;

#[repr(C)]
struct CMatrixData {
    double: *mut f64,
    offset: *mut f64,
}

extern "C" {
    fn _cmsStageAllocLab2XYZ(ctx: *mut c_void) -> CStage;
    fn _cmsStageAllocXYZ2Lab(ctx: *mut c_void) -> CStage;
    fn _cmsStageAllocLabV2ToV4curves(ctx: *mut c_void) -> CStage;
    fn _cmsStageAllocLabV2ToV4(ctx: *mut c_void) -> CStage;
    fn _cmsStageAllocLabV4ToV2(ctx: *mut c_void) -> CStage;
    fn _cmsStageNormalizeFromLabFloat(ctx: *mut c_void) -> CStage;
    fn _cmsStageNormalizeFromXyzFloat(ctx: *mut c_void) -> CStage;
    fn _cmsStageNormalizeToLabFloat(ctx: *mut c_void) -> CStage;
    fn _cmsStageNormalizeToXyzFloat(ctx: *mut c_void) -> CStage;
    fn _cmsStageAllocLabPrelin(ctx: *mut c_void) -> CStage;
    fn cmsStageAllocMatrix(ctx: *mut c_void, rows: u32, cols: u32, m: *const f64, off: *const f64) -> CStage;
    fn cmsStageAllocToneCurves(ctx: *mut c_void, n: u32, curves: *const *mut c_void) -> CStage;
    fn cmsBuildGamma(ctx: *mut c_void, g: f64) -> *mut c_void;
    fn cmsBuildTabulatedToneCurve16(ctx: *mut c_void, n: u32, v: *const u16) -> *mut c_void;
    fn cmsBuildParametricToneCurve(ctx: *mut c_void, ty: i32, p: *const f64) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsStageFree(s: CStage);
    fn cmsStageType(s: CStage) -> u32;
    fn cmsStageInputChannels(s: CStage) -> u32;
    fn cmsStageOutputChannels(s: CStage) -> u32;
    fn cmsStageData(s: CStage) -> *mut c_void;
    fn ref_EvalStage(s: CStage, i: *const f32, o: *mut f32);
}

struct CS(CStage);
impl Drop for CS {
    fn drop(&mut self) {
        // SAFETY: stage was returned by a C allocator and is freed exactly once.
        unsafe { cmsStageFree(self.0) }
    }
}

fn c_eval(s: &CS, input: &[f32], n_out: usize) -> Vec<f32> {
    let mut buf = [0.0f32; 128];
    let mut inb = [0.0f32; 128];
    inb[..input.len()].copy_from_slice(input);
    // SAFETY: both buffers hold 128 floats, the C evaluators touch at most the stage channel counts.
    unsafe { ref_EvalStage(s.0, inb.as_ptr(), buf.as_mut_ptr()) };
    buf[..n_out].to_vec()
}

fn meta(r: &Stage, c: &CS) {
    // SAFETY: `c.0` is a live stage.
    unsafe {
        assert_eq!(cmsStageType(c.0), r.stage_type().0);
        assert_eq!(cmsStageInputChannels(c.0), r.input_channels());
        assert_eq!(cmsStageOutputChannels(c.0), r.output_channels());
    }
}

/// Dispatch to the Rust evaluator that matches the stage payload.
fn r_eval(s: &Stage, input: &[f32]) -> Vec<f32> {
    let mut out = vec![0.0f32; s.output_channels() as usize];
    match s.data() {
        StageData::Curves(_) => evaluate_curves(input, &mut out, s),
        StageData::Matrix { .. } => evaluate_matrix(input, &mut out, s),
        StageData::Lab2Xyz => evaluate_lab2xyz(input, &mut out, s),
        StageData::Xyz2Lab => evaluate_xyz2lab(input, &mut out, s),
        _ => unreachable!(),
    }
    out
}

fn edge_inputs() -> Vec<[f32; 3]> {
    let vals = [
        0.0f32,
        -0.0,
        1.0,
        0.5,
        1e-7,
        0.999_999,
        1.5,
        -0.25,
        128.0 / 255.0,
        0.0088,
        0.0089,
        100.0,
        127.0,
        -128.0,
    ];
    let mut v = Vec::new();
    for &a in &vals {
        for &b in &vals {
            for &c in &vals {
                v.push([a, b, c]);
            }
        }
    }
    v
}

fn check_fixed(r: Stage, c: CStage) {
    let c = CS(c);
    meta(&r, &c);
    for inp in edge_inputs() {
        let a = r_eval(&r, &inp);
        let b = c_eval(&c, &inp, 3);
        lcms_diff::assert_bits_eq!(a, b);
    }
    // Dense sweep of the unit cube diagonal-ish
    for i in 0..=4096u32 {
        let t = i as f32 / 4096.0;
        let inp = [t, 1.0 - t, (t * 7.0).fract()];
        let a = r_eval(&r, &inp);
        let b = c_eval(&c, &inp, 3);
        lcms_diff::assert_bits_eq!(a, b);
    }
}

#[test]
fn lab2xyz_stage() {
    // SAFETY: NULL context is the default context.
    check_fixed(Stage::alloc_lab2xyz(), unsafe { _cmsStageAllocLab2XYZ(null_mut()) });
}
#[test]
fn xyz2lab_stage() {
    check_fixed(Stage::alloc_xyz2lab(), unsafe { _cmsStageAllocXYZ2Lab(null_mut()) });
}
#[test]
fn v2_to_v4_curves_stage() {
    let ctx = Context::new();
    check_fixed(Stage::alloc_lab_v2_to_v4_curves(&ctx).unwrap(), unsafe {
        _cmsStageAllocLabV2ToV4curves(null_mut())
    });
}
#[test]
fn v2_to_v4_matrix_stage() {
    check_fixed(Stage::alloc_lab_v2_to_v4().unwrap(), unsafe { _cmsStageAllocLabV2ToV4(null_mut()) });
}
#[test]
fn v4_to_v2_matrix_stage() {
    check_fixed(Stage::alloc_lab_v4_to_v2().unwrap(), unsafe { _cmsStageAllocLabV4ToV2(null_mut()) });
}
#[test]
fn normalizers() {
    check_fixed(Stage::normalize_from_lab_float().unwrap(), unsafe {
        _cmsStageNormalizeFromLabFloat(null_mut())
    });
    check_fixed(Stage::normalize_from_xyz_float().unwrap(), unsafe {
        _cmsStageNormalizeFromXyzFloat(null_mut())
    });
    check_fixed(Stage::normalize_to_lab_float().unwrap(), unsafe {
        _cmsStageNormalizeToLabFloat(null_mut())
    });
    check_fixed(Stage::normalize_to_xyz_float().unwrap(), unsafe {
        _cmsStageNormalizeToXyzFloat(null_mut())
    });
}
#[test]
fn lab_prelin_stage() {
    let ctx = Context::new();
    check_fixed(Stage::alloc_lab_prelin(&ctx).unwrap(), unsafe { _cmsStageAllocLabPrelin(null_mut()) });
}

#[test]
fn matrix_payload_of_normalizers_matches_c() {
    let r = Stage::normalize_from_lab_float().unwrap();
    let c = CS(unsafe { _cmsStageNormalizeFromLabFloat(null_mut()) });
    let d = unsafe { cmsStageData(c.0) as *const CMatrixData };
    if let StageData::Matrix { coeffs, offset } = r.data() {
        for (i, w) in coeffs.iter().enumerate() {
            assert_eq!(unsafe { *(*d).double.add(i) }.to_bits(), w.to_bits());
        }
        for (i, w) in offset.as_ref().unwrap().iter().enumerate() {
            assert_eq!(unsafe { *(*d).offset.add(i) }.to_bits(), w.to_bits());
        }
    } else {
        panic!()
    }
}

fn finite_f32() -> impl Strategy<Value = f32> {
    prop_oneof![-2.0f32..2.0, -200.0f32..200.0, Just(0.0f32), Just(-0.0f32), Just(1.0f32)]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn lab_xyz_random(a in finite_f32(), b in finite_f32(), c in finite_f32()) {
        let inp = [a, b, c];
        for (r, cs) in [
            (Stage::alloc_lab2xyz(), unsafe { _cmsStageAllocLab2XYZ(null_mut()) }),
            (Stage::alloc_xyz2lab(), unsafe { _cmsStageAllocXYZ2Lab(null_mut()) }),
        ] {
            let cs = CS(cs);
            let x = r_eval(&r, &inp);
            let y = c_eval(&cs, &inp, 3);
            for k in 0..3 {
                // NaN payloads of C/Rust may differ only if both are NaN
                prop_assert!(x[k].to_bits() == y[k].to_bits() || (x[k].is_nan() && y[k].is_nan()), "{} {:?} {:?}", k, x, y);
            }
        }
    }

    #[test]
    fn matrix_random(rows in 1u32..5, cols in 1u32..5, seed in prop::collection::vec(-4.0f64..4.0, 16),
                     off in prop::collection::vec(-4.0f64..4.0, 4), use_off in any::<bool>(),
                     inp in prop::collection::vec(finite_f32(), 4)) {
        let m = &seed[..(rows * cols) as usize];
        let o = &off[..rows as usize];
        let r = Stage::alloc_matrix(rows, cols, m, if use_off { Some(o) } else { None }).unwrap();
        let c = CS(unsafe { cmsStageAllocMatrix(null_mut(), rows, cols, m.as_ptr(), if use_off { o.as_ptr() } else { null() }) });
        let a = r_eval(&r, &inp[..cols as usize]);
        let b = c_eval(&c, &inp[..cols as usize], rows as usize);
        prop_assert_eq!(a.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), b.iter().map(|v| v.to_bits()).collect::<Vec<_>>());
    }

    #[test]
    fn curves_random(g in 0.3f64..4.0, tab in prop::collection::vec(any::<u16>(), 2..40), p in 0.5f64..3.0,
                     inp in prop::collection::vec(-0.2f32..1.2, 3)) {
        let ctx = Context::new();
        let rc = [
            ToneCurve::build_gamma(&ctx, g).unwrap(),
            ToneCurve::build_tabulated16(&ctx, &tab).unwrap(),
            ToneCurve::build_parametric(&ctx, 108, &[p]).unwrap(),
        ];
        let r = Stage::alloc_tone_curves(&ctx, 3, Some(&rc)).unwrap();
        // SAFETY: curves are freed after the C stage duplicated them.
        let c = unsafe {
            let cc = [cmsBuildGamma(null_mut(), g), cmsBuildTabulatedToneCurve16(null_mut(), tab.len() as u32, tab.as_ptr()),
                      cmsBuildParametricToneCurve(null_mut(), 108, &p)];
            let s = cmsStageAllocToneCurves(null_mut(), 3, cc.as_ptr());
            for x in cc { cmsFreeToneCurve(x); }
            CS(s)
        };
        let a = r_eval(&r, &inp);
        let b = c_eval(&c, &inp, 3);
        prop_assert_eq!(a.iter().map(|v| v.to_bits()).collect::<Vec<_>>(), b.iter().map(|v| v.to_bits()).collect::<Vec<_>>());
    }
}
