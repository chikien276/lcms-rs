//! Differential tests for the types-mpe-dispatch unit: `tagtypes::mpe` (`Type_MPE_Read`, `Type_MPE_Write`,
//! `ReadMPEElem`, `SupportedMPEtypes`) against src/cmstypes.c through `ref_mpe_rw` in c/shim_cmstypes.c.
//!
//! Valid payloads are built with the Rust writer from pipelines of curve, matrix and CLUT stages. Each payload
//! (and many mutations and truncations of it) is read by both implementations; acceptance, the stage and
//! channel counts, the stream position after the read and the bytes written back must be identical.
use lcms_core::context::Context;
use lcms_core::gamma::{CurveSegment, ToneCurve};
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::tagtypes::mpe::{read_mpe, write_mpe};
use lcms_core::tagtypes::{HandlerCx, TagValue};
use lcms_diff as _;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_mpe_rw(
        buf: *const u8,
        size: u32,
        start: u32,
        size_of_tag: u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
        n_stages: *mut u32,
        n_in: *mut u32,
        n_out: *mut u32,
        pos_after: *mut u32,
    ) -> i32;
}

const OUT: usize = 1 << 16;

#[derive(Debug, PartialEq)]
struct Res {
    status: i32,
    stages: u32,
    n_in: u32,
    n_out: u32,
    pos: u32,
    bytes: Vec<u8>,
}

fn c_rw(buf: &[u8]) -> Res {
    let mut out = vec![0u8; OUT];
    let (mut len, mut st, mut i, mut o, mut pos) = (0u32, 0u32, 0u32, 0u32, 0u32);
    let status = unsafe {
        ref_mpe_rw(buf.as_ptr(), buf.len() as u32, 8, buf.len() as u32, out.as_mut_ptr(), OUT as u32, &mut len, &mut st, &mut i, &mut o, &mut pos)
    };
    out.truncate(len as usize);
    Res { status, stages: st, n_in: i, n_out: o, pos, bytes: if status == 2 { out } else { vec![] } }
}

fn rust_rw(buf: &[u8]) -> Res {
    let ctx = Context::new();
    let cx = HandlerCx { ctx: &ctx, icc_version: 0x0420_0000 };
    let mut io = MemIo::open_read(buf).unwrap();
    io.seek(8).unwrap();
    let r = read_mpe(&cx, &mut io, buf.len() as u32);
    let pos = io.tell();
    let (v, _) = match r {
        Ok(x) => x,
        Err(_) => return Res { status: 0, stages: 0, n_in: 0, n_out: 0, pos, bytes: vec![] },
    };
    let TagValue::Lut(l) = &v else { panic!() };
    let (stages, n_in, n_out) = (l.stage_count(), l.input_channels(), l.output_channels());
    let mut w = MemIo::open_write(OUT as u32).unwrap();
    w.seek(8).unwrap();
    let ok = write_mpe(&cx, &mut w, &v, 1).is_ok();
    let n = w.tell() as usize;
    Res { status: if ok { 2 } else { 1 }, stages, n_in, n_out, pos, bytes: if ok { w.data()[..n].to_vec() } else { vec![] } }
}

fn curve_stage(ctx: &Context, n: u32, seed: u32) -> Stage {
    let g = ToneCurve::build_segmented(
        ctx,
        &[CurveSegment::Parametric {
            x0: -1e22,
            x1: 0.5,
            ty: 6,
            params: [1.0 + seed as f64 * 0.25, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        }, CurveSegment::Sampled { x0: 0.5, x1: 1e22, points: vec![0.25, 0.5 + seed as f32 * 0.01, 1.0] }],
    )
    .unwrap();
    let v: Vec<ToneCurve> = (0..n).map(|_| g.clone()).collect();
    Stage::alloc_tone_curves(ctx, n, Some(&v)).unwrap()
}

fn matrix_stage(n_in: u32, n_out: u32, off: bool, seed: u32) -> Stage {
    let m: Vec<f64> = (0..n_in * n_out).map(|i| ((i + seed) as f32 * 0.37 - 1.0) as f64).collect();
    let o: Vec<f64> = (0..n_out).map(|i| (i as f32 * 0.5) as f64).collect();
    Stage::alloc_matrix(n_out, n_in, &m, if off { Some(&o) } else { None }).unwrap()
}

fn clut_stage(ctx: &Context, n_in: u32, n_out: u32, g: u32) -> Stage {
    let dims = vec![g; n_in as usize];
    let n = (g.pow(n_in) * n_out) as usize;
    let t: Vec<f32> = (0..n).map(|i| (i as f32 * 0.013).fract()).collect();
    Stage::alloc_clut_float_granular(ctx, &dims, n_in, n_out, Some(&t)).unwrap()
}

fn encode(l: Pipeline) -> Vec<u8> {
    let ctx = Context::new();
    let cx = HandlerCx { ctx: &ctx, icc_version: 0x0420_0000 };
    let mut io = MemIo::open_write(OUT as u32).unwrap();
    io.seek(8).unwrap();
    write_mpe(&cx, &mut io, &TagValue::Lut(l), 1).unwrap();
    let n = io.tell() as usize;
    io.data()[..n].to_vec()
}

fn samples() -> Vec<Vec<u8>> {
    let ctx = Context::new();
    let mut v = Vec::new();
    let mk = |n_in, n_out, stages: Vec<Stage>| {
        let mut l = Pipeline::new(n_in, n_out).unwrap();
        for s in stages {
            l.insert_stage(StageLoc::End, s).unwrap();
        }
        encode(l)
    };
    v.push(mk(3, 3, vec![curve_stage(&ctx, 3, 0), matrix_stage(3, 3, true, 1), curve_stage(&ctx, 3, 2)]));
    v.push(mk(3, 3, vec![matrix_stage(3, 3, false, 3)]));
    v.push(mk(3, 4, vec![curve_stage(&ctx, 3, 1), clut_stage(&ctx, 3, 4, 3), curve_stage(&ctx, 4, 0)]));
    v.push(mk(4, 3, vec![clut_stage(&ctx, 4, 3, 2)]));
    v.push(mk(1, 1, vec![curve_stage(&ctx, 1, 5)]));
    v.push(mk(2, 5, vec![matrix_stage(2, 5, true, 0)]));
    v.push(mk(15, 15, vec![curve_stage(&ctx, 15, 0)]));
    v
}

#[test]
fn valid_payloads_agree() {
    for b in samples() {
        let c = c_rw(&b);
        let r = rust_rw(&b);
        assert_eq!(c.status, 2, "C must accept the sample");
        assert_eq!(r, c);
        assert_eq!(c.bytes, b, "round trip");
    }
}

#[test]
fn every_truncation_agrees() {
    for b in samples().into_iter().take(4) {
        for n in 8..b.len() {
            assert_eq!(rust_rw(&b[..n]), c_rw(&b[..n]), "truncated to {n}");
        }
    }
}

#[test]
fn header_fields_agree() {
    let base = samples().remove(0);
    // input/output channels, element count: all values of interest
    for &(off, vals) in &[(8usize, [0u16, 1, 3, 15, 16, 255, 65535]), (10, [0, 1, 3, 15, 16, 255, 65535])] {
        for &v in &vals {
            let mut b = base.clone();
            b[off..off + 2].copy_from_slice(&v.to_be_bytes());
            assert_eq!(rust_rw(&b), c_rw(&b), "channels at {off} = {v}");
        }
    }
    for cnt in [0u32, 1, 2, 4, 50, 51, 1000, u32::MAX] {
        let mut b = base.clone();
        b[12..16].copy_from_slice(&cnt.to_be_bytes());
        assert_eq!(rust_rw(&b), c_rw(&b), "count {cnt}");
    }
}

#[test]
fn element_signatures_agree() {
    let base = samples().remove(0);
    // first element signature sits after the 3-element directory: 16 + 24 = 40
    for sig in [*b"cvst", *b"matf", *b"clut", *b"bACS", *b"eACS", *b"zzzz", *b"\0\0\0\0", *b"lab2"] {
        let mut b = base.clone();
        b[40..44].copy_from_slice(&sig);
        assert_eq!(rust_rw(&b), c_rw(&b), "sig {:?}", sig);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn mutations_agree(which in 0usize..7, edits in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..4)) {
        let mut b = samples().remove(which);
        for (i, v) in edits {
            let k = i.index(b.len());
            b[k] = v;
        }
        prop_assert_eq!(rust_rw(&b), c_rw(&b));
    }
}
