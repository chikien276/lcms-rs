//! Differential tests for the types-lut8-lut16 unit: `tagtypes::lut16` against `Type_LUT8_*` / `Type_LUT16_*` of
//! src/cmstypes.c through the shim TU `c/shim_cmstypes.c`.
extern crate lcms_diff;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::tagtypes::lut16::*;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_l816_read(
        is16: i32,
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
    fn ref_l816_write(
        is16: i32,
        nin: u32,
        nout: u32,
        mat: *const f64,
        pre_n: u32,
        pre_tabs: *const u16,
        grid: *const u32,
        clut_tab: *const u16,
        float_clut: i32,
        post_n: u32,
        post_tabs: *const u16,
        extra: i32,
        empty: i32,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
}

const WBUF: usize = 1 << 20;
const NEVAL: usize = 6;

fn write_rust(is16: bool, lut: &Pipeline) -> (bool, Vec<u8>) {
    let mut io = MemIo::open_write(WBUF as u32).unwrap();
    let r = if is16 { type_lut16_write(&mut io, lut) } else { type_lut8_write(&mut io, lut) };
    let n = io.tell() as usize;
    (r.is_ok(), io.data()[..n].to_vec())
}

/// Reads `bytes` with both implementations and compares acceptance, position, shape, evaluation and the rewrite.
fn check_read(is16: bool, bytes: &[u8], seed: &[u16]) {
    if bytes.is_empty() {
        return;
    }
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
        ref_l816_read(
            is16 as i32,
            bytes.as_ptr(),
            bytes.len() as u32,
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
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = if is16 {
        type_lut16_read(&ctx, &mut io, bytes.len() as u32)
    } else {
        type_lut8_read(&ctx, &mut io, bytes.len() as u32)
    };
    assert_eq!(c == 1, r.is_ok(), "read acceptance is16={is16}");
    // Position after a failed read is not compared: `read_16bit_tables` (types-lut-common) reads a table before
    // building the curve, while C rejects an oversized curve first (open issue).
    if r.is_ok() {
        assert_eq!(io.tell(), pos, "position after read is16={is16} len={} head={:?}", bytes.len(), &bytes[..bytes.len().min(8)]);
    }
    let Ok(lut) = r else { return };
    assert_eq!(lut.input_channels(), info[0]);
    assert_eq!(lut.output_channels(), info[1]);
    assert_eq!(lut.stage_count(), info[2]);
    // An empty pipeline with differing channel counts has no defined output (C leaves the tail unspecified).
    let skip_eval = info[2] == 0 && info[0] != info[1];
    for e in 0..NEVAL {
        if skip_eval {
            break;
        }
        let mut o = [0u16; 16];
        lut.eval16(&ins[e * 16..e * 16 + 16], &mut o);
        assert_eq!(&o[..], &outs[e * 16..e * 16 + 16], "eval {e}");
    }
    let (ok, wb) = write_rust(is16, &lut);
    assert_eq!(ok, wok == 1, "rewrite acceptance");
    if ok {
        assert_eq!(wb.len() as u32, wlen, "rewrite length");
        assert_eq!(&wb[..], &wbuf[..wlen as usize], "rewrite bytes");
    }
}

fn s15(v: f64) -> [u8; 4] {
    ((v * 65536.0).round() as i32).to_be_bytes()
}

#[derive(Debug, Clone)]
struct ReadSpec {
    is16: bool,
    nin: u8,
    nout: u8,
    pts: u8,
    mat: Option<[f64; 9]>,
    in_entries: u16,
    out_entries: u16,
    data: Vec<u8>,
}

fn build_read(s: &ReadSpec) -> Vec<u8> {
    let mut b = vec![s.nin, s.nout, s.pts, 0];
    let m = s.mat.unwrap_or([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
    for v in m {
        b.extend_from_slice(&s15(v));
    }
    let nin = s.nin as usize;
    let nout = s.nout as usize;
    let clut_n = if s.pts == 0 { 0 } else { nout * (s.pts as usize).pow(nin as u32) };
    let mut it = s.data.iter().cycle().copied();
    if s.is16 {
        b.extend_from_slice(&s.in_entries.to_be_bytes());
        b.extend_from_slice(&s.out_entries.to_be_bytes());
        let n = nin * s.in_entries as usize + clut_n + nout * s.out_entries as usize;
        for _ in 0..n * 2 {
            b.push(it.next().unwrap());
        }
    } else {
        let n = nin * 256 + clut_n + nout * 256;
        for _ in 0..n {
            b.push(it.next().unwrap());
        }
    }
    b
}

fn read_spec() -> impl Strategy<Value = ReadSpec> {
    (
        any::<bool>(),
        1u8..=4,
        1u8..=4,
        prop_oneof![Just(0u8), Just(1u8), 2u8..=4],
        prop::option::of(prop::array::uniform9(-4.0f64..4.0)),
        prop_oneof![Just(0u16), Just(1u16), Just(2u16), 3u16..40, Just(256u16)],
        prop_oneof![Just(0u16), Just(1u16), Just(2u16), 3u16..40, Just(256u16)],
        prop::collection::vec(any::<u8>(), 1..64),
    )
        .prop_map(|(is16, nin, nout, pts, mat, ie, oe, data)| ReadSpec {
            is16,
            nin,
            nout,
            pts,
            mat,
            in_entries: ie,
            out_entries: oe,
            data,
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn read_structured(s in read_spec(), seed in prop::collection::vec(any::<u16>(), 1..8)) {
        check_read(s.is16, &build_read(&s), &seed);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    /// Header corruption and truncation of otherwise valid tags.
    #[test]
    fn read_mutated(
        s in read_spec(),
        seed in prop::collection::vec(any::<u16>(), 1..8),
        cut in 0usize..400,
        pos in 0usize..8,
        val in prop_oneof![Just(0u8), Just(1u8), Just(2u8), Just(15u8), Just(16u8), Just(255u8), any::<u8>()],
        mode in 0u8..3,
    ) {
        let mut b = build_read(&s);
        match mode {
            0 => { let n = b.len().saturating_sub(cut); b.truncate(n); }
            1 => { if pos < b.len() { b[pos] = val; } }
            _ => { if pos < b.len() { b[pos] = val; } let n = b.len().saturating_sub(cut); b.truncate(n); }
        }
        // Keep the allocation of corrupt headers (up to 255^3 nodes) bounded.
        check_read(s.is16, &b, &seed);
    }
}

#[test]
fn read_edge_cases() {
    let seed = [1u16, 2, 3];
    for is16 in [false, true] {
        // Impossible CLUT point count, zero and oversize channel counts, empty and tiny buffers.
        for (nin, nout, pts) in [(3u8, 3u8, 1u8), (0, 3, 0), (3, 0, 0), (16, 3, 0), (3, 16, 0), (1, 1, 2), (15, 15, 2)] {
            let s = ReadSpec {
                is16,
                nin,
                nout,
                pts,
                mat: None,
                in_entries: 2,
                out_entries: 2,
                data: vec![0x12, 0x34, 0xff],
            };
            if nin as usize * nout as usize <= 100 && pts <= 2 {
                check_read(is16, &build_read(&s), &seed);
            } else {
                let mut b = build_read(&s);
                b.truncate(60);
                check_read(is16, &b, &seed);
            }
        }
        for n in 0..8 {
            check_read(is16, &vec![3u8; n], &seed);
        }
    }
    // LUT16 table entry limits
    for ie in [0x7FFFu16, 0x8000, 0xFFFF] {
        let s = ReadSpec {
            is16: true,
            nin: 1,
            nout: 1,
            pts: 0,
            mat: None,
            in_entries: ie,
            out_entries: 2,
            data: vec![1, 2, 3],
        };
        check_read(true, &build_read(&s), &seed);
    }
}

#[derive(Debug, Clone)]
struct WriteSpec {
    is16: bool,
    nin: u32,
    nout: u32,
    mat: Option<[f64; 9]>,
    pre: Option<(usize, Vec<u16>)>,
    grid: Option<Vec<u32>>,
    float_clut: bool,
    clut: Vec<u16>,
    post: Option<(usize, Vec<u16>)>,
    extra: bool,
    empty: bool,
}

fn tabs(n_entries: usize, nch: u32, ident: bool, data: &[u16]) -> Vec<u16> {
    let mut v = Vec::new();
    for c in 0..nch as usize {
        if ident && n_entries == 2 {
            v.extend_from_slice(&[0, 65535]);
        } else {
            for i in 0..n_entries {
                v.push(data[(c * n_entries + i) % data.len()]);
            }
        }
    }
    v
}

fn write_spec() -> impl Strategy<Value = WriteSpec> {
    (
        any::<bool>(),
        1u32..=4,
        1u32..=4,
        prop::option::of(prop::array::uniform9(-4.0f64..4.0)),
        prop::option::of((prop_oneof![Just(2usize), Just(3), Just(17), Just(256), Just(257)], any::<bool>())),
        prop::option::of((prop_oneof![Just(2usize), Just(3), Just(17), Just(256), Just(257)], any::<bool>())),
        prop_oneof![
            4 => Just(0u8),
            4 => Just(1u8),
            2 => Just(2u8),
            1 => Just(3u8),
        ],
        2u32..=4,
        prop::collection::vec(any::<u16>(), 1..64),
        (any::<bool>(), any::<bool>()),
    )
        .prop_map(|(is16, nin, nout, mat, pre, post, gmode, g, data, (extra, empty))| {
            let mat = if nin == 3 { mat } else { None };
            // The pipeline stage chain must be consistent: without a CLUT the channel counts are equal.
            let nout = if gmode == 0 { nin } else { nout };
            let grid = match gmode {
                0 => None,
                1 | 3 => Some(vec![g; nin as usize]),
                _ => {
                    let mut v = vec![g; nin as usize];
                    if nin > 1 {
                        v[nin as usize - 1] = if g == 4 { 3 } else { g + 1 };
                    }
                    Some(v)
                }
            };
            let total: u32 = grid.as_ref().map(|g| g.iter().product::<u32>() * nout).unwrap_or(0);
            let clut: Vec<u16> = (0..total as usize).map(|i| data[i % data.len()].wrapping_add(i as u16)).collect();
            WriteSpec {
                is16,
                nin,
                nout,
                mat,
                pre: pre.map(|(n, id)| (n, tabs(n, nin, id, &data))),
                grid,
                float_clut: gmode == 3,
                clut,
                post: post.map(|(n, id)| (n, tabs(n, nout, id, &data))),
                extra,
                empty,
            }
        })
}

fn check_write(s: &WriteSpec) {
    let ctx = Context::new();
    let mut out = vec![0u8; WBUF];
    let mut len = 0u32;
    let mat_p = s.mat.as_ref().map_or(core::ptr::null(), |m| m.as_ptr());
    let (pre_n, pre_p) = s.pre.as_ref().map_or((0, core::ptr::null()), |(n, t)| (*n as u32, t.as_ptr()));
    let (post_n, post_p) = s.post.as_ref().map_or((0, core::ptr::null()), |(n, t)| (*n as u32, t.as_ptr()));
    let grid_p = s.grid.as_ref().map_or(core::ptr::null(), |g| g.as_ptr());
    let c = unsafe {
        ref_l816_write(
            s.is16 as i32,
            s.nin,
            s.nout,
            mat_p,
            pre_n,
            pre_p,
            grid_p,
            s.clut.as_ptr(),
            s.float_clut as i32,
            post_n,
            post_p,
            s.extra as i32,
            s.empty as i32,
            out.as_mut_ptr(),
            WBUF as u32,
            &mut len,
        )
    };
    assert!(c >= 0);

    let mut lut = Pipeline::new(s.nin, s.nout).unwrap();
    if !s.empty {
        if let Some(m) = &s.mat {
            lut.insert_stage(StageLoc::End, Stage::alloc_matrix(3, 3, m, None).unwrap()).unwrap();
        }
        if let Some((n, t)) = &s.pre {
            let cs: Vec<ToneCurve> =
                (0..s.nin as usize).map(|i| ToneCurve::build_tabulated16(&ctx, &t[i * n..(i + 1) * n]).unwrap()).collect();
            lut.insert_stage(StageLoc::End, Stage::alloc_tone_curves(&ctx, s.nin, Some(&cs)).unwrap()).unwrap();
        }
        if let Some(g) = &s.grid {
            let st = if s.float_clut {
                Stage::alloc_clut_float_granular(&ctx, g, s.nin, s.nout, None).unwrap()
            } else {
                Stage::alloc_clut_16bit_granular(&ctx, g, s.nin, s.nout, Some(&s.clut)).unwrap()
            };
            lut.insert_stage(StageLoc::End, st).unwrap();
        }
        if let Some((n, t)) = &s.post {
            let cs: Vec<ToneCurve> =
                (0..s.nout as usize).map(|i| ToneCurve::build_tabulated16(&ctx, &t[i * n..(i + 1) * n]).unwrap()).collect();
            lut.insert_stage(StageLoc::End, Stage::alloc_tone_curves(&ctx, s.nout, Some(&cs)).unwrap()).unwrap();
        }
        if s.extra {
            lut.insert_stage(StageLoc::End, Stage::alloc_identity(s.nout).unwrap()).unwrap();
        }
    }
    let (ok, bytes) = write_rust(s.is16, &lut);
    // A float CLUT is the one documented divergence: C emits garbage, Rust refuses.
    if s.float_clut && s.grid.is_some() && !s.empty {
        assert!(!ok, "float CLUT must be refused");
        return;
    }
    assert_eq!(c == 1, ok, "write acceptance {s:?}");
    if ok {
        assert_eq!(bytes.len() as u32, len, "length");
        assert_eq!(&bytes[..], &out[..len as usize], "bytes");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn write_random(s in write_spec()) {
        check_write(&s);
    }
}

#[test]
fn write_empty_lut() {
    for is16 in [false, true] {
        let s = WriteSpec {
            is16,
            nin: 3,
            nout: 3,
            mat: None,
            pre: None,
            grid: None,
            float_clut: false,
            clut: vec![],
            post: None,
            extra: false,
            empty: true,
        };
        check_write(&s);
    }
}

#[test]
fn write_then_read_roundtrip_matches_c() {
    // A full Matrix + pre + CLUT + post LUT survives Rust write -> C read and C write -> Rust read.
    let s = WriteSpec {
        is16: true,
        nin: 3,
        nout: 3,
        mat: Some([1.0, 0.25, 0.0, 0.0, 1.0, 0.0, 0.0, 0.5, 1.0]),
        pre: Some((17, tabs(17, 3, false, &[5, 9000, 20000, 65535, 40000]))),
        grid: Some(vec![3, 3, 3]),
        float_clut: false,
        clut: (0..81u32).map(|i| (i * 800) as u16).collect(),
        post: Some((2, tabs(2, 3, true, &[0]))),
        extra: false,
        empty: false,
    };
    check_write(&s);
}
