//! Differential tests for types-mpe-curves: `cvst` element read/write and embedded segmented curves
//! against `Type_MPEcurve_Read/Write` and `WriteSegmentedCurve` in the shim TU `c/shim_cmstypes.c`.
#![allow(non_snake_case)]
extern crate lcms_diff;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::lut::StageData;
use lcms_core::tagtypes::mpe_curves::*;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_mpec_stage(
        buf: *const u8,
        size: u32,
        start: u32,
        wout: *mut u8,
        woutsize: u32,
        wlen: *mut u32,
        pos: *mut u32,
        nchan: *mut u32,
        nitems: *mut u32,
        tab: *mut u16,
        ntab: *mut u32,
        xs: *const f32,
        nx: u32,
        ev: *mut f32,
    ) -> i32;
    fn ref_mpec_write_param(ty: i32, params: *const f64, out: *mut u8, outsize: u32, wlen: *mut u32) -> i32;
}

const XS: [f32; 12] = [-1.0, 0.0, 1e-6, 0.1, 0.25, 0.3333, 0.5, 0.75, 0.9, 1.0, 1.5, 1e22];

#[derive(Debug, Clone)]
enum Seg {
    F(u16, Vec<f32>),
    S(Vec<f32>),
}

fn curve_bytes(breaks: &[f32], segs: &[Seg]) -> Vec<u8> {
    let mut b = Vec::new();
    let u32b = |b: &mut Vec<u8>, v: u32| b.extend_from_slice(&v.to_be_bytes());
    let u16b = |b: &mut Vec<u8>, v: u16| b.extend_from_slice(&v.to_be_bytes());
    u32b(&mut b, 0x63757266);
    u32b(&mut b, 0);
    u16b(&mut b, segs.len() as u16);
    u16b(&mut b, 0);
    for f in breaks {
        u32b(&mut b, f.to_bits());
    }
    for s in segs {
        match s {
            Seg::F(t, p) => {
                u32b(&mut b, 0x70617266);
                u32b(&mut b, 0);
                u16b(&mut b, *t);
                u16b(&mut b, 0);
                for f in p {
                    u32b(&mut b, f.to_bits());
                }
            }
            Seg::S(p) => {
                u32b(&mut b, 0x73616D66);
                u32b(&mut b, 0);
                u32b(&mut b, p.len() as u32);
                for f in p {
                    u32b(&mut b, f.to_bits());
                }
            }
        }
    }
    b
}

/// 8 byte base + header + directory + curves
fn element_bytes(chans: u16, curves: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0u8; 8];
    b.extend_from_slice(&chans.to_be_bytes());
    b.extend_from_slice(&chans.to_be_bytes());
    let mut off = 12 + curves.len() as u32 * 8;
    for c in curves {
        b.extend_from_slice(&off.to_be_bytes());
        b.extend_from_slice(&(c.len() as u32).to_be_bytes());
        off += c.len() as u32;
    }
    for c in curves {
        b.extend_from_slice(c);
    }
    b
}

type Outcome = Option<(Vec<Vec<u16>>, Vec<Vec<u32>>, Option<Vec<u8>>, u32)>;

fn run_c(bytes: &[u8]) -> (i32, u32, Outcome) {
    let mut wout = vec![0u8; 1 << 16];
    let (mut wlen, mut pos, mut nchan, mut nitems) = (0u32, 0u32, 0u32, 0u32);
    let mut tab = vec![0u16; 4 * 4096];
    let mut ntab = [0u32; 4];
    let mut ev = vec![0f32; 4 * XS.len()];
    let r = unsafe {
        ref_mpec_stage(
            bytes.as_ptr(),
            bytes.len() as u32,
            8,
            wout.as_mut_ptr(),
            wout.len() as u32,
            &mut wlen,
            &mut pos,
            &mut nchan,
            &mut nitems,
            tab.as_mut_ptr(),
            ntab.as_mut_ptr(),
            XS.as_ptr(),
            XS.len() as u32,
            ev.as_mut_ptr(),
        )
    };
    if r <= 0 {
        return (r, pos, None);
    }
    let n = (nchan as usize).min(4);
    let tabs = (0..n).map(|c| tab[c * 4096..c * 4096 + (ntab[c] as usize).min(4096)].to_vec()).collect();
    let evs =
        (0..n).map(|c| ev[c * XS.len()..(c + 1) * XS.len()].iter().map(|f| f.to_bits()).collect()).collect();
    let w = if r == 1 { Some(wout[8..wlen as usize].to_vec()) } else { None };
    (r, pos, Some((tabs, evs, w, nitems)))
}

fn run_rust(bytes: &[u8]) -> (i32, u32, Outcome) {
    let ctx = Context::new();
    let mut io = MemIo::open_read(bytes).unwrap();
    io.seek(8).unwrap();
    let res = read_mpe_curve_stage(&ctx, &mut io, bytes.len() as u32);
    let pos = io.tell();
    let s = match res {
        Ok(s) => s,
        Err(_) => return (0, pos, None),
    };
    let curves = match &s.data {
        StageData::Curves(c) => c,
        _ => unreachable!(),
    };
    let n = curves.len().min(4);
    let tabs = (0..n).map(|c| curves[c].table16().to_vec()).collect();
    let evs = (0..n).map(|c| XS.iter().map(|&x| curves[c].eval_f32(x).to_bits()).collect()).collect();
    let mut w = MemIo::open_write(1 << 16).unwrap();
    w.seek(8).unwrap();
    let (r, wb) = match write_mpe_curve_stage(&mut w, &s) {
        Ok(()) => (1, Some(w.data()[8..w.tell() as usize].to_vec())),
        Err(_) => (2, None),
    };
    (r, pos, Some((tabs, evs, wb, 1)))
}

fn compare(bytes: &[u8]) -> i32 {
    let c = run_c(bytes);
    let r = run_rust(bytes);
    assert_eq!(c.0.max(0) != 0, r.0 != 0, "ok flag");
    if c.0 > 0 {
        assert_eq!(c, r);
    }
    c.0
}

fn simple_formula() -> Seg {
    Seg::F(0, vec![2.2, 1.0, 0.0, 0.0])
}

#[test]
fn gamma_three_segments_with_sampled_middle() {
    let c = curve_bytes(
        &[0.25, 0.75],
        &[simple_formula(), Seg::S(vec![0.3, 0.5, 0.6, 0.7, 0.9]), Seg::F(1, vec![1.0, 1.0, 0.0, 0.1, 0.0])],
    );
    assert_eq!(compare(&element_bytes(1, &[c])), 1);
}

#[test]
fn three_channels_and_all_formula_types() {
    let mk = |t: u16, n: usize| {
        curve_bytes(&[], &[Seg::F(t, vec![1.8, 0.9, 0.05, 0.3, 0.04, 0.01][..n].to_vec())])
    };
    assert_eq!(compare(&element_bytes(3, &[mk(0, 4), mk(1, 5), mk(2, 5)])), 1);
}

#[test]
fn sampled_first_and_last_segments_stale_table() {
    let c = curve_bytes(
        &[0.0, 1.0],
        &[Seg::S(vec![0.1, 0.2]), Seg::S(vec![0.4, 0.8, 0.9]), Seg::S(vec![1.0, 2.0])],
    );
    assert_eq!(compare(&element_bytes(1, &[c])), 1);
}

#[test]
fn error_cases_match_c() {
    // channel mismatch
    let mut b = element_bytes(1, &[curve_bytes(&[], &[simple_formula()])]);
    b[11] = 2;
    compare(&b);
    // bad formula type
    compare(&element_bytes(1, &[curve_bytes(&[], &[Seg::F(3, vec![1.0; 5])])]));
    // zero segments
    let mut c = curve_bytes(&[], &[simple_formula()]);
    c[8] = 0;
    c[9] = 0;
    compare(&element_bytes(1, &[c]));
    // zero channels
    compare(&element_bytes(0, &[]));
    // NaN / subnormal / huge floats
    for bad in [f32::NAN, f32::INFINITY, f32::from_bits(1), 1e21f32] {
        compare(&element_bytes(1, &[curve_bytes(&[], &[Seg::F(0, vec![bad, 1.0, 0.0, 0.0])])]));
        compare(&element_bytes(1, &[curve_bytes(&[bad], &[simple_formula(), simple_formula()])]));
    }
    // wrong signature, truncated data, unknown segment type
    let mut c = curve_bytes(&[], &[simple_formula()]);
    c[0] = b'x';
    compare(&element_bytes(1, &[c]));
    let full = element_bytes(1, &[curve_bytes(&[0.5], &[simple_formula(), Seg::S(vec![0.5, 0.6])])]);
    for cut in 0..full.len() {
        compare(&full[..cut.max(8)]);
    }
    let mut c = curve_bytes(&[], &[simple_formula()]);
    c[12] = b'z';
    compare(&element_bytes(1, &[c]));
    // huge sampled count
    let mut c = curve_bytes(&[], &[Seg::S(vec![0.5])]);
    c[16..20].copy_from_slice(&0x7fff_ffffu32.to_be_bytes());
    compare(&element_bytes(1, &[c]));
}

#[test]
fn write_parametric_curves_match_c() {
    let ctx = Context::new();
    for ty in -10..=11 {
        for params in [
            [2.2, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [1.5, 0.9, 0.05, 0.3, 0.04, 0.01, 0.2, 0.0, 0.0, 0.0],
        ] {
            let mut out = vec![0u8; 4096];
            let mut wlen = 0u32;
            let r = unsafe { ref_mpec_write_param(ty, params.as_ptr(), out.as_mut_ptr(), 4096, &mut wlen) };
            let g = ToneCurve::build_parametric(&ctx, ty, &params);
            if r == -1 {
                assert!(g.is_err(), "type {ty}");
                continue;
            }
            let g = g.unwrap();
            let mut io = MemIo::open_write(4096).unwrap();
            let rr = write_segmented_curve(&mut io, &g);
            assert_eq!(rr.is_ok(), r == 1, "type {ty}");
            if r == 1 {
                assert_eq!(io.data()[..io.tell() as usize], out[..wlen as usize], "type {ty}");
            }
        }
    }
}

fn seg_strategy() -> impl Strategy<Value = Seg> {
    let fl = || prop_oneof![Just(0.0f32), -4.0f32..4.0, 0.0f32..1.0];
    prop_oneof![
        (0u16..3, proptest::collection::vec(fl(), 5)).prop_map(|(t, p)| {
            let n = if t == 0 { 4 } else { 5 };
            Seg::F(t, p[..n].to_vec())
        }),
        proptest::collection::vec(0.0f32..1.0, 1..24).prop_map(Seg::S),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn random_curve_sets(
        nsegs in 1usize..5,
        segs in proptest::collection::vec(seg_strategy(), 4),
        breaks in proptest::collection::vec(0.0f32..1.0, 3),
        chans in 1u16..4,
    ) {
        let mut br = breaks[..nsegs - 1].to_vec();
        br.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let c = curve_bytes(&br, &segs[..nsegs]);
        let curves: Vec<Vec<u8>> = (0..chans).map(|_| c.clone()).collect();
        compare(&element_bytes(chans, &curves));
    }
}
