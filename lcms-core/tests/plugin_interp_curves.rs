//! Testbed port, interpolation and parametric-curve plug-in checks (unit `test-plugin-interp-curves`).
//!
//! C: `testbed/testplugin.c` `Fake1Dfloat`, `Fake3D16`, `my_Interpolators_Factory`, `CheckInterp1DPlugin`,
//! `CheckInterp3DPlugin`, `my_fns`, `my_fns2`, `Rec709Math`, `Rec709Plugin`, `CurvePluginSample(2)` and
//! `CheckParametricCurvePlugin`. Differential comparison lives in `lcms-diff/tests/testbed_plugin_interp_curves.rs`.
//!
//! The C plug-in header (magic, version, type, next) has no Rust counterpart. Plug-ins are `Plugin` enum values.
use lcms_core::gamma::{ParametricCurves, ToneCurve};
use lcms_core::intrp::{InterpParams, Interpolator, InterpolatorFactory};
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::sig::CMS_LERP_FLAGS_FLOAT;
use lcms_core::{Context, Plugin};
use std::sync::Arc;

// Tests link std, so the platform libm is used for the transcendental functions (as the C testbed does).
fn sin(x: f64) -> f64 { x.sin() }
fn cos(x: f64) -> f64 { x.cos() }
fn tan(x: f64) -> f64 { x.tan() }
fn asin(x: f64) -> f64 { x.asin() }
fn acos(x: f64) -> f64 { x.acos() }
fn atan(x: f64) -> f64 { x.atan() }
fn pow(x: f64, y: f64) -> f64 { x.powf(y) }
fn floor(x: f64) -> f64 { x.floor() }

const M_PI: f64 = core::f64::consts::PI;
const TYPE_SIN: i32 = 1000;
const TYPE_COS: i32 = 1010;
const TYPE_TAN: i32 = 1020;
const TYPE_709: i32 = 709;

/// C: `Fake1Dfloat`. Always the closest lower node. `Domain * Value` is an f32 product.
fn fake_1d_float(_p: &InterpParams, table: &[f32], v: &[f32], out: &mut [f32]) {
    let domain = _p.domain[0];
    if v[0] >= 1.0 {
        out[0] = table[domain as usize];
        return;
    }
    let val2 = (domain as f32) * v[0];
    let cell = floor(val2 as f64) as i32;
    out[0] = table[cell as usize];
}

/// C: `Fake3D16`. Scrambled negated inputs.
fn fake_3d_16(_p: &InterpParams, _t: &[u16], i: &[u16], o: &mut [u16]) {
    o[0] = 0xFFFF - i[2];
    o[1] = 0xFFFF - i[1];
    o[2] = 0xFFFF - i[0];
}

/// C: `my_Interpolators_Factory`.
struct MyInterp;
impl InterpolatorFactory for MyInterp {
    fn make(&self, n_in: u32, n_out: u32, flags: u32) -> Option<Interpolator> {
        let is_float = flags & CMS_LERP_FLAGS_FLOAT != 0;
        if n_in == 1 && n_out == 1 && is_float {
            Some(Interpolator::F32(fake_1d_float))
        } else if n_in == 3 && n_out == 3 && !is_float {
            Some(Interpolator::L16(fake_3d_16))
        } else {
            None
        }
    }
}

fn interp_plugin() -> Plugin {
    Plugin::Interpolation(Arc::new(MyInterp))
}

/// C: `my_fns` (`CurvePluginSample`).
struct SinCos;
impl ParametricCurves for SinCos {
    fn types(&self) -> &[(i32, u32)] {
        &[(TYPE_SIN, 1), (TYPE_COS, 1)]
    }
    fn eval(&self, ty: i32, p: &[f64; 10], r: f64) -> f64 {
        match ty {
            TYPE_SIN => p[0] * sin(r * M_PI),
            x if x == -TYPE_SIN => asin(r) / (M_PI * p[0]),
            TYPE_COS => p[0] * cos(r * M_PI),
            x if x == -TYPE_COS => acos(r) / (M_PI * p[0]),
            _ => -1.0,
        }
    }
}

/// C: `my_fns2` (`CurvePluginSample2`).
struct Tan;
impl ParametricCurves for Tan {
    fn types(&self) -> &[(i32, u32)] {
        &[(TYPE_TAN, 1)]
    }
    fn eval(&self, ty: i32, p: &[f64; 10], r: f64) -> f64 {
        match ty {
            TYPE_TAN => p[0] * tan(r * M_PI),
            x if x == -TYPE_TAN => atan(r) / (M_PI * p[0]),
            _ => -1.0,
        }
    }
}

/// C: `Rec709Math` (`Rec709Plugin`). Unknown types give 0, as in C.
struct Rec709;
impl ParametricCurves for Rec709 {
    fn types(&self) -> &[(i32, u32)] {
        &[(TYPE_709, 5)]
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

fn good_val(name: &str, val: f32, expected: f64, tol: f64) {
    assert!((val as f64 - expected).abs() <= tol, "{name}: {val} vs {expected} (tol {tol})");
}

const TAB: [f32; 11] = [0.0, 0.10, 0.20, 0.30, 0.40, 0.50, 0.60, 0.70, 0.80, 0.90, 1.00];

/// C: `CheckInterp1DPlugin`.
#[test]
fn check_interp_1d_plugin() {
    let mut ctx = Context::new();
    ctx.register(interp_plugin()).unwrap();
    let cpy = ctx.dup(None);
    let c = ToneCurve::build_tabulated_f32(&cpy, &TAB).unwrap();
    good_val("0.10", c.eval_f32(0.10), 0.10, 0.01);
    good_val("0.13", c.eval_f32(0.13), 0.10, 0.01);
    good_val("0.55", c.eval_f32(0.55), 0.50, 0.01);
    good_val("0.9999", c.eval_f32(0.9999), 0.90, 0.01);
    // The fake interpolator is a staircase: it must differ from the linear result.
    assert_eq!(c.eval_f32(0.55), 0.5);
    drop(c);
    drop(ctx);
    drop(cpy);

    // Now in the default context
    let c = ToneCurve::build_tabulated_f32(&Context::new(), &TAB).unwrap();
    good_val("0.10", c.eval_f32(0.10), 0.10, 0.001);
    good_val("0.13", c.eval_f32(0.13), 0.13, 0.001);
    good_val("0.55", c.eval_f32(0.55), 0.55, 0.001);
    good_val("0.9999", c.eval_f32(0.9999), 0.9999, 0.001);
}

const IDENTITY: [u16; 24] = [
    0, 0, 0, 0, 0, 0xffff, 0, 0xffff, 0, 0, 0xffff, 0xffff, 0xffff, 0, 0, 0xffff, 0, 0xffff, 0xffff, 0xffff, 0,
    0xffff, 0xffff, 0xffff,
];

fn clut_pipeline(ctx: &Context) -> Pipeline {
    let mut p = Pipeline::new(3, 3).unwrap();
    let clut = Stage::alloc_clut_16bit(ctx, 2, 3, 3, Some(&IDENTITY)).unwrap();
    p.insert_stage(StageLoc::Begin, clut).unwrap();
    p
}

/// C: `CheckInterp3DPlugin`.
#[test]
fn check_interp_3d_plugin() {
    let mut ctx = Context::new();
    ctx.register(interp_plugin()).unwrap();
    let p = clut_pipeline(&ctx);
    let mut out = [0u16; 3];
    p.eval16(&[0, 0, 0], &mut out);
    assert_eq!(out, [0xffff; 3]);
    p.eval16(&[0x1234, 0x5678, 0x9abc], &mut out);
    assert_eq!(out, [0xffff - 0x9abc, 0xffff - 0x5678, 0xffff - 0x1234]);

    // Now without the plug-in
    let p = clut_pipeline(&Context::new());
    p.eval16(&[0, 0, 0], &mut out);
    assert_eq!(out, [0, 0, 0]);
    p.eval16(&[0x1234, 0x5678, 0x9abc], &mut out);
    assert_eq!(out, [0x1234, 0x5678, 0x9abc]);
}

/// The plug-in factory is only consulted for what it supports; everything else falls through to the
/// built-in interpolators (a 3 -> 3 float CLUT stays tetrahedral).
#[test]
fn interp_plugin_falls_back_for_unsupported() {
    let mut ctx = Context::new();
    ctx.register(interp_plugin()).unwrap();
    let c = ToneCurve::build_tabulated16(&ctx, &[0, 0x8000, 0xffff]).unwrap();
    assert!((c.eval16(0x4000) as i32 - 0x4000).abs() <= 1);
    let f = Stage::alloc_clut_float(&ctx, 2, 3, 3, Some(&[0.0f32; 24])).unwrap();
    let mut p = Pipeline::new(3, 3).unwrap();
    p.insert_stage(StageLoc::Begin, f).unwrap();
    let mut o = [1.0f32; 3];
    p.eval_f32(&[0.5, 0.5, 0.5], &mut o);
    assert_eq!(o, [0.0; 3]);
}

fn curve_contexts() -> (Context, Context, Context) {
    let mut ctx = Context::new();
    ctx.register(Plugin::ParametricCurves(Arc::new(SinCos))).unwrap();
    let mut cpy = ctx.dup(None);
    cpy.register(Plugin::ParametricCurves(Arc::new(Tan))).unwrap();
    let mut cpy2 = cpy.dup(None);
    cpy2.register(Plugin::ParametricCurves(Arc::new(Rec709))).unwrap();
    (ctx, cpy, cpy2)
}

/// C: `CheckParametricCurvePlugin`.
#[test]
fn check_parametric_curve_plugin() {
    let (ctx, cpy, cpy2) = curve_contexts();
    let sinus = ToneCurve::build_parametric(&cpy, TYPE_SIN, &[1.0]).unwrap();
    let cosinus = ToneCurve::build_parametric(&cpy, TYPE_COS, &[1.0]).unwrap();
    let tangent = ToneCurve::build_parametric(&cpy, TYPE_TAN, &[1.0]).unwrap();
    let rsin = sinus.reverse(&cpy).unwrap();
    let rcos = cosinus.reverse(&cpy).unwrap();
    for &x in &[0.10f32, 0.60, 0.90] {
        let xd = x as f64;
        good_val("sin", sinus.eval_f32(x), sin(xd * M_PI), 0.001);
        good_val("cos", cosinus.eval_f32(x), cos(xd * M_PI), 0.001);
        good_val("tan", tangent.eval_f32(x), tan(xd * M_PI), 0.001);
        good_val("rsin", rsin.eval_f32(x), asin(xd) / M_PI, 0.001);
        good_val("rcos", rcos.eval_f32(x), acos(xd) / M_PI, 0.001);
    }
    // The parent contexts keep their own registries: dup is layered, not shared.
    assert!(ToneCurve::build_parametric(&ctx, TYPE_TAN, &[1.0]).is_err());
    assert!(ToneCurve::build_parametric(&ctx, TYPE_709, &[1.0; 5]).is_err());
    assert!(ToneCurve::build_parametric(&cpy, TYPE_709, &[1.0; 5]).is_err());
    assert!(ToneCurve::build_parametric(&Context::new(), TYPE_SIN, &[1.0]).is_err());
    // Parent drop does not invalidate the dups.
    drop(ctx);
    drop(cpy);
    assert!(ToneCurve::build_parametric(&cpy2, TYPE_SIN, &[1.0]).is_ok());
}

/// `Rec709Plugin` is registered on `cpy2` in C but never used there. Here it is exercised.
#[test]
fn rec709_plugin_round_trip() {
    let (_c, _c1, cpy2) = curve_contexts();
    // Rec.709 in the (R - P2) / P1 form of `Rec709Math`: P = {1/0.45, 1.099, -0.099, 4.5, 0.018}.
    let p = [1.0 / 0.45, 1.099, -0.099, 4.5, 0.018];
    let c = ToneCurve::build_parametric(&cpy2, TYPE_709, &p).unwrap();
    let r = c.reverse(&cpy2).unwrap();
    assert_eq!(r.parametric_type(), -TYPE_709);
    for i in 0..=100 {
        let x = i as f32 / 100.0;
        let y = c.eval_f32(x);
        good_val("709 roundtrip", r.eval_f32(y), x as f64, 1e-4);
    }
    // Built-in types still resolve through the layered chain.
    assert!(ToneCurve::build_gamma(&cpy2, 2.2).is_ok());
}

/// Plug-in evaluators answer -1.0 for types they do not know (C `my_fns` default case).
#[test]
fn unsupported_type_returns_minus_one() {
    let mut p = [0.0f64; 10];
    p[0] = 1.0;
    assert_eq!(SinCos.eval(TYPE_TAN, &p, 0.5), -1.0);
    assert_eq!(Tan.eval(TYPE_SIN, &p, 0.5), -1.0);
    assert_eq!(Rec709.eval(1, &p, 0.5), 0.0);
}
