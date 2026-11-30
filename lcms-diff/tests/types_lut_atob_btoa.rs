//! Differential tests for the types-lut-atob-btoa unit: `tagtypes::lutv4` (`mAB ` / `mBA `) against
//! `Type_LUTA2B_*` / `Type_LUTB2A_*` of src/cmstypes.c through the shim TU `c/shim_cmstypes.c`.
extern crate lcms_diff;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::tagtypes::lutv4::*;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_ab_read(
        is_b2a: i32,
        buf: *const u8,
        size: u32,
        info: *mut u32,
        pos: *mut u32,
        n_eval: u32,
        ins: *const u16,
        outs: *mut u16,
        wbuf: *mut u8,
        wsize: u32,
        wlen: *mut u32,
        wok: *mut i32,
    ) -> i32;
    fn ref_ab_write(
        is_b2a: i32,
        pnin: u32,
        pnout: u32,
        ns: u32,
        kinds: *const u32,
        nins: *const u32,
        nouts: *const u32,
        ent: u32,
        grid: u32,
        pool: *const u16,
        mats: *const f64,
        save8: i32,
        float_clut: i32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
}

const WBUF: usize = 1 << 20;
const NEVAL: usize = 6;
const BASE: [u8; 8] = [b'm', b'A', b'B', b' ', 0, 0, 0, 0];

fn write_rust(b2a: bool, lut: &Pipeline) -> (bool, Vec<u8>) {
    let ctx = Context::new();
    let mut io = MemIo::open_write(WBUF as u32).unwrap();
    io.write(&BASE).unwrap();
    let r = if b2a { type_lut_b2a_write(&ctx, &mut io, lut) } else { type_lut_a2b_write(&ctx, &mut io, lut) };
    let n = io.tell() as usize;
    (r.is_ok(), io.data()[..n].to_vec())
}

/// Reads `bytes` (payload after the 8-byte base) with both implementations and compares everything observable.
fn check_read(b2a: bool, bytes: &[u8], seed: &[u16]) {
    let mut full = BASE.to_vec();
    full.extend_from_slice(bytes);
    let mut ins = vec![0u16; NEVAL * 16];
    for (i, v) in ins.iter_mut().enumerate() {
        *v = seed[i % seed.len()].wrapping_mul(i as u16 | 1);
    }
    ins[..16].fill(0);
    ins[16..32].fill(0xffff);
    let mut outs = vec![0u16; NEVAL * 16];
    let mut info = [0u32; 4];
    let (mut pos, mut wlen, mut wok) = (0u32, 0u32, 0i32);
    let mut wbuf = vec![0u8; WBUF];
    let c = unsafe {
        ref_ab_read(
            b2a as i32,
            full.as_ptr(),
            full.len() as u32,
            info.as_mut_ptr(),
            &mut pos,
            NEVAL as u32,
            ins.as_ptr(),
            outs.as_mut_ptr(),
            wbuf.as_mut_ptr(),
            WBUF as u32,
            &mut wlen,
            &mut wok,
        )
    };
    assert!(c >= 0);
    let ctx = Context::new();
    let mut io = MemIo::open_read(&full).unwrap();
    io.seek(8).unwrap();
    let r = if b2a {
        type_lut_b2a_read(&ctx, &mut io, full.len() as u32)
    } else {
        type_lut_a2b_read(&ctx, &mut io, full.len() as u32)
    };
    assert_eq!(c == 1, r.is_ok(), "read acceptance b2a={b2a} head={:?}", &bytes[..bytes.len().min(24)]);
    if r.is_ok() {
        assert_eq!(io.tell(), pos, "position after read");
    }
    let Ok(lut) = r else { return };
    assert_eq!(lut.input_channels(), info[0]);
    assert_eq!(lut.output_channels(), info[1]);
    assert_eq!(lut.stage_count(), info[2]);
    let skip_eval = info[2] == 0 && info[0] != info[1];
    if !skip_eval {
        for e in 0..NEVAL {
            let mut o = [0u16; 16];
            lut.eval16(&ins[e * 16..e * 16 + 16], &mut o);
            assert_eq!(&o[..], &outs[e * 16..e * 16 + 16], "eval {e}");
        }
    }
    let (ok, wb) = write_rust(b2a, &lut);
    assert_eq!(ok, wok == 1, "rewrite acceptance");
    if ok {
        assert_eq!(wb.len() as u32, wlen, "rewrite length");
        assert_eq!(&wb[..], &wbuf[..wlen as usize], "rewrite bytes");
    }
}

/// One stage of a test pipeline. kinds: 0 tabulated curves, 1 matrix + offsets, 2 CLUT, 3 parametric, 4 matrix.
#[derive(Debug, Clone)]
struct Spec {
    b2a: bool,
    pnin: u32,
    pnout: u32,
    kinds: Vec<u32>,
    nins: Vec<u32>,
    nouts: Vec<u32>,
    ent: u32,
    grid: u32,
    pool: Vec<u16>,
    mats: Vec<f64>,
    save8: bool,
}

fn build_rust(s: &Spec) -> Pipeline {
    let ctx = Context::new();
    let mut lut = Pipeline::new(s.pnin, s.pnout).unwrap();
    let mut pp = 0usize;
    let mut mp = 0usize;
    for i in 0..s.kinds.len() {
        let st = match s.kinds[i] {
            0 | 3 => {
                let n = s.nins[i];
                let mut cs = Vec::new();
                for c in 0..n {
                    if s.kinds[i] == 0 {
                        let t = &s.pool[pp..pp + s.ent as usize];
                        pp += s.ent as usize;
                        cs.push(ToneCurve::build_tabulated16(&ctx, t).unwrap());
                    } else {
                        cs.push(ToneCurve::build_parametric(&ctx, 1, &[1.0 + 0.25 * (c + 1) as f64]).unwrap());
                    }
                }
                Stage::alloc_tone_curves(&ctx, n, Some(&cs)).unwrap()
            }
            1 | 4 => {
                let m = &s.mats[mp..mp + 12];
                mp += 12;
                Stage::alloc_matrix(3, 3, &m[..9], if s.kinds[i] == 1 { Some(&m[9..12]) } else { None }).unwrap()
            }
            _ => {
                let (nin, nout) = (s.nins[i], s.nouts[i]);
                let n = nout * s.grid.pow(nin);
                let t = &s.pool[pp..pp + n as usize];
                pp += n as usize;
                Stage::alloc_clut_16bit(&ctx, s.grid, nin, nout, Some(t)).unwrap()
            }
        };
        let _ = lut.insert_stage(StageLoc::End, st);
    }
    lut.set_save_as_8bits(s.save8);
    lut
}

fn check_write(s: &Spec) {
    let lut = build_rust(s);
    let (rok, rb) = write_rust(s.b2a, &lut);
    let mut out = vec![0u8; WBUF];
    let mut len = 0u32;
    let c = unsafe {
        ref_ab_write(
            s.b2a as i32,
            s.pnin,
            s.pnout,
            s.kinds.len() as u32,
            s.kinds.as_ptr(),
            s.nins.as_ptr(),
            s.nouts.as_ptr(),
            s.ent,
            s.grid,
            s.pool.as_ptr(),
            s.mats.as_ptr(),
            s.save8 as i32,
            0,
            out.as_mut_ptr(),
            WBUF as u32,
            &mut len,
        )
    };
    assert!(c >= 0);
    assert_eq!(rok, c == 1, "write acceptance {s:?}");
    if rok {
        assert_eq!(rb.len() as u32, len, "write length");
        assert_eq!(&rb[..], &out[..len as usize], "write bytes {s:?}");
        // Round trip through both readers.
        check_read(s.b2a, &rb[8..], &[7, 1000, 40000]);
    }
}

#[derive(Debug, Clone)]
struct Raw {
    b2a: bool,
    layout: u8,
    c1: u32,
    c2: u32,
    ent: u32,
    grid: u32,
    save8: bool,
    data: Vec<u16>,
    mats: Vec<f64>,
}

fn make_spec(r: &Raw) -> Spec {
    // layout: 0..4 valid shapes of the direction, 5.. arbitrary 3-channel lists (mostly not suitable).
    let b2a = r.b2a;
    let (c1, c2) = (r.c1, r.c2);
    let (kinds, nins, nouts, pnin, pnout): (Vec<u32>, Vec<u32>, Vec<u32>, u32, u32) = match (r.layout % 9, b2a) {
        (0, _) => (vec![r.layout as u32 % 2 * 3], vec![c1], vec![c1], c1, c1),
        (1, false) => (vec![0, 1, 3], vec![3, 3, 3], vec![3, 3, 3], 3, 3),
        (1, true) => (vec![3, 4, 0], vec![3, 3, 3], vec![3, 3, 3], 3, 3),
        (2, false) => (vec![0, 2, 3], vec![c1, c1, c2], vec![c1, c2, c2], c1, c2),
        (2, true) => (vec![3, 2, 0], vec![c1, c1, c2], vec![c1, c2, c2], c1, c2),
        (3, false) => (vec![0, 2, 3, 1, 0], vec![c1, c1, 3, 3, 3], vec![c1, 3, 3, 3, 3], c1, 3),
        (3, true) => (vec![0, 4, 3, 2, 3], vec![3, 3, 3, 3, 3], vec![3, 3, 3, 3, c2], 3, c2),
        (4, _) => (vec![], vec![], vec![], c1, c1),
        // Not suitable: wrong order or extra stages (3 channels everywhere).
        (5, _) => (vec![1], vec![3], vec![3], 3, 3),
        (6, _) => (vec![2, 0], vec![3, 3], vec![3, 3], 3, 3),
        (7, _) => (vec![0, 0, 0], vec![3, 3, 3], vec![3, 3, 3], 3, 3),
        _ => (vec![0, 2, 0, 1, 0, 3], vec![3; 6], vec![3; 6], 3, 3),
    };
    // The channel counts of the C pipeline must chain; layout 3 A2B with c1 != 3 chains c1 -> 3.
    let mut pool = Vec::new();
    let mut need = 0usize;
    for i in 0..kinds.len() {
        match kinds[i] {
            0 => need += (nins[i] * r.ent) as usize,
            2 => need += (nouts[i] * r.grid.pow(nins[i])) as usize,
            _ => {}
        }
    }
    for i in 0..need {
        pool.push(r.data[i % r.data.len()].wrapping_add((i as u16).wrapping_mul(31)));
    }
    let mut mats = r.mats.clone();
    mats.resize(12 * 8, 0.5);
    Spec { b2a, pnin, pnout, kinds, nins, nouts, ent: r.ent, grid: r.grid, pool, mats, save8: r.save8, }
}

fn raw_strategy() -> impl Strategy<Value = Raw> {
    (
        any::<bool>(),
        0u8..9,
        1u32..=4,
        1u32..=4,
        prop_oneof![Just(2u32), Just(3), Just(17), Just(256)],
        2u32..=4,
        any::<bool>(),
        prop::collection::vec(any::<u16>(), 1..64),
        prop::collection::vec(-8.0f64..8.0, 12..24),
    )
        .prop_map(|(b2a, layout, c1, c2, ent, grid, save8, data, mats)| Raw {
            b2a,
            layout,
            c1,
            c2,
            ent,
            grid,
            save8,
            data,
            mats,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(4000))]

    #[test]
    fn write_matches_c(r in raw_strategy()) {
        // Layout 3 chains need the CLUT output to be 3 channels in A2B and the input to be 3 in B2A.
        let s = make_spec(&r);
        check_write(&s);
    }
}

#[test]
fn write_exhaustive_layouts() {
    for b2a in [false, true] {
        for layout in 0..9u8 {
            for save8 in [false, true] {
                let r = Raw {
                    b2a,
                    layout,
                    c1: 3,
                    c2: 4,
                    ent: 17,
                    grid: 3,
                    save8,
                    data: vec![1, 2, 3, 40000, 65535],
                    mats: vec![0.25; 12],
                };
                check_write(&make_spec(&r));
                let r = Raw { c1: 1, c2: 1, ..r };
                check_write(&make_spec(&r));
            }
        }
    }
}

/// A valid tag built by the Rust writer, then structurally mutated.
fn base_tags() -> Vec<(bool, Vec<u8>)> {
    let mut v = Vec::new();
    for b2a in [false, true] {
        for layout in [0u8, 1, 2, 3] {
            for (c1, c2) in [(3u32, 3u32), (4, 3), (3, 4), (1, 2)] {
                let r = Raw {
                    b2a,
                    layout,
                    c1,
                    c2,
                    ent: 17,
                    grid: 3,
                    save8: layout == 2,
                    data: vec![5, 700, 33000, 65000, 12],
                    mats: vec![0.5, 0.25, -1.0, 2.0, 0.0, 1.0, 0.1, 0.2, 0.3, 0.01, 0.02, -0.5],
                };
                let s = make_spec(&r);
                let (ok, b) = write_rust(b2a, &build_rust(&s));
                if ok {
                    v.push((b2a, b[8..].to_vec()));
                }
            }
        }
    }
    v
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    /// Header, directory and truncation corruption of valid tags.
    #[test]
    fn read_mutated(
        idx in 0usize..32,
        cut in 0usize..300,
        pos in 0usize..32,
        val in prop_oneof![Just(0u8), Just(1u8), Just(2u8), Just(15u8), Just(16u8), Just(255u8), any::<u8>()],
        mode in 0u8..4,
        seed in prop::collection::vec(any::<u16>(), 1..8),
    ) {
        let tags = base_tags();
        let (b2a, mut b) = tags[idx % tags.len()].clone();
        match mode {
            0 => { let n = b.len().saturating_sub(cut); b.truncate(n); }
            1 => { if pos < b.len() { b[pos] = val; } }
            2 => { if pos < b.len() { b[pos] = val; } let n = b.len().saturating_sub(cut); b.truncate(n); }
            _ => { // direction mismatch: read a mAB payload as mBA and vice versa
                check_read(!b2a, &b, &seed);
            }
        }
        check_read(b2a, &b, &seed);
    }

    /// Fully random bytes after a plausible header (counts 1..4, offsets small multiples of 4).
    #[test]
    fn read_random(
        b2a in any::<bool>(),
        nin in 0u8..18, nout in 0u8..18,
        offs in prop::array::uniform5(prop_oneof![Just(0u32), 32u32..160]),
        body in prop::collection::vec(any::<u8>(), 0..200),
    ) {
        let mut b = vec![nin, nout, 0, 0];
        for o in offs { b.extend_from_slice(&o.to_be_bytes()); }
        b.extend_from_slice(&body);
        check_read(b2a, &b, &[1, 2, 3]);
    }
}

#[test]
fn read_valid_roundtrip_all() {
    for (b2a, b) in base_tags() {
        check_read(b2a, &b, &[3, 9000, 65535, 1]);
    }
}

#[test]
fn read_edge_cases() {
    let seed = [1u16, 2, 3];
    for b2a in [false, true] {
        for n in 0..32 {
            check_read(b2a, &vec![3u8; n], &seed);
        }
        for (nin, nout) in [(0u8, 3u8), (3, 0), (16, 3), (3, 16), (15, 15), (1, 1)] {
            let mut b = vec![nin, nout, 0, 0];
            b.extend_from_slice(&[0u8; 20]);
            check_read(b2a, &b, &seed);
        }
    }
}

#[test]
fn registry_rows() {
    use lcms_core::tagtypes::registry::{get_tag_type_handler, SUPPORTED_TAG_TYPES};
    use lcms_core::sig::TagTypeSig;
    let ctx = Context::new();
    assert_eq!(get_tag_type_handler(&ctx, TagTypeSig::LUT_A_TO_B).unwrap().signature(), TagTypeSig::LUT_A_TO_B);
    assert_eq!(get_tag_type_handler(&ctx, TagTypeSig::LUT_B_TO_A).unwrap().signature(), TagTypeSig::LUT_B_TO_A);
    assert_eq!(SUPPORTED_TAG_TYPES[18].signature(), TagTypeSig::LUT_A_TO_B);
    assert_eq!(SUPPORTED_TAG_TYPES[19].signature(), TagTypeSig::LUT_B_TO_A);
}
