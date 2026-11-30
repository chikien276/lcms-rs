//! Differential tests for lcms_core::opt::resample (opt-resample-support) against src/cmsopt.c.
//! The static helpers are reached through the `ref_*` exports of lcms-diff/c/shim_opt.c.
extern crate lcms_diff;

use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{ClutTable, Pipeline, Stage, StageData, StageLoc};
use lcms_core::opt::resample::{
    fix_white_misalignment, patch_lut, slope_limiting, whites_are_equal, xform_sampler16,
};
use lcms_core::sig::ColorSpaceSig;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

extern "C" {
    fn ref_XFormSampler16_batch(
        n_in: u32,
        n_out: u32,
        g: u32,
        clut: *const u16,
        has_pre: i32,
        lpre: u32,
        pre: *const u16,
        has_post: i32,
        lpost: u32,
        post: *const u16,
        count: u32,
        i: *const u16,
        o: *mut u16,
    );
    fn ref_FixWhiteMisalignment(
        n_in: u32,
        n_out: u32,
        g: u32,
        clut: *const u16,
        tab_len: u32,
        has_pre: i32,
        lpre: u32,
        pre: *const u16,
        has_post: i32,
        lpost: u32,
        post: *const u16,
        space_in: u32,
        space_out: u32,
        out_tab: *mut u16,
    ) -> i32;
    fn ref_PatchLUT(
        n_in: u32,
        n_out: u32,
        ns: *const u32,
        clut: *const u16,
        tab_len: u32,
        at: *const u16,
        value: *const u16,
        out_tab: *mut u16,
    ) -> i32;
    fn ref_WhitesAreEqual(n: u32, w1: *const u16, w2: *const u16) -> i32;
    fn ref_SlopeLimiting(len: u32, tab: *const u16, out: *mut u16);
}

#[derive(Debug, Clone)]
struct PipeSpec {
    n_in: u32,
    n_out: u32,
    g: u32,
    clut: Vec<u16>,
    pre: Option<(u32, Vec<u16>)>,
    post: Option<(u32, Vec<u16>)>,
}

/// A curve table: identity ramp, sorted random, or raw random.
fn curve_table(len: usize) -> impl Strategy<Value = Vec<u16>> {
    prop_oneof![
        Just((0..len).map(|i| (i * 65535 / (len - 1)) as u16).collect::<Vec<u16>>()),
        prop::collection::vec(any::<u16>(), len).prop_map(|mut v| {
            v.sort();
            v
        }),
        prop::collection::vec(any::<u16>(), len),
    ]
}

fn curves(n: u32) -> impl Strategy<Value = Option<(u32, Vec<u16>)>> {
    prop_oneof![
        Just(None),
        (2u32..=64).prop_flat_map(move |len| {
            prop::collection::vec(curve_table(len as usize), n as usize)
                .prop_map(move |v| Some((len, v.concat())))
        })
    ]
}

fn pipe_spec() -> impl Strategy<Value = PipeSpec> {
    (1u32..=4, 1u32..=4, prop_oneof![Just(2u32), Just(3), Just(4), Just(5), Just(6)], any::<bool>()).prop_flat_map(
        |(n_in, n_out, g, ident)| {
            let nodes = (g as usize).pow(n_in);
            let len = nodes * n_out as usize;
            let tab: BoxedStrategy<Vec<u16>> = if ident && n_in == n_out {
                // identity CLUT, last input varies fastest
                let v: Vec<u16> = (0..nodes)
                    .flat_map(|k| {
                        let mut rest = k;
                        let mut o = vec![0u16; n_in as usize];
                        for t in (0..n_in as usize).rev() {
                            o[t] = ((rest % g as usize) * 65535 / (g as usize - 1)) as u16;
                            rest /= g as usize;
                        }
                        o
                    })
                    .collect();
                Just(v).boxed()
            } else {
                prop::collection::vec(any::<u16>(), len).boxed()
            };
            (Just((n_in, n_out, g)), tab, curves(n_in), curves(n_out))
                .prop_map(|((n_in, n_out, g), clut, pre, post)| PipeSpec { n_in, n_out, g, clut, pre, post })
        },
    )
}

fn build_rust(ctx: &Context, s: &PipeSpec) -> Pipeline {
    let mut p = Pipeline::new(s.n_in, s.n_out).unwrap();
    let mk = |n: u32, len: u32, tab: &[u16]| {
        let cs: Vec<ToneCurve> = (0..n as usize)
            .map(|i| ToneCurve::build_tabulated16(ctx, &tab[i * len as usize..(i + 1) * len as usize]).unwrap())
            .collect();
        Stage::alloc_tone_curves(ctx, n, Some(&cs)).unwrap()
    };
    if let Some((l, t)) = &s.pre {
        p.insert_stage(StageLoc::End, mk(s.n_in, *l, t)).unwrap();
    }
    let st = Stage::alloc_clut_16bit(ctx, s.g, s.n_in, s.n_out, Some(&s.clut)).unwrap();
    p.insert_stage(StageLoc::End, st).unwrap();
    if let Some((l, t)) = &s.post {
        p.insert_stage(StageLoc::End, mk(s.n_out, *l, t)).unwrap();
    }
    p
}

fn clut_table(p: &Pipeline) -> Vec<u16> {
    for st in p.stages() {
        if let StageData::Clut(c) = &st.data {
            if let ClutTable::U16(t) = &c.table {
                return t.to_vec();
            }
        }
    }
    panic!("no clut");
}

fn opt_parts(o: &Option<(u32, Vec<u16>)>) -> (i32, u32, *const u16) {
    match o {
        Some((l, t)) => (1, *l, t.as_ptr()),
        None => (0, 0, std::ptr::null()),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    #[test]
    fn xform_sampler16_matches_c(s in pipe_spec(), seed in prop::collection::vec(any::<u16>(), 64)) {
        let ctx = Context::new();
        let p = build_rust(&ctx, &s);
        let (n_in, n_out) = (s.n_in as usize, s.n_out as usize);
        let count = seed.len() / n_in;
        let mut inputs = seed[..count * n_in].to_vec();
        if count > 0 { for v in inputs.iter_mut().take(n_in) { *v = 0xffff; } }
        let mut rust = vec![0u16; count * n_out];
        for k in 0..count {
            prop_assert!(xform_sampler16(&inputs[k * n_in..(k + 1) * n_in], &mut rust[k * n_out..(k + 1) * n_out], &p));
        }
        let mut c = vec![0u16; count * n_out];
        let (hp, lp, pp) = opt_parts(&s.pre);
        let (hq, lq, pq) = opt_parts(&s.post);
        unsafe {
            ref_XFormSampler16_batch(s.n_in, s.n_out, s.g, s.clut.as_ptr(), hp, lp, pp, hq, lq, pq,
                count as u32, inputs.as_ptr(), c.as_mut_ptr());
        }
        assert_bits_eq!(rust, c);
    }

    #[test]
    fn fix_white_matches_c(s in pipe_spec(), si in 0usize..6, so in 0usize..6) {
        let spaces = [ColorSpaceSig::GRAY, ColorSpaceSig::RGB, ColorSpaceSig::LAB, ColorSpaceSig::CMYK,
            ColorSpaceSig::CMY, ColorSpaceSig::XYZ];
        // Bias the space choice towards ones that match the channel counts.
        let by_n = |n: u32| match n { 1 => 0usize, 3 => 1, 4 => 3, _ => 5 };
        let (si, so) = if si < 3 { (by_n(s.n_in), if so < 3 { by_n(s.n_out) } else { so }) } else { (si, so) };
        let ctx = Context::new();
        let mut p = build_rust(&ctx, &s);
        let r = fix_white_misalignment(&ctx, &mut p, spaces[si], spaces[so]);
        let rust_tab = clut_table(&p);
        let mut c_tab = vec![0u16; rust_tab.len()];
        let (hp, lp, pp) = opt_parts(&s.pre);
        let (hq, lq, pq) = opt_parts(&s.post);
        let cr = unsafe {
            ref_FixWhiteMisalignment(s.n_in, s.n_out, s.g, s.clut.as_ptr(), c_tab.len() as u32, hp, lp, pp, hq, lq, pq,
                spaces[si].0, spaces[so].0, c_tab.as_mut_ptr())
        };
        prop_assert_eq!(r as i32, cr);
        assert_bits_eq!(rust_tab, c_tab);
    }

    #[test]
    fn patch_lut_matches_c(
        n_in in 1u32..=5,
        n_out in 1u32..=4,
        dom in prop::collection::vec(prop_oneof![Just(2u32), Just(3), Just(4), Just(5), Just(6), Just(2)], 5),
        on_node in any::<bool>(),
        picks in prop::collection::vec(any::<u16>(), 5),
        value in prop::collection::vec(any::<u16>(), 4),
        tabseed in any::<u16>(),
    ) {
        let ctx = Context::new();
        let ns: Vec<u32> = dom[..n_in as usize].to_vec();
        let nodes: usize = ns.iter().map(|&n| n as usize).product();
        let tab: Vec<u16> = (0..nodes * n_out as usize).map(|i| (i as u16).wrapping_mul(31).wrapping_add(tabseed)).collect();
        let at: Vec<u16> = (0..n_in as usize).map(|t| {
            if on_node {
                let d = ns[t] - 1;
                let k = picks[t] as u32 % ns[t];
                (k * 65535 / d) as u16
            } else { picks[t] }
        }).collect();
        let mut dims = [2u32; 16];
        dims[..ns.len()].copy_from_slice(&ns);
        let mut st = Stage::alloc_clut_16bit_granular(&ctx, &dims, n_in, n_out, Some(&tab)).unwrap();
        let r = patch_lut(&mut st, &at, &value, n_out, n_in);
        let rust_tab = match &st.data { StageData::Clut(c) => match &c.table { ClutTable::U16(t) => t.to_vec(), _ => unreachable!() }, _ => unreachable!() };
        let mut c_tab = vec![0u16; tab.len()];
        let cr = unsafe { ref_PatchLUT(n_in, n_out, ns.as_ptr(), tab.as_ptr(), tab.len() as u32, at.as_ptr(), value.as_ptr(), c_tab.as_mut_ptr()) };
        prop_assert_eq!(r as i32, cr);
        assert_bits_eq!(rust_tab, c_tab);
    }

    #[test]
    fn whites_are_equal_matches_c(n in 1u32..=4, a in prop::collection::vec(any::<u16>(), 4), d in prop::collection::vec(
        prop_oneof![Just(0i32), Just(1), Just(-1), Just(0xf000), Just(0xf001), Just(-0xf000), Just(-0xf001), -70000i32..70000], 4)) {
        let b: Vec<u16> = a.iter().zip(&d).map(|(&x, &dd)| (x as i32 + dd).clamp(0, 65535) as u16).collect();
        let r = whites_are_equal(n, &a, &b);
        let c = unsafe { ref_WhitesAreEqual(n, a.as_ptr(), b.as_ptr()) };
        prop_assert_eq!(r as i32, c);
    }

    #[test]
    fn slope_limiting_matches_c(len in 2usize..=6000, tab in prop_oneof![
        Just(0u8), Just(1u8), Just(2u8)], seed in prop::collection::vec(any::<u16>(), 64)) {
        let t: Vec<u16> = match tab {
            0 => (0..len).map(|i| (i * 65535 / (len - 1)) as u16).collect(),
            1 => (0..len).map(|i| (65535 - i * 65535 / (len - 1)) as u16).collect(),
            _ => (0..len).map(|i| seed[i % 64].wrapping_add(i as u16)).collect(),
        };
        let ctx = Context::new();
        let mut g = ToneCurve::build_tabulated16(&ctx, &t).unwrap();
        slope_limiting(&mut g);
        let mut c = vec![0u16; len];
        unsafe { ref_SlopeLimiting(len as u32, t.as_ptr(), c.as_mut_ptr()) };
        assert_bits_eq!(g.table16(), c);
    }
}

#[test]
fn slope_limiting_all_lengths() {
    let ctx = Context::new();
    for len in 2..=3000usize {
        for desc in [false, true] {
            let t: Vec<u16> = (0..len)
                .map(|i| {
                    let v = (i * 65535 / (len - 1)) as u16;
                    if desc { 65535 - v } else { v }
                })
                .collect();
            let mut g = ToneCurve::build_tabulated16(&ctx, &t).unwrap();
            slope_limiting(&mut g);
            let mut c = vec![0u16; len];
            unsafe { ref_SlopeLimiting(len as u32, t.as_ptr(), c.as_mut_ptr()) };
            assert_bits_eq!(g.table16(), c);
        }
    }
}

#[test]
fn whites_boundary_exhaustive_one_axis() {
    // every pair differing around the 0xf000 boundary for index 0
    for a in [0u16, 1, 100, 0x0fff, 0x1000, 0xffff] {
        for b in 0..=65535u32 {
            let (x, y) = ([a, 7, 7], [b as u16, 7, 7]);
            let r = whites_are_equal(3, &x, &y);
            let c = unsafe { ref_WhitesAreEqual(3, x.as_ptr(), y.as_ptr()) };
            assert_eq!(r as i32, c, "a={a} b={b}");
        }
    }
}

#[test]
fn fix_white_patches_scum_dot() {
    // RGB->RGB identity-like 3-grid CLUT with a slightly dark white node; must be patched to 0xffff.
    let g = 3u32;
    let mut clut = Vec::new();
    for r in 0..g {
        for gg in 0..g {
            for b in 0..g {
                for k in [r, gg, b] {
                    clut.push((k * 65535 / (g - 1)) as u16);
                }
            }
        }
    }
    let last = clut.len() - 3;
    clut[last..].copy_from_slice(&[65000, 65100, 65200]);
    let s = PipeSpec { n_in: 3, n_out: 3, g, clut, pre: None, post: None };
    let ctx = Context::new();
    let mut p = build_rust(&ctx, &s);
    assert!(fix_white_misalignment(&ctx, &mut p, ColorSpaceSig::RGB, ColorSpaceSig::RGB));
    let rust_tab = clut_table(&p);
    assert_eq!(&rust_tab[rust_tab.len() - 3..], &[0xffff, 0xffff, 0xffff]);
    let mut c_tab = vec![0u16; rust_tab.len()];
    let cr = unsafe {
        ref_FixWhiteMisalignment(3, 3, g, s.clut.as_ptr(), c_tab.len() as u32, 0, 0, std::ptr::null(), 0, 0,
            std::ptr::null(), ColorSpaceSig::RGB.0, ColorSpaceSig::RGB.0, c_tab.as_mut_ptr())
    };
    assert_eq!(cr, 1);
    assert_bits_eq!(rust_tab, c_tab);
}
