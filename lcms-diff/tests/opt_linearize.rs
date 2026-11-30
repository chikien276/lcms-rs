//! Differential tests for lcms_core::opt::linearize (opt-linearize) against OptimizeByComputingLinearization of
//! src/cmsopt.c, reached through the `ref_linearize` export of lcms-diff/c/shim_opt.c.
extern crate lcms_diff;

use lcms_core::context::Context;
use lcms_core::format::{PixelFormat, TYPE_CMYK_8, TYPE_RGB_16, TYPE_RGB_8, TYPE_RGB_FLT};
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{ClutTable, Pipeline, Stage, StageData, StageLoc};
use lcms_core::opt::linearize::optimize_by_computing_linearization;
use lcms_core::sig::{FLAGS_CLUT_PRE_LINEARIZATION, FLAGS_HIGHRESPRECALC, FLAGS_LOWRESPRECALC, FLAGS_NOWHITEONWHITEFIXUP};
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

extern "C" {
    fn ref_linearize(
        g: u32,
        clut: *const u16,
        has_pre: i32,
        lpre: u32,
        pre: *const u16,
        has_post: i32,
        lpost: u32,
        post: *const u16,
        intent: u32,
        fmt_in: u32,
        fmt_out: u32,
        flags_io: *mut u32,
        nstages_out: *mut u32,
        curves_out: *mut u16,
        clut_out: *mut u16,
        clut_cap: u32,
        clut_len_out: *mut u32,
        count: u32,
        input: *const u16,
        out: *mut u16,
    ) -> i32;
}

#[derive(Debug, Clone)]
struct Spec {
    g: u32,
    clut: Vec<u16>,
    pre: Option<(u32, Vec<u16>)>,
    post: Option<(u32, Vec<u16>)>,
}

fn ramp(len: usize, gamma: f64, noise: &[u16]) -> Vec<u16> {
    (0..len)
        .map(|i| {
            let x = i as f64 / (len - 1) as f64;
            let v = x.powf(gamma) * 65535.0;
            let n = noise.get(i).copied().unwrap_or(0) as f64 / 65535.0 * 300.0;
            (v + n * 0.0).clamp(0.0, 65535.0) as u16
        })
        .collect()
}

/// A smooth RGB CLUT: per-channel gamma of the grid coordinate with some cross-talk, optionally corrupted.
fn smooth_clut(g: u32, gam: [f64; 3], mix: f64, corrupt: &[(usize, u16)]) -> Vec<u16> {
    let gs = g as usize;
    let mut v = Vec::with_capacity(gs * gs * gs * 3);
    for r in 0..gs {
        for gg in 0..gs {
            for b in 0..gs {
                let c = [r as f64, gg as f64, b as f64].map(|x| x / (gs - 1) as f64);
                for ch in 0..3 {
                    let m = c[ch] * (1.0 - mix) + mix * (c[0] + c[1] + c[2]) / 3.0;
                    v.push((m.powf(gam[ch]) * 65535.0).round() as u16);
                }
            }
        }
    }
    let n = v.len();
    for &(i, val) in corrupt {
        v[i % n] = val;
    }
    v
}

fn curves_opt(on: bool, gam: [f64; 3]) -> Option<(u32, Vec<u16>)> {
    if !on {
        return None;
    }
    let len = 256u32;
    let mut t = Vec::new();
    for c in 0..3 {
        t.extend(ramp(len as usize, gam[c], &[]));
    }
    Some((len, t))
}

fn spec() -> impl Strategy<Value = Spec> {
    (
        prop_oneof![Just(2u32), Just(5), Just(9), Just(17)],
        prop::array::uniform3(0.5f64..2.5),
        prop_oneof![Just(0.0f64), Just(0.1), Just(0.3)],
        prop::collection::vec((any::<usize>(), any::<u16>()), 0..3),
        any::<bool>(),
        prop::array::uniform3(0.5f64..2.5),
        any::<bool>(),
        prop::array::uniform3(0.4f64..2.5),
        any::<bool>(),
        prop::collection::vec(any::<u16>(), 3 * 17 * 17 * 17),
    )
        .prop_map(|(g, gam, mix, corrupt, has_pre, pg, has_post, qg, random, rnd)| {
            let clut = if random {
                rnd[..(g as usize).pow(3) * 3].to_vec()
            } else {
                smooth_clut(g, gam, mix, &corrupt)
            };
            Spec { g, clut, pre: curves_opt(has_pre, pg), post: curves_opt(has_post, qg) }
        })
}

fn build_rust(ctx: &Context, s: &Spec) -> Pipeline {
    let mut p = Pipeline::new(3, 3).unwrap();
    let mk = |len: u32, tab: &[u16]| {
        let cs: Vec<ToneCurve> = (0..3usize)
            .map(|i| ToneCurve::build_tabulated16(ctx, &tab[i * len as usize..(i + 1) * len as usize]).unwrap())
            .collect();
        Stage::alloc_tone_curves(ctx, 3, Some(&cs)).unwrap()
    };
    if let Some((l, t)) = &s.pre {
        p.insert_stage(StageLoc::End, mk(*l, t)).unwrap();
    }
    p.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, s.g, 3, 3, Some(&s.clut)).unwrap()).unwrap();
    if let Some((l, t)) = &s.post {
        p.insert_stage(StageLoc::End, mk(*l, t)).unwrap();
    }
    p
}

fn parts(o: &Option<(u32, Vec<u16>)>) -> (i32, u32, *const u16) {
    match o {
        Some((l, t)) => (1, *l, t.as_ptr()),
        None => (0, 0, std::ptr::null()),
    }
}

struct Dump {
    ret: bool,
    flags: u32,
    nstages: u32,
    curves: Vec<u16>,
    clut: Vec<u16>,
    out: Vec<u16>,
}

fn run_c(s: &Spec, intent: u32, fi: PixelFormat, fo: PixelFormat, flags: u32, inputs: &[u16]) -> Dump {
    let mut f = flags;
    let mut nst = 0u32;
    let mut curves = vec![0u16; 3 * 4096];
    let cap = 49usize.pow(3) * 3;
    let mut clut = vec![0u16; cap];
    let mut clen = 0u32;
    let count = inputs.len() / 3;
    let mut out = vec![0u16; inputs.len()];
    let (hp, lp, pp) = parts(&s.pre);
    let (hq, lq, pq) = parts(&s.post);
    let ret = unsafe {
        ref_linearize(
            s.g, s.clut.as_ptr(), hp, lp, pp, hq, lq, pq, intent, fi.0, fo.0, &mut f, &mut nst, curves.as_mut_ptr(),
            clut.as_mut_ptr(), cap as u32, &mut clen, count as u32, inputs.as_ptr(), out.as_mut_ptr(),
        )
    } != 0;
    clut.truncate(clen as usize);
    if !ret {
        curves.clear();
        out.clear();
    }
    Dump { ret, flags: f, nstages: nst, curves, clut, out }
}

fn run_rust(s: &Spec, intent: u32, fi: PixelFormat, fo: PixelFormat, flags: u32, inputs: &[u16]) -> Dump {
    let ctx = Context::new();
    let mut p = build_rust(&ctx, s);
    let (mut i, mut o, mut f) = (fi, fo, flags);
    let ret = optimize_by_computing_linearization(&ctx, &mut p, intent, &mut i, &mut o, &mut f);
    let mut d = Dump { ret, flags: f, nstages: p.stage_count(), curves: vec![], clut: vec![], out: vec![] };
    if ret {
        d.curves = p.stages()[0].curve_set().unwrap().iter().flat_map(|c| c.table16().to_vec()).collect();
        if let StageData::Clut(c) = &p.stages()[1].data {
            if let ClutTable::U16(t) = &c.table {
                d.clut = t.to_vec();
            }
        }
        for v in inputs.chunks(3) {
            let mut o = [0u16; 3];
            p.eval16(v, &mut o);
            d.out.extend_from_slice(&o);
        }
    }
    d
}

fn compare(s: &Spec, intent: u32, fi: PixelFormat, fo: PixelFormat, flags: u32, inputs: &[u16]) -> Result<(), TestCaseError> {
    let r = run_rust(s, intent, fi, fo, flags, inputs);
    let c = run_c(s, intent, fi, fo, flags, inputs);
    prop_assert_eq!(r.ret, c.ret);
    prop_assert_eq!(r.flags, c.flags);
    prop_assert_eq!(r.nstages, c.nstages);
    assert_bits_eq!(r.curves, c.curves);
    assert_bits_eq!(r.clut, c.clut);
    assert_bits_eq!(r.out, c.out);
    Ok(())
}

fn probe_inputs(seed: &[u16]) -> Vec<u16> {
    let mut v = vec![0, 0, 0, 0xffff, 0xffff, 0xffff, 0x8000, 0x8000, 0x8000, 255, 0, 0];
    v.extend_from_slice(&seed[..seed.len() / 3 * 3]);
    v
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn linearize_8bit_matches_c(s in spec(), intent in 0u32..4, fl in prop_oneof![Just(0u32), Just(FLAGS_NOWHITEONWHITEFIXUP),
        Just(FLAGS_HIGHRESPRECALC), Just(FLAGS_LOWRESPRECALC)], seed in prop::collection::vec(any::<u16>(), 60)) {
        compare(&s, intent, TYPE_RGB_8, TYPE_RGB_8, fl, &probe_inputs(&seed))?;
    }

    #[test]
    fn linearize_16bit_matches_c(s in spec(), intent in 0u32..4, with_flag in any::<bool>(),
        fl in prop_oneof![Just(0u32), Just(FLAGS_NOWHITEONWHITEFIXUP)], seed in prop::collection::vec(any::<u16>(), 60)) {
        let fl = fl | if with_flag { FLAGS_CLUT_PRE_LINEARIZATION } else { 0 };
        compare(&s, intent, TYPE_RGB_16, TYPE_RGB_16, fl, &probe_inputs(&seed))?;
    }
}

#[test]
fn format_rejections_match_c() {
    let s = Spec { g: 9, clut: smooth_clut(9, [1.8, 2.2, 1.0], 0.1, &[]), pre: None, post: None };
    for (fi, fo, fl) in [
        (TYPE_RGB_FLT, TYPE_RGB_8, 0),
        (TYPE_RGB_8, TYPE_RGB_FLT, 0),
        (TYPE_CMYK_8, TYPE_RGB_8, 0),
        (TYPE_RGB_8, TYPE_CMYK_8, 0),
        (PixelFormat(TYPE_RGB_8.0 | (1 << 12)), TYPE_RGB_8, 0),
        (TYPE_RGB_8, PixelFormat(TYPE_RGB_8.0 | (1 << 12)), 0),
        (TYPE_RGB_16, TYPE_RGB_16, 0),
    ] {
        let r = run_rust(&s, 0, fi, fo, fl, &[]);
        let c = run_c(&s, 0, fi, fo, fl, &[]);
        assert_eq!((r.ret, r.flags, r.nstages), (c.ret, c.flags, c.nstages));
        assert!(!r.ret);
    }
}

#[test]
fn smooth_gamma_optimizes_both() {
    let s = Spec { g: 17, clut: smooth_clut(17, [1.8, 2.2, 1.4], 0.1, &[]), pre: None, post: None };
    let inputs = probe_inputs(&[1000, 2000, 3000, 60000, 40000, 20000, 5, 65535, 12345]);
    let r = run_rust(&s, 0, TYPE_RGB_8, TYPE_RGB_8, 0, &inputs);
    assert!(r.ret, "expected the optimization to apply");
    compare(&s, 0, TYPE_RGB_8, TYPE_RGB_8, 0, &inputs).unwrap();
    compare(&s, 3, TYPE_RGB_16, TYPE_RGB_16, FLAGS_CLUT_PRE_LINEARIZATION, &inputs).unwrap();
}
