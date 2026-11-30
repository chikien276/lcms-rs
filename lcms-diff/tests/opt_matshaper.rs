//! Differential tests for lcms_core::opt::matshaper (opt-matshaper) against `OptimizeMatrixShaper` in src/cmsopt.c,
//! reached through `ref_matshaper` in lcms-diff/c/shim_opt.c. Compared: return value, formats, flags, stage count and
//! the 16-bit evaluation of the optimized pipeline (bit exact).
extern crate lcms_diff;

use lcms_core::context::Context;
use lcms_core::format::{premul_sh, PixelFormat, TYPE_GRAY_8, TYPE_RGB_16, TYPE_RGB_8, TYPE_RGB_FLT, TYPE_BGR_8};
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::opt::matshaper::optimize_matrix_shaper;
use proptest::prelude::*;

extern "C" {
    fn ref_matshaper(
        g1: *const f64,
        g2: *const f64,
        nm: u32,
        mats: *const f64,
        offs: *const f64,
        has_off: u32,
        fmts_io: *mut u32,
        flags_io: *mut u32,
        nstages_out: *mut u32,
        count: u32,
        i: *const u16,
        o: *mut u16,
    ) -> i32;
}

struct Case {
    g1: [f64; 3],
    g2: [f64; 3],
    mats: Vec<[f64; 9]>,
    offs: Vec<[f64; 3]>,
    has_off: u32,
    fin: u32,
    fout: u32,
}

fn run(c: &Case, ins: &[u16]) {
    let count = ins.len() / 3;
    let nm = c.mats.len();
    let mats: Vec<f64> = c.mats.iter().flatten().copied().collect();
    let mut offs: Vec<f64> = c.offs.iter().flatten().copied().collect();
    offs.resize(nm * 3 + 3, 0.0);
    let mut fm = [c.fin, c.fout];
    let mut flags_c = 0u32;
    let mut ns_c = 0u32;
    let mut out_c = vec![0u16; ins.len()];
    let r_c = unsafe {
        ref_matshaper(
            c.g1.as_ptr(), c.g2.as_ptr(), nm as u32, mats.as_ptr(), offs.as_ptr(), c.has_off, fm.as_mut_ptr(),
            &mut flags_c, &mut ns_c, count as u32, ins.as_ptr(), out_c.as_mut_ptr(),
        )
    } != 0;

    let ctx = Context::new();
    let curves = |g: &[f64; 3]| -> Stage {
        let cs: Vec<ToneCurve> = g.iter().map(|&x| ToneCurve::build_gamma(&ctx, x).unwrap()).collect();
        Stage::alloc_tone_curves(&ctx, 3, Some(&cs)).unwrap()
    };
    let mut p = Pipeline::new(3, 3).unwrap();
    p.insert_stage(StageLoc::End, curves(&c.g1)).unwrap();
    for (k, m) in c.mats.iter().enumerate() {
        let off = if (c.has_off >> k) & 1 != 0 { Some(&c.offs[k][..]) } else { None };
        p.insert_stage(StageLoc::End, Stage::alloc_matrix(3, 3, m, off).unwrap()).unwrap();
    }
    p.insert_stage(StageLoc::End, curves(&c.g2)).unwrap();
    let (mut fi, mut fo, mut flags_r) = (PixelFormat(c.fin), PixelFormat(c.fout), 0u32);
    let r_r = optimize_matrix_shaper(&ctx, &mut p, 0, &mut fi, &mut fo, &mut flags_r);
    assert_eq!(r_r, r_c, "return");
    assert_eq!([fi.0, fo.0], fm, "formats");
    assert_eq!(flags_r, flags_c, "flags");
    assert_eq!(p.stage_count(), ns_c, "stage count");
    if r_r {
        let mut o = [0u16; 3];
        for k in 0..count {
            p.eval16(&ins[k * 3..k * 3 + 3], &mut o);
            assert_eq!(&o[..], &out_c[k * 3..k * 3 + 3], "eval at {k}: in {:?}", &ins[k * 3..k * 3 + 3]);
        }
    }
}

const M_SRGB_ADOBE: [f64; 9] = [0.7152, 0.2848, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0411, 0.9589];

fn bytes_ramp(n: usize) -> Vec<u16> {
    // 8-bit values replicated (a << 8 | a), as the 8-bit formatters produce.
    (0..n * 3).map(|i| { let v = ((i as u32).wrapping_mul(2654435761) >> 11) as u8; ((v as u16) << 8) | v as u16 }).collect()
}

fn arb_mat() -> impl Strategy<Value = [f64; 9]> {
    prop::array::uniform9(prop_oneof![-1.5f64..2.5, Just(0.0), Just(1.0)])
}

fn fmt_in() -> impl Strategy<Value = u32> {
    prop_oneof![
        4 => Just(TYPE_RGB_8.0), 1 => Just(TYPE_BGR_8.0), 1 => Just(TYPE_RGB_16.0), 1 => Just(TYPE_RGB_FLT.0),
        1 => Just(TYPE_GRAY_8.0), 1 => Just(TYPE_RGB_8.0 | premul_sh(1)),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]
    #[test]
    fn matshaper_matches_c(
        g1 in prop::array::uniform3(0.3f64..4.0),
        g2 in prop::array::uniform3(0.3f64..4.0),
        mats in prop::collection::vec(arb_mat(), 0..=3),
        offs in prop::collection::vec(prop::array::uniform3(-0.3f64..0.3), 3),
        has_off in 0u32..8,
        fin in fmt_in(),
        fout in fmt_in(),
        seed in any::<u16>(),
    ) {
        let mut ins = bytes_ramp(300);
        ins.rotate_left(seed as usize % 7);
        ins.truncate(900);
        run(&Case { g1, g2, offs: offs[..mats.len()].to_vec(), mats, has_off, fin, fout }, &ins);
    }
}

#[test]
fn identity_matrix_joins_curves() {
    let id = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    for fout in [TYPE_RGB_8.0, TYPE_RGB_16.0] {
        run(&Case { g1: [2.2; 3], g2: [1.0 / 2.2; 3], mats: vec![id], offs: vec![[0.0; 3]], has_off: 0, fin: TYPE_RGB_8.0, fout },
            &bytes_ramp(256));
    }
    run(&Case { g1: [1.0; 3], g2: [1.0; 3], mats: vec![id, id], offs: vec![[0.0; 3]; 2], has_off: 0, fin: TYPE_RGB_8.0, fout: TYPE_RGB_8.0 },
        &bytes_ramp(256));
}

#[test]
fn offsets_and_premul() {
    let mats = vec![M_SRGB_ADOBE];
    run(&Case { g1: [2.2; 3], g2: [0.45; 3], mats: mats.clone(), offs: vec![[0.05, -0.02, 0.1]], has_off: 1, fin: TYPE_RGB_8.0, fout: TYPE_RGB_8.0 }, &bytes_ramp(300));
    run(&Case { g1: [2.2; 3], g2: [0.45; 3], mats: mats.clone(), offs: vec![[0.0; 3]], has_off: 0, fin: TYPE_RGB_8.0 | premul_sh(1), fout: TYPE_RGB_8.0 }, &bytes_ramp(30));
    // 4-stage with an offset on the first matrix is rejected.
    run(&Case { g1: [2.2; 3], g2: [0.45; 3], mats: vec![M_SRGB_ADOBE, M_SRGB_ADOBE], offs: vec![[0.1; 3]; 2], has_off: 1, fin: TYPE_RGB_8.0, fout: TYPE_RGB_8.0 }, &bytes_ramp(30));
    run(&Case { g1: [2.2; 3], g2: [0.45; 3], mats: vec![M_SRGB_ADOBE, M_SRGB_ADOBE], offs: vec![[0.1; 3]; 2], has_off: 2, fin: TYPE_RGB_8.0, fout: TYPE_RGB_16.0 }, &bytes_ramp(300));
}

/// Every 8-bit RGB input through an sRGB-to-AdobeRGB-like shaper-matrix-shaper, 8-bit and 16-bit output.
#[test]
fn exhaustive_256_cubed() {
    let mut ins = Vec::with_capacity(256 * 256 * 256 * 3);
    for r in 0..256u32 {
        for g in 0..256u32 {
            for b in 0..256u32 {
                ins.extend([(r * 257) as u16, (g * 257) as u16, (b * 257) as u16]);
            }
        }
    }
    for fout in [TYPE_RGB_8.0, TYPE_RGB_16.0] {
        run(&Case { g1: [2.2; 3], g2: [1.0 / 2.2; 3], mats: vec![M_SRGB_ADOBE], offs: vec![[0.0; 3]], has_off: 0, fin: TYPE_RGB_8.0, fout }, &ins);
    }
}
