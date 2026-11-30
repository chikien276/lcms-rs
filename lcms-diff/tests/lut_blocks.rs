//! Differential tests for test-lut-blocks against src/cmslut.c. The identity pipelines of testcms2.c
//! (`Check1StageLUT`..`Check3Stage16LUT`, `CheckLUTcreation`) are built with the public C API and the Rust
//! API, then evaluated over the same sweeps (`CheckFloatLUT`, `Check16LUT`) and random inputs, bit for bit.
extern crate lcms_diff;

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

type CStage = *mut c_void;
type CPipe = *mut c_void;

extern "C" {
    fn cmsPipelineAlloc(ctx: *mut c_void, i: u32, o: u32) -> CPipe;
    fn cmsPipelineFree(p: CPipe);
    fn cmsPipelineDup(p: CPipe) -> CPipe;
    fn cmsPipelineInsertStage(p: CPipe, loc: u32, s: CStage) -> i32;
    fn cmsPipelineEval16(i: *const u16, o: *mut u16, p: CPipe);
    fn cmsPipelineEvalFloat(i: *const f32, o: *mut f32, p: CPipe);
    fn cmsPipelineInputChannels(p: CPipe) -> u32;
    fn cmsPipelineOutputChannels(p: CPipe) -> u32;
    fn cmsPipelineStageCount(p: CPipe) -> u32;
    fn cmsStageAllocMatrix(ctx: *mut c_void, r: u32, c: u32, m: *const f64, off: *const f64) -> CStage;
    fn cmsStageAllocCLutFloat(ctx: *mut c_void, g: u32, i: u32, o: u32, t: *const f32) -> CStage;
    fn cmsStageAllocCLut16bit(ctx: *mut c_void, g: u32, i: u32, o: u32, t: *const u16) -> CStage;
    fn cmsStageAllocToneCurves(ctx: *mut c_void, n: u32, c: *const *mut c_void) -> CStage;
    fn cmsBuildGamma(ctx: *mut c_void, g: f64) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
}

/// C: `AddIdentityMatrix` array (the 4th row is ignored because the C call passes `NULL` as offset).
const IDENTITY: [f64; 12] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0];

/// C: `AddIdentityCLUTfloat` table.
#[rustfmt::skip]
const CLUT_F32: [f32; 24] = [
    0.0, 0.0, 0.0,   0.0, 0.0, 1.0,
    0.0, 1.0, 0.0,   0.0, 1.0, 1.0,
    1.0, 0.0, 0.0,   1.0, 0.0, 1.0,
    1.0, 1.0, 0.0,   1.0, 1.0, 1.0,
];

/// C: `AddIdentityCLUT16` table.
#[rustfmt::skip]
const CLUT_16: [u16; 24] = [
    0, 0, 0,             0, 0, 0xffff,
    0, 0xffff, 0,        0, 0xffff, 0xffff,
    0xffff, 0, 0,        0xffff, 0, 0xffff,
    0xffff, 0xffff, 0,   0xffff, 0xffff, 0xffff,
];

#[derive(Clone, Copy, Debug)]
enum Kind {
    Matrix,
    ClutF,
    Clut16,
    Gamma,
}
use Kind::*;

/// The five pipeline layouts of testcms2.c: Check1StageLUT, Check2StageLUT, Check2Stage16LUT,
/// Check3StageLUT and Check3Stage16LUT. Check4StageLUT belongs to test-pipeline-chains.
const LAYOUTS: [(&str, &[Kind]); 5] = [
    ("1 stage", &[Matrix]),
    ("2 stage float", &[Matrix, ClutF]),
    ("2 stage 16", &[Matrix, Clut16]),
    ("3 stage float", &[Matrix, ClutF, Gamma]),
    ("3 stage 16", &[Matrix, Clut16, Gamma]),
];

/// Builds a layout with the Rust API, as the C `Check*LUT` functions do.
fn rust_pipe(ctx: &Context, kinds: &[Kind]) -> Pipeline {
    let mut p = Pipeline::new(3, 3).unwrap();
    for k in kinds {
        let s = match k {
            Matrix => Stage::alloc_matrix(3, 3, &IDENTITY, None).unwrap(),
            ClutF => Stage::alloc_clut_float(ctx, 2, 3, 3, Some(&CLUT_F32)).unwrap(),
            Clut16 => Stage::alloc_clut_16bit(ctx, 2, 3, 3, Some(&CLUT_16)).unwrap(),
            Gamma => {
                let g = ToneCurve::build_gamma(ctx, 1.0).unwrap();
                let curves = [g.clone(), g.clone(), g];
                Stage::alloc_tone_curves(ctx, 3, Some(&curves)).unwrap()
            }
        };
        p.insert_stage(StageLoc::End, s).unwrap();
    }
    p
}

/// Owned C pipeline, freed on drop.
struct CPipeGuard(CPipe);
impl Drop for CPipeGuard {
    fn drop(&mut self) {
        unsafe { cmsPipelineFree(self.0) }
    }
}

/// Builds the same layout with the C API (`cmsPipelineInsertStage(cmsAT_END)`).
fn c_pipe(kinds: &[Kind]) -> CPipeGuard {
    unsafe {
        let p = cmsPipelineAlloc(null_mut(), 3, 3);
        assert!(!p.is_null());
        for k in kinds {
            let s = match k {
                Matrix => cmsStageAllocMatrix(null_mut(), 3, 3, IDENTITY.as_ptr(), null()),
                ClutF => cmsStageAllocCLutFloat(null_mut(), 2, 3, 3, CLUT_F32.as_ptr()),
                Clut16 => cmsStageAllocCLut16bit(null_mut(), 2, 3, 3, CLUT_16.as_ptr()),
                Gamma => {
                    let g = cmsBuildGamma(null_mut(), 1.0);
                    let curves = [g, g, g];
                    let s = cmsStageAllocToneCurves(null_mut(), 3, curves.as_ptr());
                    cmsFreeToneCurve(g);
                    s
                }
            };
            assert!(!s.is_null());
            assert!(cmsPipelineInsertStage(p, 1, s) != 0);
        }
        CPipeGuard(p)
    }
}

fn c_eval16(p: &CPipeGuard, i: &[u16; 3]) -> [u16; 3] {
    let mut o = [0u16; 3];
    unsafe { cmsPipelineEval16(i.as_ptr(), o.as_mut_ptr(), p.0) };
    o
}

fn c_eval_f32(p: &CPipeGuard, i: &[f32; 3]) -> [f32; 3] {
    let mut o = [0f32; 3];
    unsafe { cmsPipelineEvalFloat(i.as_ptr(), o.as_mut_ptr(), p.0) };
    o
}

#[test]
fn lut_creation_and_dup_match_c() {
    let r = Pipeline::new(1, 1).unwrap();
    let rd = r.dup().unwrap();
    let c = CPipeGuard(unsafe { cmsPipelineAlloc(null_mut(), 1, 1) });
    let cd = CPipeGuard(unsafe { cmsPipelineDup(c.0) });
    assert_eq!(r.stage_count(), unsafe { cmsPipelineStageCount(c.0) });
    assert_eq!(rd.stage_count(), unsafe { cmsPipelineStageCount(cd.0) });
    assert_eq!((r.stage_count(), rd.stage_count()), (0, 0));
}

#[test]
fn stage_counts_and_channels_match_c() {
    let ctx = Context::new();
    for (name, kinds) in LAYOUTS {
        let r = rust_pipe(&ctx, kinds);
        let c = c_pipe(kinds);
        unsafe {
            assert_eq!(r.input_channels(), cmsPipelineInputChannels(c.0), "{name}");
            assert_eq!(r.output_channels(), cmsPipelineOutputChannels(c.0), "{name}");
            assert_eq!(r.stage_count(), cmsPipelineStageCount(c.0), "{name}");
        }
        assert_eq!(r.stage_count() as usize, kinds.len(), "{name}");
    }
}

/// `CheckFloatLUT` over all 65535 inputs of both sides, bit for bit, and the identity count of each.
#[test]
fn float_diagonal_exhaustive_matches_c() {
    let ctx = Context::new();
    for (name, kinds) in LAYOUTS {
        let r = rust_pipe(&ctx, kinds);
        let c = c_pipe(kinds);
        let mut rs = Vec::with_capacity(65536 * 3);
        let mut cs = Vec::with_capacity(65536 * 3);
        let (mut rbad, mut cbad) = (0u32, 0u32);
        for j in 0..65536u32 {
            // C: (cmsFloat32Number) j / 65535.0F, the same for all three channels.
            let v = (j as f32) / 65535.0f32;
            let inp = [v; 3];
            let mut ro = [0f32; 3];
            r.eval_f32(&inp, &mut ro);
            let co = c_eval_f32(&c, &inp);
            for k in 0..3 {
                if lcms_core::math::floor((ro[k] as f64) * 65535.0 + 0.5) as i64 != j as i64 {
                    rbad += 1;
                }
                if lcms_core::math::floor((co[k] as f64) * 65535.0 + 0.5) as i64 != j as i64 {
                    cbad += 1;
                }
            }
            rs.extend_from_slice(&ro);
            cs.extend_from_slice(&co);
        }
        assert_bits_eq!(rs, cs);
        assert_eq!(rbad, cbad, "{name}: identity sweep counts differ");
        assert_eq!(cbad, 0, "{name}: C reference fails its own CheckFloatLUT sweep");
    }
}

/// `Check16LUT` over the whole u16 diagonal (C stops at 65534, this covers 65535 too).
#[test]
fn diagonal16_exhaustive_matches_c() {
    let ctx = Context::new();
    for (name, kinds) in LAYOUTS {
        let r = rust_pipe(&ctx, kinds);
        let c = c_pipe(kinds);
        let mut rs = Vec::with_capacity(65536 * 3);
        let mut cs = Vec::with_capacity(65536 * 3);
        for j in 0..=65535u32 {
            let inp = [j as u16; 3];
            let mut ro = [0u16; 3];
            r.eval16(&inp, &mut ro);
            rs.extend_from_slice(&ro);
            cs.extend_from_slice(&c_eval16(&c, &inp));
        }
        assert_bits_eq!(rs, cs);
        assert!(
            rs.chunks(3).enumerate().all(|(j, o)| o.iter().all(|&v| v as usize == j)),
            "{name}: identity 16-bit sweep failed"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(5000))]

    /// Random 16-bit and float inputs (including slightly out of range floats) through each layout.
    #[test]
    fn random_inputs_match_c(
        layout in 0usize..LAYOUTS.len(),
        i16s in prop::array::uniform3(any::<u16>()),
        f32s in prop::array::uniform3(-0.25f32..1.25f32),
    ) {
        let ctx = Context::new();
        let (_, kinds) = LAYOUTS[layout];
        let r = rust_pipe(&ctx, kinds);
        let c = c_pipe(kinds);

        let mut ro = [0u16; 3];
        r.eval16(&i16s, &mut ro);
        let co = c_eval16(&c, &i16s);
        prop_assert_eq!(ro, co);

        let mut rf = [0f32; 3];
        r.eval_f32(&f32s, &mut rf);
        let cf = c_eval_f32(&c, &f32s);
        let (rb, cb): (Vec<u32>, Vec<u32>) =
            (rf.iter().map(|x| x.to_bits()).collect(), cf.iter().map(|x| x.to_bits()).collect());
        prop_assert_eq!(rb, cb);
    }
}
