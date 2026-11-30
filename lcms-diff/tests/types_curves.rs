//! Differential tests for the types-curves unit: the `curv` and `para` tag-type handlers and `DecideCurveType`
//! of `lcms_core::tagtypes::curves` against the static C functions of src/cmstypes.c, reached through the
//! shim TU `c/shim_cmstypes.c`. Bit-exact on every observable: accept/reject, stream position, the decoded
//! table and segment parameters, and the written bytes.
#![allow(non_snake_case)]
extern crate lcms_diff;

use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::{CurveSegment, ToneCurve};
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::sig::TagTypeSig;
use lcms_core::tagtypes::curves::{
    read_curve, read_parametric_curve, write_curve, write_parametric_curve, CurveHandler,
    ParametricCurveHandler,
};
use lcms_core::tagtypes::{curves::decide_curve_type, HandlerCx, TagTypeHandler, TagValue};
use proptest::prelude::*;

/// Layout of the C `cmsCurveSegment` (lcms2.h), as returned by `cmsGetToneCurveSegment`.
#[repr(C)]
#[derive(Clone, Copy)]
struct CSeg {
    x0: f32,
    x1: f32,
    ty: i32,
    params: [f64; 10],
    n_grid: u32,
    sampled: *mut f32,
}

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_curve_read(
        buf: *const u8,
        size: u32,
        para: i32,
        pos: *mut u32,
        nitems: *mut u32,
        ok: *mut i32,
    ) -> *mut c_void;
    fn ref_curve_write(curve: *const c_void, para: i32, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_decide_curve_type(ver: f64, curve: *const c_void) -> u32;

    fn cmsBuildParametricToneCurve(ctx: *mut c_void, ty: i32, p: *const f64) -> *mut c_void;
    fn cmsBuildGamma(ctx: *mut c_void, g: f64) -> *mut c_void;
    fn cmsBuildTabulatedToneCurve16(ctx: *mut c_void, n: u32, v: *const u16) -> *mut c_void;
    fn cmsBuildTabulatedToneCurveFloat(ctx: *mut c_void, n: u32, v: *const f32) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsEvalToneCurve16(c: *const c_void, v: u16) -> u16;
    fn cmsGetToneCurveEstimatedTableEntries(c: *const c_void) -> u32;
    fn cmsGetToneCurveEstimatedTable(c: *const c_void) -> *const u16;
    fn cmsGetToneCurveParametricType(c: *const c_void) -> i32;
    fn cmsIsToneCurveMultisegment(c: *const c_void) -> i32;
    fn cmsGetToneCurveSegment(n: i32, c: *const c_void) -> *const CSeg;
}

/// Owns a C tone curve (null is allowed: `cmsFreeToneCurve(NULL)` is a no-op).
struct OwnedCurve(*mut c_void);
impl Drop for OwnedCurve {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a C constructor or reader and is freed exactly once.
        unsafe { cmsFreeToneCurve(self.0) }
    }
}

fn ctx() -> Context {
    Context::new()
}

/// Everything observable on a tone curve, compared bit for bit with the C curve `c`.
fn compare_curves(r: &ToneCurve, c: *const c_void) {
    // SAFETY: `c` is a live curve owned by the caller; the table has `n` entries; segment pointers are valid
    // until the curve is freed.
    unsafe {
        let n = cmsGetToneCurveEstimatedTableEntries(c);
        assert_eq!(r.estimated_table_entries(), n, "table entries");
        let t = core::slice::from_raw_parts(cmsGetToneCurveEstimatedTable(c), n as usize);
        lcms_diff::assert_bits_eq!(r.estimated_table(), t);
        assert_eq!(r.parametric_type(), cmsGetToneCurveParametricType(c), "parametric type");
        assert_eq!(r.is_multisegment() as i32, cmsIsToneCurveMultisegment(c), "multisegment");
        let mut k = 0;
        loop {
            let s = cmsGetToneCurveSegment(k, c);
            assert_eq!(s.is_null(), r.segment(k).is_none(), "segment {k} presence");
            if s.is_null() {
                break;
            }
            let s = &*s;
            match r.segment(k).unwrap() {
                CurveSegment::Parametric { x0, x1, ty, params } => {
                    assert_eq!(x0.to_bits(), s.x0.to_bits(), "segment {k} x0");
                    assert_eq!(x1.to_bits(), s.x1.to_bits(), "segment {k} x1");
                    assert_eq!(*ty, s.ty, "segment {k} type");
                    // FIDELITY-TEST: C leaves Params past the type's count uninitialised (cmsBuildSegmentedToneCurve
                    // path), so only the parameters the type uses are compared. Float types 6..=9 use 5.
                    let n = match ty.abs() {
                        1 => 1,
                        2 => 3,
                        3 => 4,
                        4 => 5,
                        5 => 7,
                        _ => 5,
                    };
                    for (i, (a, b)) in params.iter().zip(s.params.iter()).take(n).enumerate() {
                        assert_eq!(a.to_bits(), b.to_bits(), "segment {k} param {i}: {a:e} vs {b:e}");
                    }
                }
                CurveSegment::Sampled { x0, x1, .. } => {
                    assert_eq!(x0.to_bits(), s.x0.to_bits(), "sampled segment {k} x0");
                    assert_eq!(x1.to_bits(), s.x1.to_bits(), "sampled segment {k} x1");
                }
            }
            k += 1;
        }
        // Sample the evaluator (the table is already compared bit for bit).
        for v in (0..=u16::MAX).step_by(251).chain([u16::MAX]) {
            assert_eq!(r.eval16(v), cmsEvalToneCurve16(c, v), "eval16({v})");
        }
    }
}

/// Reads with the handler (the public surface) and with C, and compares everything observable.
fn read_case(bytes: &[u8], para: bool) {
    if bytes.is_empty() {
        // An empty memory block cannot be opened in either implementation.
        return;
    }
    let mut c_pos = 0u32;
    let mut c_n = 0u32;
    let mut c_ok = 0i32;
    // SAFETY: `bytes` is valid for `len` bytes for the duration of the call.
    let cp = unsafe {
        ref_curve_read(bytes.as_ptr(), bytes.len() as u32, para as i32, &mut c_pos, &mut c_n, &mut c_ok)
    };
    let c = OwnedCurve(cp);
    assert_ne!(c_ok, -1, "C could not open the block");

    let cx_ctx = ctx();
    let cx = HandlerCx { ctx: &cx_ctx, icc_version: 0x0440_0000 };
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = if para {
        ParametricCurveHandler.read(&cx, &mut io, bytes.len() as u32)
    } else {
        CurveHandler.read(&cx, &mut io, bytes.len() as u32)
    };
    let r = match r {
        Ok((TagValue::Curve(curve), n)) => {
            assert_eq!(n, c_n, "n_items, bytes={bytes:02x?}");
            Some(curve)
        }
        Ok(_) => panic!("handler returned a non-curve value"),
        Err(_) => None,
    };
    assert_eq!(r.is_some(), c_ok == 1, "accept/reject mismatch para={para} bytes={bytes:02x?}");
    assert_eq!(io.tell(), c_pos, "stream position mismatch para={para} bytes={bytes:02x?}");
    if let Some(r) = r {
        compare_curves(&r, c.0);
        // Write-back of a successfully read curve must agree with C too.
        write_both(&r, c.0, para);
    }
}

/// Writes the same curve with the Rust writer and the C writer and compares the bytes and the result.
fn write_both(r: &ToneCurve, c: *const c_void, para: bool) {
    // DIVERGENCE(types-curves): C Type_ParametricCurve_Write reads Segments[0] even for a table-only curve
    // (NULL segment array, a crash). The C writer is never called for such a curve; Rust must refuse it.
    if para && r.segment(0).is_none() {
        let cx_ctx = ctx();
        let mut out_r = MemIo::open_write(64).unwrap();
        assert!(
            write_parametric_curve(&cx_ctx, &mut out_r, r).is_err(),
            "table-only curve must not write as para"
        );
        assert_eq!(out_r.tell(), 0);
        return;
    }
    const CAP: usize = 70_000;
    let mut out_c = vec![0u8; CAP];
    let mut pos_c = 0u32;
    // SAFETY: `out_c` is valid for CAP bytes for the duration of the call.
    let ok_c = unsafe { ref_curve_write(c, para as i32, out_c.as_mut_ptr(), CAP as u32, &mut pos_c) };
    let cx_ctx = ctx();
    let mut out_r = MemIo::open_write(CAP as u32).unwrap();
    let res = if para { write_parametric_curve(&cx_ctx, &mut out_r, r) } else { write_curve(&mut out_r, r) };
    assert_eq!(res.is_ok(), ok_c == 1, "write accept/reject para={para}");
    assert_eq!(out_r.tell(), pos_c, "write position para={para}");
    let n = pos_c as usize;
    lcms_diff::assert_bits_eq!(out_r.data()[..n], out_c[..n]);
}

/// DecideCurveType of the Rust curve against the C decision for the same curve, over several ICC versions.
fn decide_both(r: &TagValue, c: *const c_void) {
    for ver in [2.1f64, 3.9999, 4.0, 4.4, 0.0, -1.0, 5.0, f64::NAN] {
        // SAFETY: `c` is a live curve for the duration of the call.
        let c_sig = unsafe { ref_decide_curve_type(ver, c) };
        assert_eq!(decide_curve_type(ver, r).0, c_sig, "DecideCurveType version {ver}");
    }
}

#[test]
fn curve_names_and_sizes_match() {
    assert_eq!(TagTypeSig::CURVE.0, 0x63757276);
    assert_eq!(TagTypeSig::PARAMETRIC_CURVE.0, 0x70617261);
    assert_eq!(CurveHandler.signature(), TagTypeSig::CURVE);
    assert_eq!(ParametricCurveHandler.signature(), TagTypeSig::PARAMETRIC_CURVE);
}

/// Count values that matter for `curv`: 0, 1, 2..., the 0x7FFF limit, the 32760 table limit and the
/// 0x8000 rejection. Every count from 0 to 0x8000 is read with a short payload.
#[test]
fn curv_exhaustive_count_short_payload() {
    for count in 0..=0x8000u32 {
        let mut b = count.to_be_bytes().to_vec();
        b.extend_from_slice(&[0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xde, 0xf0]);
        read_case(&b, false);
    }
}

/// Every ICC `para` function type, with a full and a truncated parameter block.
#[test]
fn para_exhaustive_type_u16() {
    let params: Vec<u8> = (0..28u8).map(|i| i.wrapping_mul(37).wrapping_add(0x11)).collect();
    for ty in 0..=u16::MAX {
        let mut full = ty.to_be_bytes().to_vec();
        full.extend_from_slice(&[0, 0]);
        full.extend_from_slice(&params);
        read_case(&full, true);
        read_case(&full[..8 + 5], true);
    }
}

fn curv_bytes() -> impl Strategy<Value = Vec<u8>> {
    let counts = prop_oneof![
        Just(0u32),
        Just(1u32),
        Just(2u32),
        Just(3u32),
        Just(0x7ffe),
        Just(0x7fff),
        Just(0x8000),
        Just(32760u32),
        Just(32761u32),
        0u32..40,
        any::<u32>(),
    ];
    (counts, any::<bool>(), prop::collection::vec(any::<u8>(), 0..100), 0usize..8).prop_map(
        |(count, full, payload, cut)| {
            let mut body = payload;
            if full {
                let need = match count {
                    0 => 0,
                    1 => 2,
                    c => c.min(0x8000) as usize * 2,
                };
                let mut i = body.len();
                while body.len() < need {
                    body.push((i as u8).wrapping_mul(29) ^ 0xa5);
                    i += 1;
                }
            }
            let mut b = count.to_be_bytes().to_vec();
            b.extend_from_slice(&body);
            let keep = b.len().saturating_sub(cut);
            b.truncate(keep);
            b
        },
    )
}

fn para_bytes() -> impl Strategy<Value = Vec<u8>> {
    let ty = prop_oneof![0u16..5, 5u16..10, any::<u16>()];
    (ty, any::<u16>(), prop::collection::vec(any::<u8>(), 0..40), 0usize..8).prop_map(
        |(ty, reserved, payload, cut)| {
            let mut b = ty.to_be_bytes().to_vec();
            b.extend_from_slice(&reserved.to_be_bytes());
            b.extend_from_slice(&payload);
            let keep = b.len().saturating_sub(cut);
            b.truncate(keep);
            b
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn curv_read_random(bytes in curv_bytes()) {
        read_case(&bytes, false);
    }

    #[test]
    fn para_read_random(bytes in para_bytes()) {
        read_case(&bytes, true);
    }
}

/// A curve that the C and Rust builders construct with the same arguments.
#[derive(Debug, Clone)]
enum Spec {
    Param { ty: i32, params: [f64; 10] },
    Gamma(f64),
    Table(Vec<u16>),
    TableF32(Vec<f32>),
}

fn fraction() -> impl Strategy<Value = f64> {
    // multiples of 1/131072: exact half steps of the 1/65536 15.16 grid
    (-2_000_000i64..2_000_000).prop_map(|k| k as f64 / 131_072.0)
}

fn spec() -> impl Strategy<Value = Spec> {
    prop_oneof![
        (
            prop_oneof![-5i32..=7, Just(0), Just(1), Just(2), Just(3), Just(4), Just(5)],
            prop::array::uniform10(fraction())
        )
            .prop_map(|(ty, params)| Spec::Param { ty, params }),
        prop_oneof![Just(1.0f64), Just(2.2), Just(0.0039), Just(255.99), Just(0.0), 0.0f64..100.0]
            .prop_map(Spec::Gamma),
        prop::collection::vec(any::<u16>(), 2..300).prop_map(Spec::Table),
        prop::collection::vec(0.0f32..1.0, 2..12).prop_map(Spec::TableF32),
    ]
}

/// Builds the curve in C and in Rust, checks that both succeed or both fail, and compares the results.
fn build_both(s: &Spec) -> Option<(ToneCurve, OwnedCurve)> {
    let cx_ctx = ctx();
    let (rust, c) = match s {
        Spec::Param { ty, params } => {
            // SAFETY: `params` has 10 valid doubles; C copies only the count the type needs.
            let c = unsafe { cmsBuildParametricToneCurve(core::ptr::null_mut(), *ty, params.as_ptr()) };
            (ToneCurve::build_parametric(&cx_ctx, *ty, params), c)
        }
        Spec::Gamma(g) => {
            // SAFETY: plain builder call with the default context.
            let c = unsafe { cmsBuildGamma(core::ptr::null_mut(), *g) };
            (ToneCurve::build_gamma(&cx_ctx, *g), c)
        }
        Spec::Table(v) => {
            // SAFETY: `v` is valid for `len` entries.
            let c =
                unsafe { cmsBuildTabulatedToneCurve16(core::ptr::null_mut(), v.len() as u32, v.as_ptr()) };
            (ToneCurve::build_tabulated16(&cx_ctx, v), c)
        }
        Spec::TableF32(v) => {
            // SAFETY: `v` is valid for `len` entries.
            let c =
                unsafe { cmsBuildTabulatedToneCurveFloat(core::ptr::null_mut(), v.len() as u32, v.as_ptr()) };
            (ToneCurve::build_tabulated_f32(&cx_ctx, v), c)
        }
    };
    let c = OwnedCurve(c);
    match rust {
        Ok(r) => {
            assert!(!c.0.is_null(), "Rust built {s:?} but C returned NULL");
            compare_curves(&r, c.0);
            Some((r, c))
        }
        Err(_) => {
            assert!(c.0.is_null(), "C built {s:?} but Rust returned Err");
            None
        }
    }
}

fn check_spec(s: &Spec) {
    if let Some((r, c)) = build_both(s) {
        // curv and para writers, both on the same curve
        write_both(&r, c.0, false);
        write_both(&r, c.0, true);
        // DecideCurveType over the same curve
        decide_both(&TagValue::Curve(r.clone()), c.0);
        // Duplication (Type_*_Dup = Clone) keeps the bytes
        let dup = CurveHandler.dup(&TagValue::Curve(r.clone()), 1).unwrap();
        if let TagValue::Curve(d) = dup {
            write_both(&d, c.0, false);
        } else {
            panic!("dup changed the variant");
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn build_write_decide_random(s in spec()) {
        check_spec(&s);
    }
}

/// Fixed edge cases: gamma 1.0 (the 2-entry identity), the 8.8 gamma boundaries, 15.16 ties, and the
/// inverted, sampled and table-only curves that must be refused by the parametric writer.
#[test]
fn curve_edge_cases() {
    let edge = [
        Spec::Gamma(1.0),
        Spec::Gamma(2.2),
        Spec::Gamma(0.0039),
        Spec::Gamma(255.99),
        Spec::Gamma(0.0),
        Spec::Param { ty: 1, params: [2.4, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
        Spec::Param { ty: 2, params: [2.4, 0.5, -0.5 / 65536.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
        Spec::Param { ty: 5, params: [2.4, 0.055, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
        Spec::Param { ty: -1, params: [2.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] },
        Spec::Param { ty: 0, params: [0.0; 10] },
        Spec::Param { ty: 6, params: [0.0; 10] },
        Spec::Table(vec![0, 65535]),
        Spec::Table(vec![7; 32760]),
        Spec::Table(vec![7; 32761]),
        Spec::TableF32(vec![0.0, 0.25, 1.0]),
    ];
    for s in &edge {
        check_spec(s);
    }
}

/// The handler's `write` refuses values other than curves, and `read` of `para` with type 0..=4 reads exactly
/// the parameter count of ParamsByType.
#[test]
fn params_by_type_matches_c_read_lengths() {
    use lcms_core::tagtypes::curves::{PARAMS_BY_TYPE_READ, PARAMS_BY_TYPE_WRITE};
    assert_eq!(PARAMS_BY_TYPE_READ, [1, 3, 4, 5, 7]);
    assert_eq!(PARAMS_BY_TYPE_WRITE, [0, 1, 3, 4, 5, 7]);
    let ctx = ctx();
    let cx = HandlerCx { ctx: &ctx, icc_version: 0 };
    assert!(CurveHandler.write(&cx, &mut MemIo::open_write(8).unwrap(), &TagValue::Signature(0), 1).is_err());
    // Reading the type-4 `para` consumes 4 + 7 * 4 bytes exactly.
    let mut b = vec![0, 4, 0, 0];
    b.extend_from_slice(&[0u8; 28]);
    let mut io = MemIo::open_read(&b).unwrap();
    let _ = read_parametric_curve(&ctx, &mut io).unwrap();
    assert_eq!(io.tell(), 32);
    let mut io = MemIo::open_read(&[0, 0, 0, 1, 0x01, 0x00]).unwrap();
    let _ = read_curve(&ctx, &mut io).unwrap();
    assert_eq!(io.tell(), 6);
}
