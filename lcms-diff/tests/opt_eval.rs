//! Differential tests for lcms_core::opt::eval (opt-evaluators-basic) against src/cmsopt.c.
//! The static evaluators are reached through the `ref_*` exports of lcms-diff/c/shim_opt.c.
extern crate lcms_diff;

use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::intrp::InterpParams;
use lcms_core::lut::{OptimizedEval16, Stage};
use lcms_core::opt::eval::{all_curves_are_linear, is_degenerated, Curves16Data, Lerp16Table, OptEval, Prelin16};
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;
use std::sync::Arc;

extern "C" {
    fn ref_FastIdentity16(i: *const u16, o: *mut u16, n: u32);
    fn ref_CLUTEval16(
        ns: *const u32,
        n_in: u32,
        n_out: u32,
        flags: u32,
        table: *const u16,
        i: *const u16,
        o: *mut u16,
    ) -> i32;
    fn ref_prelin16_batch(
        n_in: u32,
        n_out: u32,
        ns: *const u32,
        flags: u32,
        clut: *const u16,
        has_in: i32,
        lin: u32,
        cin: *const u16,
        has_out: i32,
        lout: u32,
        cout: *const u16,
        dup: i32,
        count: u32,
        i: *const u16,
        o: *mut u16,
    ) -> i32;
    fn ref_curves_batch(
        n_curves: u32,
        n_elements: u32,
        len: u32,
        tab: *const u16,
        mode: i32,
        dup: i32,
        count: u32,
        i: *const u16,
        o: *mut u16,
    );
    fn ref_IsDegenerated(len: u32, tab: *const u16) -> i32;
    fn ref_AllCurvesAreLinear(kind: i32, n: u32, len: u32, tab: *const u16) -> i32;
}

/// Inputs that hit the ends of the range as well as the middle.
fn input_val() -> impl Strategy<Value = u16> {
    prop_oneof![Just(0u16), Just(0xffffu16), Just(0xfffeu16), Just(0x0100u16), any::<u16>()]
}

#[derive(Debug, Clone)]
struct ClutSpec {
    ns: Vec<u32>,
    n_out: u32,
    flags: u32,
    table: Vec<u16>,
}

fn clut_spec() -> impl Strategy<Value = ClutSpec> {
    (1usize..=3, 1u32..=4, any::<bool>()).prop_flat_map(|(n_in, n_out, tri)| {
        prop::collection::vec(2u32..=5, n_in).prop_flat_map(move |ns| {
            let len = (ns.iter().product::<u32>() * n_out) as usize;
            (Just(ns), prop::collection::vec(any::<u16>(), len)).prop_map(move |(ns, table)| ClutSpec {
                ns,
                n_out,
                flags: if tri { 0x0100 } else { 0 },
                table,
            })
        })
    })
}

#[derive(Debug, Clone)]
struct PrelinCase {
    clut: ClutSpec,
    has_in: bool,
    lin: u32,
    cin: Vec<u16>,
    has_out: bool,
    lout: u32,
    cout: Vec<u16>,
    dup: bool,
    inputs: Vec<u16>,
}

fn prelin_case() -> impl Strategy<Value = PrelinCase> {
    (clut_spec(), any::<bool>(), 2u32..=300, any::<bool>(), 2u32..=300, any::<bool>()).prop_flat_map(
        |(clut, has_in, lin, has_out, lout, dup)| {
            let n_in = clut.ns.len();
            let n_out = clut.n_out as usize;
            (
                Just(clut),
                prop::collection::vec(any::<u16>(), n_in * lin as usize),
                prop::collection::vec(any::<u16>(), n_out * lout as usize),
                prop::collection::vec(input_val(), n_in * 8),
            )
                .prop_map(move |(clut, cin, cout, inputs)| PrelinCase {
                    clut,
                    has_in,
                    lin,
                    cin,
                    has_out,
                    lout,
                    cout,
                    dup,
                    inputs,
                })
        },
    )
}

/// Tabulated curves for Rust: one `ToneCurve` per `len`-entry chunk of `tab`.
fn build_curves(ctx: &Context, n: usize, len: usize, tab: &[u16]) -> Vec<ToneCurve> {
    (0..n).map(|i| ToneCurve::build_tabulated16(ctx, &tab[i * len..(i + 1) * len]).unwrap()).collect()
}

fn rust_prelin(c: &PrelinCase) -> Vec<u16> {
    let ctx = Context::new();
    let n_in = c.clut.ns.len();
    let n_out = c.clut.n_out as usize;
    let params = InterpParams::new(&ctx, &c.clut.ns, n_in as u32, n_out as u32, c.clut.flags).unwrap();
    let clut = Lerp16Table { params, table: Arc::from(c.clut.table.clone()) };
    let cin = c.has_in.then(|| build_curves(&ctx, n_in, c.lin as usize, &c.cin));
    let cout = c.has_out.then(|| build_curves(&ctx, n_out, c.lout as usize, &c.cout));
    let p = Prelin16::alloc(clut, n_in as u32, cin.as_deref(), n_out as u32, cout.as_deref()).unwrap();
    let p = if c.dup { p.clone() } else { p };
    let count = c.inputs.len() / n_in;
    let mut out = vec![0u16; count * n_out];
    for k in 0..count {
        p.eval16(&c.inputs[k * n_in..(k + 1) * n_in], &mut out[k * n_out..(k + 1) * n_out]);
    }
    out
}

fn c_prelin(c: &PrelinCase, inputs: &[u16]) -> Vec<u16> {
    let n_in = c.clut.ns.len();
    let n_out = c.clut.n_out as usize;
    let count = inputs.len() / n_in;
    let mut out = vec![0u16; count * n_out];
    let ok = unsafe {
        ref_prelin16_batch(
            n_in as u32,
            n_out as u32,
            c.clut.ns.as_ptr(),
            c.clut.flags,
            c.clut.table.as_ptr(),
            c.has_in as i32,
            c.lin,
            c.cin.as_ptr(),
            c.has_out as i32,
            c.lout,
            c.cout.as_ptr(),
            c.dup as i32,
            count as u32,
            inputs.as_ptr(),
            out.as_mut_ptr(),
        )
    };
    assert_eq!(ok, 1, "C interpolation params could not be built");
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// C: FastIdentity16. The output buffer keeps its sentinel after the first n channels.
    #[test]
    fn fast_identity16_matches_c(n in 1u32..=15, input in prop::collection::vec(any::<u16>(), 15)) {
        let mut want = [0xabcdu16; 16];
        unsafe { ref_FastIdentity16(input.as_ptr(), want.as_mut_ptr(), n) };
        let mut got = [0xabcdu16; 16];
        OptEval::Identity { n_channels: n }.eval16(&input, &mut got);
        assert_bits_eq!(got, want);
    }

    /// C: CLUTEval16 on random grids, 1 to 3 inputs, 1 to 4 outputs, default and trilinear flags.
    #[test]
    fn clut_eval16_matches_c(cl in clut_spec(), inputs in prop::collection::vec(input_val(), 3 * 16)) {
        let ctx = Context::new();
        let n_in = cl.ns.len();
        let n_out = cl.n_out as usize;
        let params = InterpParams::new(&ctx, &cl.ns, n_in as u32, n_out as u32, cl.flags).unwrap();
        let e = OptEval::Clut(Lerp16Table { params, table: Arc::from(cl.table.clone()) });
        for v in inputs.chunks_exact(n_in) {
            let mut want = vec![0u16; n_out];
            let ok = unsafe {
                ref_CLUTEval16(cl.ns.as_ptr(), n_in as u32, n_out as u32, cl.flags, cl.table.as_ptr(), v.as_ptr(), want.as_mut_ptr())
            };
            prop_assert_eq!(ok, 1);
            let mut got = vec![0u16; n_out];
            e.eval16(v, &mut got);
            assert_bits_eq!(got, want);
        }
    }

    /// C: PrelinOpt16alloc + PrelinEval16, with and without Prelin16dup, NULL or tabulated curves on each side.
    #[test]
    fn prelin16_matches_c(c in prelin_case()) {
        let want = c_prelin(&c, &c.inputs);
        let got = rust_prelin(&c);
        assert_bits_eq!(got, want);
    }

    /// C: CurvesAlloc + FastEvaluateCurves8 (256 entries) and FastEvaluateCurves16 (65536 entries), with CurvesDup.
    #[test]
    fn curves_eval_matches_c(cc in curves_case()) {
        let ctx = Context::new();
        let n = cc.n as usize;
        let g = build_curves(&ctx, n, cc.len as usize, &cc.tab);
        let (mode, elements) = if cc.big { (16, 65536u32) } else { (8, 256u32) };
        let d = Curves16Data::alloc(cc.n, elements, &g).unwrap();
        let d = if cc.dup { d.clone() } else { d };
        let opt = if cc.big { OptEval::Curves16(d) } else { OptEval::Curves8(d) };
        let count = cc.inputs.len() / n;
        let mut want = vec![0u16; count * n];
        unsafe {
            ref_curves_batch(
                cc.n,
                elements,
                cc.len,
                cc.tab.as_ptr(),
                mode,
                cc.dup as i32,
                count as u32,
                cc.inputs.as_ptr(),
                want.as_mut_ptr(),
            )
        };
        let mut got = vec![0u16; count * n];
        for k in 0..count {
            opt.eval16(&cc.inputs[k * n..(k + 1) * n], &mut got[k * n..(k + 1) * n]);
        }
        assert_bits_eq!(got, want);
    }

    /// C: IsDegenerated over tables with random mixes of zeros, poles and ordinary entries.
    #[test]
    fn is_degenerated_matches_c(tab in degen_table()) {
        let ctx = Context::new();
        let g = ToneCurve::build_tabulated16(&ctx, &tab).unwrap();
        let want = unsafe { ref_IsDegenerated(tab.len() as u32, tab.as_ptr()) };
        prop_assert_eq!(is_degenerated(&g) as i32, want);
    }

    /// C: AllCurvesAreLinear over curve sets (linear, nearly linear and random tables) and a non-curve stage.
    #[test]
    fn all_curves_are_linear_matches_c(case in linear_case()) {
        let ctx = Context::new();
        let (kind, n, len, tab) = case;
        let want = unsafe { ref_AllCurvesAreLinear(kind, n, len, tab.as_ptr()) };
        let got = if kind == 1 {
            let m = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
            all_curves_are_linear(&Stage::alloc_matrix(3, 3, &m, None).unwrap())
        } else {
            let g = build_curves(&ctx, n as usize, len as usize, &tab);
            all_curves_are_linear(&Stage::alloc_tone_curves(&ctx, n, Some(&g[..])).unwrap())
        };
        prop_assert_eq!(got as i32, want);
    }
}

#[derive(Debug, Clone)]
struct CurvesCase {
    n: u32,
    big: bool,
    dup: bool,
    len: u32,
    tab: Vec<u16>,
    inputs: Vec<u16>,
}

fn curves_case() -> impl Strategy<Value = CurvesCase> {
    (1u32..=4, any::<bool>(), any::<bool>(), 2u32..=500).prop_flat_map(|(n, big, dup, len)| {
        (
            prop::collection::vec(any::<u16>(), (n * len) as usize),
            prop::collection::vec(input_val(), (n * 16) as usize),
        )
            .prop_map(move |(tab, inputs)| CurvesCase { n, big, dup, len, tab, inputs })
    })
}

fn degen_table() -> impl Strategy<Value = Vec<u16>> {
    let sparse = prop_oneof![1 => Just(0u16), 1 => Just(0xffffu16), 30 => any::<u16>()];
    let dense = prop_oneof![2 => Just(0u16), 2 => Just(0xffffu16), 1 => any::<u16>()];
    prop_oneof![
        prop::collection::vec(sparse, 1..=2000),
        prop::collection::vec(dense, 1..=200),
        prop::collection::vec(Just(0u16).boxed(), 1..=3),
    ]
}

/// (kind, n curves, table length, tables). Kind 1 is a matrix stage and ignores the other fields.
fn linear_case() -> impl Strategy<Value = (i32, u32, u32, Vec<u16>)> {
    (0i32..=1, 1u32..=4, 2u32..=200, 0u32..=2).prop_flat_map(|(kind, n, len, mode)| {
        let total = (n * len) as usize;
        let tab = match mode {
            0 => prop::collection::vec(any::<u16>(), total).boxed(),
            _ => prop::collection::vec(-40i32..=40, total)
                .prop_map(move |noise| {
                    noise
                        .iter()
                        .enumerate()
                        .map(|(k, &e)| {
                            let i = (k % len as usize) as f64;
                            let base = i * 65535.0 / (len as f64 - 1.0);
                            ((base as i32) + e).clamp(0, 65535) as u16
                        })
                        .collect::<Vec<u16>>()
                })
                .boxed(),
        };
        tab.prop_map(move |t| (kind, n, len, t))
    })
}

#[test]
fn exhaustive_prelin16_one_channel() {
    // One input, one output, curves on both sides: all 65536 input values.
    let c = PrelinCase {
        clut: ClutSpec { ns: vec![3], n_out: 1, flags: 0, table: vec![0x1234, 0x9abc, 0xffff] },
        has_in: true,
        lin: 17,
        cin: (0..17u32).map(|i| (i * 4001 % 65536) as u16).collect(),
        has_out: true,
        lout: 5,
        cout: vec![0, 1000, 40000, 50000, 0xffff],
        dup: false,
        inputs: Vec::new(),
    };
    let all: Vec<u16> = (0..=65535u16).collect();
    let want = c_prelin(&c, &all);
    let got = {
        let mut c2 = c.clone();
        c2.inputs = all.clone();
        rust_prelin(&c2)
    };
    assert_bits_eq!(got, want);

    // Identity curves (NULL arrays) take the Eval16nop1D path.
    let mut c3 = c.clone();
    c3.has_in = false;
    c3.has_out = false;
    c3.inputs = all.clone();
    let want = c_prelin(&c3, &all);
    assert_bits_eq!(rust_prelin(&c3), want);
}

#[test]
fn exhaustive_curves8_and_16_single_curve() {
    let all: Vec<u16> = (0..=65535u16).collect();
    let ctx = Context::new();
    let tab: Vec<u16> = (0..257u32).map(|i| ((i * 255 * 7) % 65536) as u16).collect();

    // 8-bit: nElements 256, index is the high byte.
    let g = build_curves(&ctx, 1, tab.len(), &tab);
    let opt = OptEval::Curves8(Curves16Data::alloc(1, 256, &g).unwrap());
    let mut got = vec![0u16; 65536];
    for (k, v) in all.iter().enumerate() {
        opt.eval16(std::slice::from_ref(v), &mut got[k..k + 1]);
    }
    let mut want = vec![0u16; 65536];
    unsafe { ref_curves_batch(1, 256, tab.len() as u32, tab.as_ptr(), 8, 0, 65536, all.as_ptr(), want.as_mut_ptr()) };
    assert_bits_eq!(got, want);

    // 16-bit: nElements 65536.
    let opt = OptEval::Curves16(Curves16Data::alloc(1, 65536, &g).unwrap());
    let mut got = vec![0u16; 65536];
    for (k, v) in all.iter().enumerate() {
        opt.eval16(std::slice::from_ref(v), &mut got[k..k + 1]);
    }
    let mut want = vec![0u16; 65536];
    unsafe { ref_curves_batch(1, 65536, tab.len() as u32, tab.as_ptr(), 16, 0, 65536, all.as_ptr(), want.as_mut_ptr()) };
    assert_bits_eq!(got, want);
}

#[test]
fn degenerated_and_linear_fixed_cases() {
    let ctx = Context::new();
    let cases: Vec<Vec<u16>> = vec![
        vec![0, 0xffff],
        vec![0, 5, 0xffff],
        vec![0, 0, 0xffff],
        vec![0xffff; 100],
        vec![0; 3],
        (0..4096u32).map(|i| (i * 16) as u16).collect(),
    ];
    for tab in cases {
        let g = ToneCurve::build_tabulated16(&ctx, &tab).unwrap();
        let want = unsafe { ref_IsDegenerated(tab.len() as u32, tab.as_ptr()) };
        assert_eq!(is_degenerated(&g) as i32, want, "table {:?}", &tab[..tab.len().min(8)]);
    }
    let g = ToneCurve::build_gamma(&ctx, 1.0).unwrap();
    let s = Stage::alloc_tone_curves(&ctx, 1, Some(core::slice::from_ref(&g))).unwrap();
    let lin_tab = [0u16, 65535];
    assert_eq!(all_curves_are_linear(&s) as i32, unsafe {
        ref_AllCurvesAreLinear(0, 1, 2, lin_tab.as_ptr())
    });
}
