//! Differential tests for the interpolation and parametric-curve plug-in checks (unit
//! `test-plugin-interp-curves`). C side: the plug-ins of `testbed/testplugin.c` copied into
//! `c/shim_plugin_interp_curves.c`, driven through the same context chains as the testbed checks.
//! Interpolation results must be bit-exact. Parametric curves use the same libm on both sides
//! (the host libm), so they are bit-exact too.
// Links the C reference (lcms-diff build.rs) even though no item of the crate is used.
use lcms_diff as _;
use lcms_core::gamma::{ParametricCurves, ToneCurve};
use lcms_core::intrp::{InterpParams, Interpolator, InterpolatorFactory};
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::sig::CMS_LERP_FLAGS_FLOAT;
use lcms_core::{Context, Plugin};
use proptest::prelude::*;
use std::sync::Arc;

extern "C" {
    fn pic_interp1d(use_plugin: i32, tab: *const f32, n_entries: u32, xs: *const f32, out: *mut f32, n: u32) -> i32;
    fn pic_interp3d(use_plugin: i32, table24: *const u16, ins: *const u16, outs: *mut u16, n: u32) -> i32;
    fn pic_param(ty: i32, params: *const f64, reverse: i32, xs: *const f32, out: *mut f32, n: u32) -> i32;
    fn pic_param_builds(level: i32, ty: i32) -> i32;
}

// sin/cos/atan/pow/floor go through lcms_core::math, which matches the libm routing of the C reference
// (c/ref_libm.h). tan/asin/acos are not routed in C, so both sides use the host libm for them.
use lcms_core::math::{atan, cos, floor, pow, sin};

const M_PI: f64 = std::f64::consts::PI;

fn fake_1d(p: &InterpParams, t: &[f32], v: &[f32], o: &mut [f32]) {
    if v[0] >= 1.0 {
        o[0] = t[p.domain[0] as usize];
        return;
    }
    let val2 = (p.domain[0] as f32) * v[0];
    o[0] = t[floor(val2 as f64) as i32 as usize];
}
fn fake_3d(_p: &InterpParams, _t: &[u16], i: &[u16], o: &mut [u16]) {
    o[0] = 0xFFFF - i[2];
    o[1] = 0xFFFF - i[1];
    o[2] = 0xFFFF - i[0];
}
struct MyInterp;
impl InterpolatorFactory for MyInterp {
    fn make(&self, n_in: u32, n_out: u32, flags: u32) -> Option<Interpolator> {
        let f = flags & CMS_LERP_FLAGS_FLOAT != 0;
        if n_in == 1 && n_out == 1 && f {
            Some(Interpolator::F32(fake_1d))
        } else if n_in == 3 && n_out == 3 && !f {
            Some(Interpolator::L16(fake_3d))
        } else {
            None
        }
    }
}

struct SinCos;
impl ParametricCurves for SinCos {
    fn types(&self) -> &[(i32, u32)] {
        &[(1000, 1), (1010, 1)]
    }
    fn eval(&self, ty: i32, p: &[f64; 10], r: f64) -> f64 {
        match ty {
            1000 => p[0] * sin(r * M_PI),
            -1000 => r.asin() / (M_PI * p[0]),
            1010 => p[0] * cos(r * M_PI),
            -1010 => r.acos() / (M_PI * p[0]),
            _ => -1.0,
        }
    }
}
struct Tan;
impl ParametricCurves for Tan {
    fn types(&self) -> &[(i32, u32)] {
        &[(1020, 1)]
    }
    fn eval(&self, ty: i32, p: &[f64; 10], r: f64) -> f64 {
        match ty {
            1020 => p[0] * (r * M_PI).tan(),
            -1020 => atan(r) / (M_PI * p[0]),
            _ => -1.0,
        }
    }
}
struct Rec709;
impl ParametricCurves for Rec709 {
    fn types(&self) -> &[(i32, u32)] {
        &[(709, 5)]
    }
    fn eval(&self, ty: i32, p: &[f64; 10], r: f64) -> f64 {
        match ty {
            709 => {
                if r <= p[3] * p[4] {
                    r / p[3]
                } else {
                    pow((r - p[2]) / p[1], p[0])
                }
            }
            -709 => {
                if r <= p[4] {
                    r * p[3]
                } else {
                    p[1] * pow(r, 1.0 / p[0]) + p[2]
                }
            }
            _ => 0.0,
        }
    }
}

fn rust_interp1d(plugin: bool, tab: &[f32], xs: &[f32]) -> Vec<f32> {
    let mut ctx = Context::new();
    if plugin {
        ctx.register(Plugin::Interpolation(Arc::new(MyInterp))).unwrap();
    }
    let cpy = ctx.dup(None);
    let c = ToneCurve::build_tabulated_f32(&cpy, tab).unwrap();
    xs.iter().map(|&x| c.eval_f32(x)).collect()
}

fn c_interp1d(plugin: bool, tab: &[f32], xs: &[f32]) -> Vec<f32> {
    let mut out = vec![0f32; xs.len()];
    let ok = unsafe { pic_interp1d(plugin as i32, tab.as_ptr(), tab.len() as u32, xs.as_ptr(), out.as_mut_ptr(), xs.len() as u32) };
    assert_eq!(ok, 1);
    out
}

fn bits(v: &[f32]) -> Vec<u32> {
    v.iter().map(|x| x.to_bits()).collect()
}

/// Straight-line tables of several sizes so that `Domain[0]` differs from 10.
fn line(n: usize) -> Vec<f32> {
    (0..n).map(|i| i as f32 / (n - 1) as f32).collect()
}

#[test]
fn interp1d_testbed_points() {
    let xs = [0.10f32, 0.13, 0.55, 0.9999, 0.0, 1.0, 0.5, 0.999999];
    for &n in &[2usize, 3, 11, 256] {
        let tab = line(n);
        for plugin in [true, false] {
            assert_eq!(bits(&rust_interp1d(plugin, &tab, &xs)), bits(&c_interp1d(plugin, &tab, &xs)), "n={n} plugin={plugin}");
        }
    }
}

#[test]
fn interp1d_dense_grid() {
    let xs: Vec<f32> = (0..=20000).map(|i| i as f32 / 20000.0).collect();
    for &n in &[2usize, 3, 11, 256] {
        let tab = line(n);
        for plugin in [true, false] {
            assert_eq!(bits(&rust_interp1d(plugin, &tab, &xs)), bits(&c_interp1d(plugin, &tab, &xs)), "n={n} plugin={plugin}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]
    #[test]
    fn interp1d_random(tab in proptest::collection::vec(0.0f32..=1.0, 2..40),
                       xs in proptest::collection::vec(-0.2f32..=1.2, 1..64)) {
        for plugin in [true, false] {
            prop_assert_eq!(bits(&rust_interp1d(plugin, &tab, &xs)), bits(&c_interp1d(plugin, &tab, &xs)));
        }
    }
}

const IDENTITY: [u16; 24] = [
    0, 0, 0, 0, 0, 0xffff, 0, 0xffff, 0, 0, 0xffff, 0xffff, 0xffff, 0, 0, 0xffff, 0, 0xffff, 0xffff, 0xffff, 0,
    0xffff, 0xffff, 0xffff,
];

fn rust_interp3d(plugin: bool, table: &[u16; 24], ins: &[u16]) -> Vec<u16> {
    let mut ctx = Context::new();
    if plugin {
        ctx.register(Plugin::Interpolation(Arc::new(MyInterp))).unwrap();
    }
    let mut p = Pipeline::new(3, 3).unwrap();
    p.insert_stage(StageLoc::Begin, Stage::alloc_clut_16bit(&ctx, 2, 3, 3, Some(table)).unwrap()).unwrap();
    let mut out = vec![0u16; ins.len()];
    for (i, o) in ins.chunks(3).zip(out.chunks_mut(3)) {
        p.eval16(i, o);
    }
    out
}

fn c_interp3d(plugin: bool, table: &[u16; 24], ins: &[u16]) -> Vec<u16> {
    let mut out = vec![0u16; ins.len()];
    let ok = unsafe { pic_interp3d(plugin as i32, table.as_ptr(), ins.as_ptr(), out.as_mut_ptr(), (ins.len() / 3) as u32) };
    assert_eq!(ok, 1);
    out
}

#[test]
fn interp3d_corners_and_testbed_points() {
    let mut ins = vec![0x1234u16, 0x5678, 0x9abc, 0, 0, 0];
    for c in 0..8u16 {
        ins.extend_from_slice(&[(c & 1) * 0xffff, ((c >> 1) & 1) * 0xffff, ((c >> 2) & 1) * 0xffff]);
    }
    for plugin in [true, false] {
        assert_eq!(rust_interp3d(plugin, &IDENTITY, &ins), c_interp3d(plugin, &IDENTITY, &ins));
    }
    // The strictest check of the file: the identity cube reproduces its input exactly.
    assert_eq!(&rust_interp3d(false, &IDENTITY, &ins)[..3], &[0x1234, 0x5678, 0x9abc]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]
    #[test]
    fn interp3d_random(table in proptest::array::uniform24(any::<u16>()),
                       ins in proptest::collection::vec(any::<u16>(), 3..192)) {
        let n = ins.len() / 3 * 3;
        let ins = &ins[..n];
        for plugin in [true, false] {
            prop_assert_eq!(rust_interp3d(plugin, &table, ins), c_interp3d(plugin, &table, ins));
        }
        prop_assert_eq!(rust_interp3d(false, &IDENTITY, ins), ins.to_vec());
    }
}

fn rust_ctx(level: usize) -> Context {
    let mut ctx = Context::new();
    ctx.register(Plugin::ParametricCurves(Arc::new(SinCos))).unwrap();
    if level == 0 {
        return ctx;
    }
    let mut cpy = ctx.dup(None);
    cpy.register(Plugin::ParametricCurves(Arc::new(Tan))).unwrap();
    if level == 1 {
        return cpy;
    }
    let mut cpy2 = cpy.dup(None);
    cpy2.register(Plugin::ParametricCurves(Arc::new(Rec709))).unwrap();
    cpy2
}

fn rust_param(ty: i32, params: &[f64; 10], reverse: bool, xs: &[f32]) -> Option<Vec<f32>> {
    let ctx = rust_ctx(2);
    let c = ToneCurve::build_parametric(&ctx, ty, params).ok()?;
    let c = if reverse { c.reverse(&ctx).ok()? } else { c };
    Some(xs.iter().map(|&x| c.eval_f32(x)).collect())
}

fn c_param(ty: i32, params: &[f64; 10], reverse: bool, xs: &[f32]) -> Option<Vec<f32>> {
    let mut out = vec![0f32; xs.len()];
    let ok = unsafe { pic_param(ty, params.as_ptr(), reverse as i32, xs.as_ptr(), out.as_mut_ptr(), xs.len() as u32) };
    (ok == 1).then_some(out)
}

fn same(a: &Option<Vec<f32>>, b: &Option<Vec<f32>>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p.to_bits() == q.to_bits() || (p.is_nan() && q.is_nan())),
        _ => false,
    }
}

fn grid() -> Vec<f32> {
    (0..=2000).map(|i| i as f32 / 2000.0).collect()
}

#[test]
fn parametric_plugin_types_dense_grid() {
    let xs = grid();
    let rec709 = [1.0 / 0.45, 1.099, -0.099, 4.5, 0.018, 0.0, 0.0, 0.0, 0.0, 0.0];
    let unit = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let two = [2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    for (ty, p) in [(1000, &unit), (1010, &unit), (1020, &unit), (1000, &two), (1010, &two), (1020, &two), (709, &rec709)] {
        for reverse in [false, true] {
            let r = rust_param(ty, p, reverse, &xs);
            let c = c_param(ty, p, reverse, &xs);
            assert!(r.is_some() && c.is_some(), "ty={ty} rev={reverse}");
            assert!(same(&r, &c), "ty={ty} rev={reverse}");
        }
    }
}

/// Built-in types still resolve through the layered plug-in chain, and unknown types fail on both sides.
#[test]
fn parametric_builtin_and_unknown_types() {
    let xs = grid();
    let p = [2.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    for reverse in [false, true] {
        assert!(same(&rust_param(1, &p, reverse, &xs), &c_param(1, &p, reverse, &xs)));
    }
    for ty in [0, 2000, -1000, 709 + 1, 1021] {
        let r = rust_param(ty, &p, false, &xs);
        let c = c_param(ty, &p, false, &xs);
        assert_eq!(r.is_some(), c.is_some(), "ty={ty}");
    }
}

/// Layering: each dup level adds its plug-in on top of the parent chain.
#[test]
fn parametric_layering_matches_c() {
    for level in 0..3usize {
        for ty in [1, 1000, 1010, 1020, 709] {
            let c = unsafe { pic_param_builds(level as i32, ty) } == 1;
            let r = ToneCurve::build_parametric(&rust_ctx(level), ty, &[1.0; 5]).is_ok();
            assert_eq!(r, c, "level={level} ty={ty}");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(5000))]
    #[test]
    fn parametric_random(ty in prop::sample::select(vec![1000, 1010, 1020, 709]),
                         p0 in 0.1f64..4.0, p1 in 0.5f64..2.0, p2 in -0.2f64..0.2, p3 in 0.5f64..8.0, p4 in 0.0f64..0.1,
                         reverse in any::<bool>(),
                         xs in proptest::collection::vec(0.0f32..=1.0, 1..32)) {
        let p = [p0, p1, p2, p3, p4, 0.0, 0.0, 0.0, 0.0, 0.0];
        prop_assert!(same(&rust_param(ty, &p, reverse, &xs), &c_param(ty, &p, reverse, &xs)));
    }
}
