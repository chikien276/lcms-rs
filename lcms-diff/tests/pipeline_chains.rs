//! Differential tests for the test-pipeline-chains unit: the pipeline chains of testcms2.c
//! (`Check4StageLUT`..`Check6Stage16LUT`, `CheckLab2LabLUT`, `CheckXYZ2XYZLUT`, `CheckLab2LabMatLUT`,
//! `CheckNamedColorLUT`) built with the C API and the Rust API, evaluated over the same sweeps and random
//! inputs, bit for bit against `src/cmslut.c` and `src/cmsnamed.c`.
extern crate lcms_diff;

use core::ffi::{c_char, c_void};
use core::ptr::{null, null_mut};
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::named::NamedColorList;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

type CStage = *mut c_void;
type CPipe = *mut c_void;
type CNamed = *mut c_void;

extern "C" {
    fn cmsPipelineAlloc(ctx: *mut c_void, i: u32, o: u32) -> CPipe;
    fn cmsPipelineFree(p: CPipe);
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
    fn _cmsStageAllocLab2XYZ(ctx: *mut c_void) -> CStage;
    fn _cmsStageAllocXYZ2Lab(ctx: *mut c_void) -> CStage;
    fn cmsAllocNamedColorList(
        ctx: *mut c_void,
        n: u32,
        cc: u32,
        prefix: *const c_char,
        suffix: *const c_char,
    ) -> CNamed;
    fn cmsAppendNamedColor(v: CNamed, name: *const c_char, pcs: *const u16, colorant: *const u16) -> i32;
    fn cmsFreeNamedColorList(v: CNamed);
    fn _cmsStageAllocNamedColor(list: CNamed, use_pcs: i32) -> CStage;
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
    Lab2Xyz,
    Xyz2Lab,
}
use Kind::*;

/// The nine chains of the testcms2.c pipeline-chain checks, in C order.
const LAYOUTS: [(&str, &[Kind]); 9] = [
    ("4 stage float", &[Matrix, ClutF, Gamma, Matrix]),
    ("4 stage 16", &[Matrix, Clut16, Gamma, Matrix]),
    ("5 stage float", &[Matrix, ClutF, Gamma, Matrix, Gamma]),
    ("5 stage 16", &[Matrix, Clut16, Gamma, Matrix, Gamma]),
    ("6 stage float", &[Matrix, Gamma, ClutF, Gamma, Matrix, Gamma]),
    ("6 stage 16", &[Matrix, Gamma, Clut16, Gamma, Matrix, Gamma]),
    ("lab2lab", &[Lab2Xyz, Xyz2Lab]),
    ("xyz2xyz", &[Xyz2Lab, Lab2Xyz]),
    ("lab2lab matrix", &[Lab2Xyz, Matrix, Xyz2Lab]),
];

/// Builds a chain with the Rust API, as the C `Check*` functions do.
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
            Lab2Xyz => Stage::alloc_lab2xyz(),
            Xyz2Lab => Stage::alloc_xyz2lab(),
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

/// Builds a chain with the C API (`cmsPipelineInsertStage(cmsAT_END)`).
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
                Lab2Xyz => _cmsStageAllocLab2XYZ(null_mut()),
                Xyz2Lab => _cmsStageAllocXYZ2Lab(null_mut()),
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

/// Owned C named color list, freed on drop. The C stage keeps its own duplicate, so this can drop first.
struct CNamedGuard(CNamed);
impl Drop for CNamedGuard {
    fn drop(&mut self) {
        unsafe { cmsFreeNamedColorList(self.0) }
    }
}

/// Builds the same named color list on both sides. `colors` holds `(PCS, 16 colorants)` per entry.
fn build_named(cc: u32, colors: &[([u16; 3], [u16; 16])]) -> (NamedColorList, CNamedGuard) {
    let mut r = NamedColorList::alloc(colors.len() as u32, cc, b"pre", b"post").unwrap();
    let c = unsafe {
        cmsAllocNamedColorList(null_mut(), colors.len() as u32, cc, c"pre".as_ptr(), c"post".as_ptr())
    };
    assert!(!c.is_null());
    for (i, (pcs, col)) in colors.iter().enumerate() {
        let name = format!("#{i}");
        assert!(r.append(Some(name.as_bytes()), Some(pcs), Some(col)));
        let cname = std::ffi::CString::new(name).unwrap();
        assert_ne!(unsafe { cmsAppendNamedColor(c, cname.as_ptr(), pcs.as_ptr(), col.as_ptr()) }, 0);
    }
    (r, CNamedGuard(c))
}

/// C: the `CheckNamedColorLUT` list. Entry `i` has PCS and colorants `i`.
fn identity_colors() -> Vec<([u16; 3], [u16; 16])> {
    (0..256u16)
        .map(|i| {
            let mut col = [0u16; 16];
            col[..4].copy_from_slice(&[i, i, i, i]);
            ([i, i, i], col)
        })
        .collect()
}

/// Builds the one-stage named color chain with the Rust API (`cmsPipelineInsertStage` of the list copy).
fn rust_named_pipe(list: &NamedColorList, use_pcs: bool) -> Pipeline {
    let mut p = Pipeline::new(3, 3).unwrap();
    p.insert_stage(StageLoc::End, Stage::alloc_named_color(list, use_pcs)).unwrap();
    p
}

/// Builds the same one-stage named color chain with the C API, `cmsPipelineAlloc(3, 3)` and insert.
fn c_named_pipe(list: &CNamedGuard, use_pcs: bool) -> CPipeGuard {
    unsafe {
        let p = cmsPipelineAlloc(null_mut(), 3, 3);
        assert!(!p.is_null());
        let s = _cmsStageAllocNamedColor(list.0, use_pcs as i32);
        assert!(!s.is_null());
        assert!(cmsPipelineInsertStage(p, 1, s) != 0);
        CPipeGuard(p)
    }
}

#[test]
fn chain_creation_matches_c() {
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
        for j in 0..65535u32 {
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
        if kinds.iter().all(|k| !matches!(k, Lab2Xyz | Xyz2Lab)) {
            assert!(
                rs.chunks(3).enumerate().all(|(j, o)| o.iter().all(|&v| v as usize == j)),
                "{name}: identity 16-bit sweep failed"
            );
        }
    }
}

/// The named color chain of `CheckNamedColorLUT`, over all 256 indices and the 16-bit diagonal, exhaustive.
#[test]
fn named_color_identity_matches_c() {
    let colors = identity_colors();
    let (rl, cl) = build_named(3, &colors);
    for use_pcs in [false, true] {
        let r = rust_named_pipe(&rl, use_pcs);
        let c = c_named_pipe(&cl, use_pcs);
        let mut rs = Vec::new();
        let mut cs = Vec::new();
        for j in 0..=65535u32 {
            let inp = [j as u16, 0, 0];
            let mut ro = [0u16; 16];
            let mut co = [0u16; 16];
            r.eval16(&inp, &mut ro);
            unsafe { cmsPipelineEval16(inp.as_ptr(), co.as_mut_ptr(), c.0) };
            let n = unsafe { cmsPipelineOutputChannels(c.0) } as usize;
            assert_eq!(n, r.output_channels() as usize);
            rs.extend_from_slice(&ro[..n]);
            cs.extend_from_slice(&co[..n]);
        }
        assert_bits_eq!(rs, cs);
        // C: `CheckNamedColorLUT`. In-range indices come back as themselves on all three outputs.
        for j in 0..256usize {
            assert_eq!(&rs[j * 3..j * 3 + 3], &[j as u16; 3], "use_pcs={use_pcs} j={j}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(5000))]

    /// Random 16-bit and float inputs (including slightly out of range floats) through each chain.
    #[test]
    fn chains_random_inputs_match_c(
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

    /// Random named color lists (PCS and colorants, 1..=32 entries, 1..=8 colorants) with random indices,
    /// including out-of-range ones, through the 16-bit and float paths.
    #[test]
    fn named_color_random_matches_c(
        cc in 1u32..=8,
        entries in prop::collection::vec(
            (prop::array::uniform3(any::<u16>()), prop::array::uniform16(any::<u16>())),
            1..=32,
        ),
        use_pcs in any::<bool>(),
        idx16 in prop::collection::vec(any::<u16>(), 1..16),
        idxf in prop::collection::vec(-0.25f32..1.25f32, 1..16),
    ) {
        let (rl, cl) = build_named(cc, &entries);
        let r = rust_named_pipe(&rl, use_pcs);
        let c = c_named_pipe(&cl, use_pcs);
        let n_out = unsafe { cmsPipelineOutputChannels(c.0) } as usize;
        prop_assert_eq!(n_out, r.output_channels() as usize);

        for &x in &idx16 {
            let inp = [x, 0, 0];
            let mut ro = [0u16; 16];
            r.eval16(&inp, &mut ro);
            let mut co = [0u16; 16];
            unsafe { cmsPipelineEval16(inp.as_ptr(), co.as_mut_ptr(), c.0) };
            prop_assert_eq!(&ro[..n_out], &co[..n_out], "index {}", x);
        }
        for &x in &idxf {
            let inp = [x, 0.0, 0.0];
            let mut ro = [0f32; 16];
            r.eval_f32(&inp, &mut ro);
            let mut co = [0f32; 16];
            unsafe { cmsPipelineEvalFloat(inp.as_ptr(), co.as_mut_ptr(), c.0) };
            let rb: Vec<u32> = ro[..n_out].iter().map(|v| v.to_bits()).collect();
            let cb: Vec<u32> = co[..n_out].iter().map(|v| v.to_bits()).collect();
            prop_assert_eq!(rb, cb, "float input {}", x);
        }
    }
}
