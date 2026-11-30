//! Differential tests for `OptimizeByResampling` (unit opt-resample) against src/cmsopt.c, through
//! `ref_OptimizeByResampling` in lcms-diff/c/shim_opt.c. Compares the result, the updated flags, the stage
//! count, the CLUT table and the 16-bit evaluation of the resulting pipeline.
extern crate lcms_diff;

use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{ClutTable, Pipeline, Stage, StageData, StageLoc};
use lcms_core::opt::resample::optimize_by_resampling;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

extern "C" {
    fn ref_OptimizeByResampling(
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
        intent: u32,
        in_fmt: u32,
        out_fmt: u32,
        flags: *mut u32,
        count: u32,
        input: *const u16,
        out: *mut u16,
        nstages: *mut u32,
        tab: *mut u16,
        tab_cap: u32,
        tab_len: *mut u32,
    ) -> i32;
}

type Curves = Option<(u32, Vec<u16>)>;

fn curve_table(len: usize) -> impl Strategy<Value = Vec<u16>> {
    prop_oneof![
        Just((0..len).map(|i| (i * 65535 / (len - 1)) as u16).collect::<Vec<u16>>()),
        prop::collection::vec(any::<u16>(), len).prop_map(|mut v| {
            v.sort();
            v
        }),
    ]
}

fn curves(n: u32) -> impl Strategy<Value = Curves> {
    prop_oneof![
        Just(None),
        (2u32..=48).prop_flat_map(move |len| {
            prop::collection::vec(curve_table(len as usize), n as usize).prop_map(move |v| Some((len, v.concat())))
        })
    ]
}

fn fmt_for(n: u32, kind: u8) -> PixelFormat {
    match (n, kind % 3) {
        (1, 0) => TYPE_GRAY_16,
        (1, _) => TYPE_GRAY_8,
        (3, 0) => TYPE_RGB_16,
        (3, 1) => TYPE_Lab_16,
        (3, _) => TYPE_RGB_8,
        (4, 0) => TYPE_CMYK_16,
        (4, _) => TYPE_CMYK_8,
        _ => TYPE_XYZ_16,
    }
}

fn build_rust(ctx: &Context, n_in: u32, n_out: u32, g: u32, clut: &[u16], pre: &Curves, post: &Curves) -> Pipeline {
    let mut p = Pipeline::new(n_in, n_out).unwrap();
    let mk = |n: u32, len: u32, tab: &[u16]| {
        let cs: Vec<ToneCurve> = (0..n as usize)
            .map(|i| ToneCurve::build_tabulated16(ctx, &tab[i * len as usize..(i + 1) * len as usize]).unwrap())
            .collect();
        Stage::alloc_tone_curves(ctx, n, Some(&cs)).unwrap()
    };
    if let Some((l, t)) = pre {
        p.insert_stage(StageLoc::End, mk(n_in, *l, t)).unwrap();
    }
    p.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, g, n_in, n_out, Some(clut)).unwrap()).unwrap();
    if let Some((l, t)) = post {
        p.insert_stage(StageLoc::End, mk(n_out, *l, t)).unwrap();
    }
    p
}

fn parts(o: &Curves) -> (i32, u32, *const u16) {
    match o {
        Some((l, t)) => (1, *l, t.as_ptr()),
        None => (0, 0, std::ptr::null()),
    }
}

fn clut_of(p: &Pipeline) -> Vec<u16> {
    for st in p.stages() {
        if let StageData::Clut(c) = &st.data {
            if let ClutTable::U16(t) = &c.table {
                return t.to_vec();
            }
        }
    }
    vec![]
}

#[allow(clippy::too_many_arguments)]
fn compare(
    n_in: u32,
    n_out: u32,
    g: u32,
    clut: &[u16],
    pre: &Curves,
    post: &Curves,
    intent: u32,
    in_fmt: PixelFormat,
    out_fmt: PixelFormat,
    flags0: u32,
    inputs: &[u16],
) -> Result<(), TestCaseError> {
    let ctx = Context::new();
    let mut p = build_rust(&ctx, n_in, n_out, g, clut, pre, post);
    let (mut fi, mut fo, mut fl) = (in_fmt, out_fmt, flags0);
    let r = optimize_by_resampling(&ctx, &mut p, intent, &mut fi, &mut fo, &mut fl);
    let count = inputs.len() / n_in as usize;
    let mut rust_out = vec![0u16; count * n_out as usize];
    for k in 0..count {
        p.eval16(
            &inputs[k * n_in as usize..(k + 1) * n_in as usize],
            &mut rust_out[k * n_out as usize..(k + 1) * n_out as usize],
        );
    }
    let rust_tab = clut_of(&p);

    let (hp, lp, pp) = parts(pre);
    let (hq, lq, pq) = parts(post);
    let mut c_flags = flags0;
    let mut c_out = vec![0u16; count * n_out as usize];
    let mut nst = 0u32;
    let mut c_tab = vec![0u16; rust_tab.len().max(clut.len()) + 8];
    let mut tab_len = 0u32;
    let cr = unsafe {
        ref_OptimizeByResampling(
            n_in, n_out, g, clut.as_ptr(), hp, lp, pp, hq, lq, pq, intent, in_fmt.0, out_fmt.0, &mut c_flags,
            count as u32, inputs.as_ptr(), c_out.as_mut_ptr(), &mut nst, c_tab.as_mut_ptr(), c_tab.len() as u32,
            &mut tab_len,
        )
    };
    prop_assert_eq!(r as i32, cr);
    prop_assert_eq!(fl, c_flags);
    prop_assert_eq!(p.stage_count(), nst);
    prop_assert_eq!(rust_tab.len() as u32, tab_len);
    assert_bits_eq!(rust_tab, c_tab[..tab_len as usize].to_vec());
    assert_bits_eq!(rust_out, c_out);
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2500))]

    #[test]
    fn resampling_matches_c(
        n_in in prop_oneof![Just(1u32), Just(3), Just(4)],
        n_out in prop_oneof![Just(1u32), Just(3), Just(4)],
        g in 2u32..=5,
        pre_sel in 0u8..3, post_sel in 0u8..3,
        kin in 0u8..3, kout in 0u8..3,
        intent in prop_oneof![Just(0u32), Just(1), Just(3)],
        fl in prop::collection::vec(any::<bool>(), 5),
        clut_seed in any::<u16>(),
        pre_c in curves(4), post_c in curves(4),
        seed in prop::collection::vec(any::<u16>(), 48),
    ) {
        let nodes = (g as usize).pow(n_in);
        let clut: Vec<u16> = (0..nodes * n_out as usize)
            .map(|i| {
                // near-white at the last node sometimes, so the white fixup has work to do
                let v = (i as u16).wrapping_mul(2654u16).wrapping_add(clut_seed);
                if pre_sel == 0 && i + n_out as usize >= nodes * n_out as usize { 0xfff0 } else { v }
            })
            .collect();
        // Trim random curve sets to the channel counts (each curve is `len` entries, n curves needed).
        let fit = |c: &Curves, n: u32| -> Curves {
            c.as_ref().map(|(l, t)| {
                let need = (*l * n) as usize;
                (*l, t[..need.min(t.len())].to_vec())
            })
        };
        let pre = if pre_sel == 2 { None } else { fit(&pre_c, n_in) };
        let post = if post_sel == 2 { None } else { fit(&post_c, n_out) };
        prop_assume!(pre.as_ref().map_or(true, |(l, t)| t.len() == (*l * n_in) as usize));
        prop_assume!(post.as_ref().map_or(true, |(l, t)| t.len() == (*l * n_out) as usize));
        let mut flags = 0u32;
        if fl[0] { flags |= 0x0010; }
        if fl[1] { flags |= 0x0001; }
        if fl[2] { flags |= 0x0004; }
        if fl[3] { flags |= 0x0002; }
        if fl[4] { flags |= 0x0800; }
        let count = seed.len() / n_in as usize;
        let mut inputs = seed[..count * n_in as usize].to_vec();
        for v in inputs.iter_mut().take(n_in as usize) { *v = 0xffff; }
        compare(n_in, n_out, g, &clut, &pre, &post, intent, fmt_for(n_in, kin), fmt_for(n_out, kout), flags, &inputs)?;
    }
}

#[test]
fn float_and_unknown_formats_are_rejected() {
    let clut: Vec<u16> = (0..8 * 3).map(|i| (i * 1000) as u16).collect();
    let inputs = [1u16, 2, 3, 0xffff, 0xffff, 0xffff];
    compare(3, 3, 2, &clut, &None, &None, 0, TYPE_RGB_FLT, TYPE_RGB_16, 0, &inputs).unwrap();
    compare(3, 3, 2, &clut, &None, &None, 0, TYPE_RGB_16, TYPE_RGB_FLT, 0, &inputs).unwrap();
    compare(3, 3, 2, &clut, &None, &None, 0, PixelFormat(0), TYPE_RGB_16, 0, &inputs).unwrap();
}

#[test]
fn lab16_refused_unless_forced() {
    let clut: Vec<u16> = (0..8 * 3).map(|i| (i * 1000) as u16).collect();
    let inputs = [1u16, 2, 3, 0xffff, 0xffff, 0xffff];
    compare(3, 3, 2, &clut, &None, &None, 0, TYPE_Lab_16, TYPE_RGB_16, 0, &inputs).unwrap();
    compare(3, 3, 2, &clut, &None, &None, 0, TYPE_Lab_16, TYPE_RGB_16, 0x0002, &inputs).unwrap();
}

#[test]
fn identity_rgb_with_curves_and_white_fixup() {
    // Gamma-ish tabulated curves before and after a 3-grid identity CLUT with a slightly dark white node.
    let g = 3u32;
    let mut clut = Vec::new();
    for r in 0..g { for gg in 0..g { for b in 0..g {
        for v in [r, gg, b] {
            let x = (v * 65535 / (g - 1)) as u16;
            clut.push(if r == 2 && gg == 2 && b == 2 { x - 40 } else { x });
        }
    }}}
    let ramp: Vec<u16> = (0..32u32).map(|i| ((i * i * 65535) / (31 * 31)) as u16).collect();
    let tabs: Vec<u16> = ramp.iter().chain(&ramp).chain(&ramp).copied().collect();
    let pre = Some((32u32, tabs.clone()));
    let post = Some((32u32, tabs));
    let mut inputs = Vec::new();
    for k in 0..64u32 { for c in 0..3u32 { inputs.push(((k * 1021 + c * 7919) % 65536) as u16); } }
    inputs.extend_from_slice(&[0xffff; 3]);
    for flags in [0u32, 0x11, 0x10, 0x01, 0x15, 0x13] {
        compare(3, 3, g, &clut, &pre, &post, 0, TYPE_RGB_16, TYPE_RGB_16, flags, &inputs).unwrap();
    }
    compare(3, 3, g, &clut, &pre, &post, 3, TYPE_RGB_16, TYPE_RGB_16, 0x11, &inputs).unwrap();
}

#[test]
fn empty_pipeline_resamples_to_two_points() {
    let ctx = Context::new();
    let mut p = Pipeline::new(3, 3).unwrap();
    let (mut i, mut o, mut f) = (TYPE_RGB_16, TYPE_RGB_16, 0x0002u32);
    assert!(optimize_by_resampling(&ctx, &mut p, 0, &mut i, &mut o, &mut f));
    assert_eq!(clut_of(&p).len(), 8 * 3);
    let mut out = [0u16; 3];
    p.eval16(&[0, 32768, 65535], &mut out);
    assert_eq!(out[0], 0);
    assert_eq!(out[2], 65535);
}
