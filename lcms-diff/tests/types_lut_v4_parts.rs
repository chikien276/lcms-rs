//! Differential tests for the types-lut-v4-parts unit: `tagtypes::lutv4` (`ReadCLUT`, `ReadEmbeddedCurve`,
//! `ReadSetOfCurves`, `WriteSetOfCurves`, `WriteCLUT`) against the static C functions of src/cmstypes.c through
//! the shim TU `c/shim_cmstypes.c`. Bit-exact on acceptance, stream position, decoded tables and written bytes.
use lcms_core::context::Context;
use lcms_core::gamma::{CurveSegment, ToneCurve};
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::lut::{ClutTable, Stage, StageData};
use lcms_core::sig::TagTypeSig;
use lcms_core::tagtypes::lutv4::*;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_v4_embedded_read(buf: *const u8, size: u32, tab: *mut u16, cap: u32, nent: *mut u32, pos: *mut u32) -> i32;
    fn ref_v4_curves_read(
        buf: *const u8,
        size: u32,
        offset: u32,
        n: u32,
        wtype: u32,
        tab: *mut u16,
        cap: u32,
        lens: *mut u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
        wok: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_v4_curves_write(
        wtype: u32,
        n: u32,
        kind: *const i32,
        ptype: *const i32,
        params: *const f64,
        tabs: *const u16,
        ftabs: *const f32,
        lens: *const u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
    fn ref_v4_clut_read(
        buf: *const u8,
        size: u32,
        offset: u32,
        nin: u32,
        nout: u32,
        wprec: u32,
        tab: *mut u16,
        cap: u32,
        nent: *mut u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
        wok: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_v4_clut_write(
        grid: *const u32,
        nin: u32,
        nout: u32,
        tab: *const u16,
        float_clut: u32,
        prec: u32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
}

const OUT: usize = 1 << 16;
const CAP: usize = 1 << 16;

fn rust_write<F: FnOnce(&mut MemIo) -> bool>(f: F) -> (bool, Vec<u8>) {
    let mut io = MemIo::open_write(OUT as u32).unwrap();
    let ok = f(&mut io);
    let n = io.tell() as usize;
    (ok, io.data()[..n].to_vec())
}

fn curve_tables(s: &Stage) -> Vec<Vec<u16>> {
    match s.data() {
        StageData::Curves(c) => c.iter().map(|c| c.estimated_table().to_vec()).collect(),
        _ => panic!("not curves"),
    }
}

fn check_embedded(bytes: &[u8]) {
    if bytes.is_empty() {
        return;
    }
    let mut tab = vec![0u16; CAP];
    let (mut n, mut pos) = (0u32, 0u32);
    let c = unsafe { ref_v4_embedded_read(bytes.as_ptr(), bytes.len() as u32, tab.as_mut_ptr(), CAP as u32, &mut n, &mut pos) };
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = read_embedded_curve(&Context::new(), &mut io);
    assert_eq!(c == 1, r.is_ok(), "embedded acceptance");
    assert_eq!(io.tell(), pos, "embedded position");
    if let Ok(cv) = r {
        assert_eq!(cv.estimated_table_entries(), n);
        lcms_diff::assert_bits_eq!(cv.estimated_table(), &tab[..n as usize]);
    }
}

fn check_set_read(bytes: &[u8], offset: u32, n: u32, wtype: TagTypeSig) {
    if bytes.is_empty() {
        return;
    }
    let mut tab = vec![0u16; CAP];
    let mut lens = [0u32; 32];
    let mut out = vec![0u8; OUT];
    let (mut out_len, mut wok, mut pos) = (0u32, 0u32, 0u32);
    let c = unsafe {
        ref_v4_curves_read(
            bytes.as_ptr(),
            bytes.len() as u32,
            offset,
            n,
            wtype.0,
            tab.as_mut_ptr(),
            CAP as u32,
            lens.as_mut_ptr(),
            out.as_mut_ptr(),
            OUT as u32,
            &mut out_len,
            &mut wok,
            &mut pos,
        )
    };
    let ctx = Context::new();
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = read_set_of_curves(&ctx, &mut io, offset, n);
    assert_eq!(c == 1, r.is_ok(), "set read acceptance");
    assert_eq!(io.tell(), pos, "set read position");
    if let Ok(st) = r {
        let t = curve_tables(&st);
        let mut off = 0usize;
        for (i, tb) in t.iter().enumerate() {
            assert_eq!(tb.len() as u32, lens[i]);
            assert_eq!(tb.as_slice(), &tab[off..off + tb.len()]);
            off += tb.len();
        }
        let (ok, rb) = rust_write(|io| write_set_of_curves(&ctx, io, wtype, &st).is_ok());
        assert_eq!(ok, wok == 1, "rewrite acceptance");
        assert_eq!(rb.as_slice(), &out[..out_len as usize], "rewrite bytes");
    }
}

fn check_clut_read(bytes: &[u8], offset: u32, nin: u32, nout: u32, wprec: u32) {
    if bytes.is_empty() {
        return;
    }
    let mut tab = vec![0u16; CAP];
    let mut out = vec![0u8; OUT];
    let (mut nent, mut out_len, mut wok, mut pos) = (0u32, 0u32, 0u32, 0u32);
    let c = unsafe {
        ref_v4_clut_read(
            bytes.as_ptr(),
            bytes.len() as u32,
            offset,
            nin,
            nout,
            wprec,
            tab.as_mut_ptr(),
            CAP as u32,
            &mut nent,
            out.as_mut_ptr(),
            OUT as u32,
            &mut out_len,
            &mut wok,
            &mut pos,
        )
    };
    let ctx = Context::new();
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = read_clut(&ctx, &mut io, offset, nin, nout);
    assert_eq!(c == 1, r.is_ok(), "clut read acceptance");
    assert_eq!(io.tell(), pos, "clut read position");
    if let Ok(st) = r {
        let StageData::Clut(d) = st.data() else { panic!() };
        let ClutTable::U16(t) = &d.table else { panic!() };
        assert_eq!(d.n_entries, nent);
        assert_eq!(&t[..], &tab[..nent as usize]);
        let (ok, rb) = rust_write(|io| write_clut(&ctx, io, wprec as u8, &st).is_ok());
        assert_eq!(ok, wok == 1, "clut rewrite acceptance");
        assert_eq!(rb.as_slice(), &out[..out_len as usize], "clut rewrite bytes");
    }
}

#[derive(Clone, Debug)]
enum Spec {
    Tab(Vec<u16>),
    Para(i32, [f64; 10]),
    Float(Vec<f32>),
    Seg3(Vec<f32>),
}

fn build_rust(s: &Spec) -> Option<ToneCurve> {
    let ctx = Context::new();
    match s {
        Spec::Tab(t) => ToneCurve::build_tabulated16(&ctx, t).ok(),
        Spec::Para(ty, p) => ToneCurve::build_parametric(&ctx, *ty, &p[..]).ok(),
        Spec::Float(t) => ToneCurve::build_tabulated_f32(&ctx, t).ok(),
        Spec::Seg3(t) => ToneCurve::build_segmented(
            &ctx,
            &[
                CurveSegment::Parametric { x0: -1e22, x1: 0.25, ty: 1, params: { let mut p = [0.0; 10]; p[0] = 2.0; p } },
                CurveSegment::Sampled { x0: 0.25, x1: 0.75, points: t.clone() },
                CurveSegment::Parametric { x0: 0.75, x1: 1e22, ty: 1, params: { let mut p = [0.0; 10]; p[0] = 2.0; p } },
            ],
        )
        .ok(),
    }
}

fn check_set_write(specs: &[Spec], wtype: TagTypeSig) {
    let n = specs.len();
    let (mut kind, mut ptype, mut params) = (vec![], vec![], vec![]);
    let (mut tabs, mut ftabs, mut lens) = (vec![], vec![], vec![]);
    for s in specs {
        match s {
            Spec::Tab(t) => {
                kind.push(0);
                ptype.push(0);
                params.extend_from_slice(&[0.0; 10]);
                tabs.extend_from_slice(t);
                lens.push(t.len() as u32);
            }
            Spec::Para(ty, p) => {
                kind.push(1);
                ptype.push(*ty);
                params.extend_from_slice(p);
                lens.push(0);
            }
            Spec::Float(t) | Spec::Seg3(t) => {
                kind.push(if matches!(s, Spec::Float(_)) { 2 } else { 3 });
                ptype.push(0);
                params.extend_from_slice(&[0.0; 10]);
                ftabs.extend_from_slice(t);
                lens.push(t.len() as u32);
            }
        }
    }
    tabs.push(0);
    ftabs.push(0.0);
    let mut out = vec![0u8; OUT];
    let mut out_len = 0u32;
    let c = unsafe {
        ref_v4_curves_write(
            wtype.0,
            n as u32,
            kind.as_ptr(),
            ptype.as_ptr(),
            params.as_ptr(),
            tabs.as_ptr(),
            ftabs.as_ptr(),
            lens.as_ptr(),
            out.as_mut_ptr(),
            OUT as u32,
            &mut out_len,
        )
    };
    let curves: Option<Vec<ToneCurve>> = specs.iter().map(build_rust).collect();
    let Some(curves) = curves else {
        assert_eq!(c, -1, "curve construction must fail in both");
        return;
    };
    assert_ne!(c, -1, "curve construction must succeed in both");
    let ctx = Context::new();
    let st = Stage::alloc_tone_curves(&ctx, n as u32, Some(&curves)).unwrap();
    let (ok, rb) = rust_write(|io| write_set_of_curves(&ctx, io, wtype, &st).is_ok());
    assert_eq!(ok, c == 1, "set write acceptance");
    if rb.as_slice() != &out[..out_len as usize] { let o=&out[..out_len as usize]; let d: Vec<_> = (0..rb.len().max(o.len())).filter(|&i| rb.get(i)!=o.get(i)).take(8).map(|i| (i, rb.get(i).copied(), o.get(i).copied())).collect(); panic!("set write bytes len {} vs {} diffs {:?}", rb.len(), o.len(), d); }
}

fn check_clut_write(grid: &[u32], nout: u32, tab: &[u16], float_clut: bool, prec: u32) {
    let nin = grid.len() as u32;
    let mut out = vec![0u8; OUT];
    let mut out_len = 0u32;
    let c = unsafe {
        ref_v4_clut_write(
            grid.as_ptr(),
            nin,
            nout,
            tab.as_ptr(),
            float_clut as u32,
            prec,
            out.as_mut_ptr(),
            OUT as u32,
            &mut out_len,
        )
    };
    let ctx = Context::new();
    let mut g = [0u32; 16];
    g[..grid.len()].copy_from_slice(grid);
    let st = if float_clut {
        Stage::alloc_clut_float_granular(&ctx, &g, nin, nout, None)
    } else {
        Stage::alloc_clut_16bit_granular(&ctx, &g, nin, nout, Some(tab))
    };
    let Ok(st) = st else {
        assert_eq!(c, -1);
        return;
    };
    assert_ne!(c, -1);
    let (ok, rb) = rust_write(|io| write_clut(&ctx, io, prec as u8, &st).is_ok());
    assert_eq!(ok, c == 1, "clut write acceptance");
    assert_eq!(rb.as_slice(), &out[..out_len as usize], "clut write bytes");
}

fn spec_strategy() -> impl Strategy<Value = Spec> {
    prop_oneof![
        proptest::collection::vec(any::<u16>(), 2..64).prop_map(Spec::Tab),
        Just(Spec::Tab(vec![0, 65535])),
        Just(Spec::Tab(vec![])),
        (1i32..=5, proptest::collection::vec(0.1f64..3.0, 7)).prop_map(|(t, v)| {
            let mut p = [0.0; 10];
            p[..7].copy_from_slice(&v);
            Spec::Para(t, p)
        }),
        (-5i32..=-1, proptest::collection::vec(0.5f64..3.0, 7)).prop_map(|(t, v)| {
            let mut p = [0.0; 10];
            p[..7].copy_from_slice(&v);
            Spec::Para(t, p)
        }),
        (6i32..=8).prop_map(|t| Spec::Para(t, [1.0; 10])),
        proptest::collection::vec(0.0f32..1.0, 2..40).prop_map(Spec::Float),
        proptest::collection::vec(0.0f32..1.0, 2..40).prop_map(Spec::Seg3),
    ]
}

fn wtype_strategy() -> impl Strategy<Value = TagTypeSig> {
    prop_oneof![
        Just(TagTypeSig::CURVE),
        Just(TagTypeSig::PARAMETRIC_CURVE),
        Just(TagTypeSig::PARAMETRIC_CURVE),
        Just(TagTypeSig(0x58585858)),
    ]
}

/// Bytes of a valid CLUT block: grid[16], precision, 3 pad, data.
fn clut_bytes(grid: &[u8], prec: u8, data: &[u8]) -> Vec<u8> {
    let mut v = vec![0u8; 16];
    v[..grid.len()].copy_from_slice(grid);
    v.extend_from_slice(&[prec, 0, 0, 0]);
    v.extend_from_slice(data);
    v
}

#[test]
fn embedded_basic() {
    // curv count 0 / gamma / table / para / unknown / truncated
    let mut b = b"curv\0\0\0\0".to_vec();
    b.extend_from_slice(&[0, 0, 0, 0]);
    check_embedded(&b);
    let mut b = b"curv\0\0\0\0".to_vec();
    b.extend_from_slice(&[0, 0, 0, 1, 2, 51]);
    check_embedded(&b);
    let mut b = b"curv\0\0\0\0".to_vec();
    b.extend_from_slice(&[0, 0, 0, 3, 0, 0, 0x80, 0, 0xFF, 0xFF]);
    check_embedded(&b);
    check_embedded(&b[..b.len() - 1]);
    let mut b = b"para\0\0\0\0".to_vec();
    b.extend_from_slice(&[0, 3, 0, 0]);
    for v in [0x20000u32, 0x10000, 0, 0x8000, 0] {
        b.extend_from_slice(&v.to_be_bytes());
    }
    check_embedded(&b);
    b[9] = 9;
    check_embedded(&b);
    check_embedded(b"xxxx\0\0\0\0\0\0\0\0");
    check_embedded(b"cur");
}

#[test]
fn clut_basic() {
    let data16: Vec<u8> = (0..2 * 27 * 3).map(|i| (i * 7) as u8).collect();
    let b = clut_bytes(&[3, 3, 3], 2, &data16);
    for wprec in [1, 2, 3] {
        check_clut_read(&b, 0, 3, 3, wprec);
    }
    check_clut_read(&b[..b.len() - 1], 0, 3, 3, 2);
    let data8: Vec<u8> = (0..27 * 3).map(|i| (i * 5) as u8).collect();
    let b8 = clut_bytes(&[3, 3, 3], 1, &data8);
    check_clut_read(&b8, 0, 3, 3, 1);
    check_clut_read(&b8, 0, 3, 3, 2);
    // precision 3, grid point 1, grid point 0 on a used dimension, offset past end
    check_clut_read(&clut_bytes(&[3, 3, 3], 3, &data16), 0, 3, 3, 2);
    check_clut_read(&clut_bytes(&[3, 1, 3], 2, &data16), 0, 3, 3, 2);
    check_clut_read(&clut_bytes(&[3, 0, 3], 2, &data16), 0, 3, 3, 2);
    check_clut_read(&b, 100000, 3, 3, 2);
    // offset in the middle of a larger buffer
    let mut big = vec![0xAAu8; 10];
    big.extend_from_slice(&b);
    check_clut_read(&big, 10, 3, 3, 2);
    // 1 input channel with grid 2, and more than 15 channels
    check_clut_read(&clut_bytes(&[2], 2, &[0, 1, 2, 3, 4, 5]), 0, 1, 3, 1);
    check_clut_read(&b, 0, 16, 3, 2);
    check_clut_read(&b, 0, 0, 3, 2);
}

#[test]
fn clut_write_basic() {
    let tab: Vec<u16> = (0..27 * 3).map(|i| (i * 701) as u16).collect();
    for prec in [0, 1, 2, 3] {
        check_clut_write(&[3, 3, 3], 3, &tab, false, prec);
        check_clut_write(&[3, 3, 3], 3, &tab, true, prec);
    }
    // grid sizes above 255 truncate to u8
    let tab: Vec<u16> = vec![7; 300];
    check_clut_write(&[300], 1, &tab, false, 2);
    check_clut_write(&[300], 1, &tab, false, 1);
    // alignment with odd entry counts at 8 bits
    let tab: Vec<u16> = (0..15).map(|i| i * 4000).collect();
    check_clut_write(&[5], 3, &tab, false, 1);
}

#[test]
fn set_write_basic() {
    let ty = TagTypeSig::PARAMETRIC_CURVE;
    check_set_write(&[Spec::Tab(vec![0, 65535])], ty);
    check_set_write(&[Spec::Para(1, [2.4; 10]), Spec::Para(-1, [2.4; 10]), Spec::Tab(vec![1, 2, 3])], ty);
    check_set_write(&[Spec::Para(1, [2.4; 10]), Spec::Para(4, [1.0; 10])], TagTypeSig::CURVE);
    check_set_write(&[Spec::Float(vec![0.0, 0.5, 1.0]), Spec::Seg3(vec![0.1, 0.2, 0.3])], ty);
    check_set_write(&[Spec::Tab(vec![0, 1]), Spec::Tab(vec![0, 1, 2])], TagTypeSig(0x41424344));
    check_set_write(&[Spec::Para(1, [2.4; 10])], TagTypeSig(0x41424344));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    #[test]
    fn embedded_random(bytes in proptest::collection::vec(any::<u8>(), 0..64), pick in 0u8..3) {
        let mut b = match pick { 0 => b"curv\0\0\0\0".to_vec(), 1 => b"para\0\0\0\0".to_vec(), _ => vec![] };
        b.extend_from_slice(&bytes);
        check_embedded(&b);
    }

    #[test]
    fn set_roundtrip(specs in proptest::collection::vec(spec_strategy(), 1..5), wtype in wtype_strategy(),
                     wtype2 in wtype_strategy()) {
        check_set_write(&specs, wtype);
        // Write with Rust, then read with both and rewrite.
        let curves: Option<Vec<ToneCurve>> = specs.iter().map(build_rust).collect();
        if let Some(curves) = curves {
            let ctx = Context::new();
            let st = Stage::alloc_tone_curves(&ctx, curves.len() as u32, Some(&curves)).unwrap();
            let (ok, mut bytes) = rust_write(|io| write_set_of_curves(&ctx, io, wtype, &st).is_ok());
            if ok {
                let mut padded = vec![0xEEu8; 8];
                padded.append(&mut bytes);
                check_set_read(&padded, 8, curves.len() as u32, wtype2);
                check_set_read(&padded[..padded.len() - 1], 8, curves.len() as u32, wtype2);
            }
        }
    }

    #[test]
    fn set_read_random(bytes in proptest::collection::vec(any::<u8>(), 0..80), n in 0u32..20, off in 0u32..8,
                       pick in 0u8..3) {
        let mut b = vec![];
        if pick > 0 {
            for _ in 0..n.min(3) {
                b.extend_from_slice(if pick == 1 { b"curv\0\0\0\0" } else { b"para\0\0\0\0" });
                b.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
        b.extend_from_slice(&bytes);
        check_set_read(&b, off, n, TagTypeSig::PARAMETRIC_CURVE);
    }

    #[test]
    fn clut_roundtrip(grid in proptest::collection::vec(0u8..6, 1..5), nout in 1u32..5, prec in 0u8..4,
                      wprec in 0u32..4, data in proptest::collection::vec(any::<u8>(), 0..2000),
                      trunc in 0usize..3) {
        let b = clut_bytes(&grid, prec, &data);
        let b = &b[..b.len() - trunc.min(b.len())];
        check_clut_read(b, 0, grid.len() as u32, nout, wprec);
    }

    #[test]
    fn clut_read_random(bytes in proptest::collection::vec(any::<u8>(), 0..120), nin in 0u32..5, nout in 0u32..5,
                        wprec in 0u32..4) {
        check_clut_read(&bytes, 0, nin, nout, wprec);
    }

    #[test]
    fn clut_write_random(grid in proptest::collection::vec(0u32..8, 1..5), nout in 1u32..5, prec in 0u32..4,
                         seed in any::<u16>(), fl in any::<bool>()) {
        let n: u32 = grid.iter().product::<u32>() * nout;
        let tab: Vec<u16> = (0..n.max(1)).map(|i| (i as u16).wrapping_mul(seed | 1)).collect();
        check_clut_write(&grid, nout, &tab, fl && seed % 4 == 0, prec);
    }
}
