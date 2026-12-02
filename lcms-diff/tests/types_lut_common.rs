//! Differential tests for the types-lut-common unit: `tagtypes::lut_common` against the static helpers of
//! src/cmstypes.c (`uipow`, `Read8bitTables`, `Write8bitTables`, `Read16bitTables`, `Write16bitTables`,
//! `ReadMatrix`, `WriteMatrix`, `DecideLUTtypeA2B/B2A`) through the shim TU `c/shim_cmstypes.c`.
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::lut::{Pipeline, Stage, StageData};
use lcms_core::tagtypes::lut_common::*;
use lcms_core::tagtypes::TagValue;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_lc_uipow(n: u32, a: u32, b: u32) -> u32;
    fn ref_lc_read8(buf: *const u8, size: u32, nch: u32, out: *mut u16, pos: *mut u32, ns: *mut u32) -> i32;
    fn ref_lc_read16(buf: *const u8, size: u32, nch: u32, nent: u32, out: *mut u16, pos: *mut u32, ns: *mut u32)
        -> i32;
    fn ref_lc_write_tables(
        mode: i32,
        tabs: *const u16,
        lens: *const u32,
        nc: u32,
        buf: *mut u8,
        bufsize: u32,
        out_len: *mut u32,
    ) -> i32;
    fn ref_lc_write8_null(n: u32, out_len: *mut u32) -> i32;
    fn ref_lc_read_matrix(buf: *const u8, size: u32, offset: u32, vals: *mut f64, pos: *mut u32) -> i32;
    fn ref_lc_write_matrix(
        m: *const f64,
        rows: u32,
        cols: u32,
        off: *const f64,
        buf: *mut u8,
        bufsize: u32,
        out_len: *mut u32,
    ) -> i32;
    fn ref_lc_decide(b2a: i32, ver: f64, as8: i32) -> u32;
}

const OUT: usize = 1 << 16;

fn curve_tables(p: &Pipeline) -> Vec<Vec<u16>> {
    match p.stages()[0].data() {
        StageData::Curves(c) => c.iter().map(|c| c.table16().to_vec()).collect(),
        _ => panic!("not curves"),
    }
}

fn check_read8(bytes: &[u8], nch: u32) {
    if bytes.is_empty() {
        return;
    }
    let ctx = Context::new();
    let mut out = vec![0u16; 16 * 256];
    let (mut pos, mut ns) = (0u32, 0u32);
    let c = unsafe { ref_lc_read8(bytes.as_ptr(), bytes.len() as u32, nch, out.as_mut_ptr(), &mut pos, &mut ns) };
    let mut io = MemIo::open_read(bytes).unwrap();
    let mut lut = Pipeline::new(3, 3).unwrap();
    let r = read_8bit_tables(&ctx, &mut io, &mut lut, nch);
    assert_eq!(c == 1, r.is_ok(), "acceptance nch={nch}");
    assert_eq!(io.tell(), pos, "position");
    if r.is_ok() {
        let t = curve_tables(&lut);
        assert_eq!(t.len() as u32, nch);
        for (i, tab) in t.iter().enumerate() {
            assert_eq!(tab.as_slice(), &out[i * 256..(i + 1) * 256]);
        }
    }
}

fn check_read16(bytes: &[u8], nch: u32, nent: u32) {
    if bytes.is_empty() {
        return;
    }
    let ctx = Context::new();
    let mut out = vec![0u16; (nch * nent) as usize + 1];
    let (mut pos, mut ns) = (0u32, 0u32);
    let c = unsafe {
        ref_lc_read16(bytes.as_ptr(), bytes.len() as u32, nch, nent, out.as_mut_ptr(), &mut pos, &mut ns)
    };
    let mut io = MemIo::open_read(bytes).unwrap();
    let mut lut = Pipeline::new(3, 3).unwrap();
    let r = read_16bit_tables(&ctx, &mut io, &mut lut, nch, nent);
    assert_eq!(c == 1, r.is_ok(), "acceptance nch={nch} nent={nent}");
    assert_eq!(io.tell(), pos, "position");
    assert_eq!(lut.stages().len() as u32, ns, "stage count");
    if r.is_ok() && ns == 1 {
        let t = curve_tables(&lut);
        for (i, tab) in t.iter().enumerate() {
            assert_eq!(tab.as_slice(), &out[i * nent as usize..(i + 1) * nent as usize]);
        }
    }
}

fn check_write(mode: i32, tabs: &[Vec<u16>]) {
    let ctx = Context::new();
    let flat: Vec<u16> = tabs.iter().flatten().copied().collect();
    let lens: Vec<u32> = tabs.iter().map(|t| t.len() as u32).collect();
    let mut buf = vec![0u8; OUT];
    let mut n = 0u32;
    let c = unsafe {
        ref_lc_write_tables(mode, flat.as_ptr(), lens.as_ptr(), tabs.len() as u32, buf.as_mut_ptr(), OUT as u32, &mut n)
    };
    assert!(c >= 0);
    let curves: Vec<ToneCurve> = tabs.iter().map(|t| ToneCurve::build_tabulated16(&ctx, t).unwrap()).collect();
    let mut io = MemIo::open_write(OUT as u32).unwrap();
    let r = if mode == 8 {
        write_8bit_tables(&mut io, curves.len() as u32, Some(&curves))
    } else {
        write_16bit_tables(&mut io, &curves)
    };
    assert_eq!(c == 1, r.is_ok(), "acceptance");
    // Both stop at the first failing curve, so the bytes written before the failure match too.
    assert_eq!(io.tell(), n, "bytes written");
    assert_eq!(&io.data()[..n as usize], &buf[..n as usize]);
}

#[test]
fn uipow_matches_exhaustive_small_and_edges() {
    for n in [0u32, 1, 2, 3, 4, 15, 255, 1 << 16, u32::MAX] {
        for a in [0u32, 1, 2, 3, 5, 17, 33, 255, 256, 65535, 65536, u32::MAX] {
            for b in 0..=9u32 {
                let c = unsafe { ref_lc_uipow(n, a, b) };
                assert_eq!(uipow(n, a, b), c, "uipow({n},{a},{b})");
            }
        }
    }
    for n in 0..=16u32 {
        for a in 0..=70u32 {
            for b in 0..=16u32 {
                assert_eq!(uipow(n, a, b), unsafe { ref_lc_uipow(n, a, b) }, "uipow({n},{a},{b})");
            }
        }
    }
}

/// s15.16 encodes about [-32768, 32768). C's `_cmsDoubleTo15Fixed16` casts out-of-range doubles to int (UB): x86-64
/// yields INT_MIN, arm64 saturates like lcms-core. Keep overflow inputs only where C is well-behaved in practice.
/// See DIVERGENCES.md (s15.16 overflow).
const S15_LIMIT: f64 = if cfg!(target_arch = "x86_64") { 32767.0 } else { 40_000.0 };

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn uipow_random(n in any::<u32>(), a in any::<u32>(), b in 0u32..40) {
        prop_assert_eq!(uipow(n, a, b), unsafe { ref_lc_uipow(n, a, b) });
    }

    #[test]
    fn read8_random(nch in 0u32..19, data in proptest::collection::vec(any::<u8>(), 1..4900)) {
        check_read8(&data, nch);
    }

    #[test]
    fn read16_random(nch in 0u32..19, nent in 0u32..6, data in proptest::collection::vec(any::<u8>(), 1..200)) {
        check_read16(&data, nch, nent);
    }

    #[test]
    fn write8_random(tabs in proptest::collection::vec(
        prop_oneof![
            proptest::collection::vec(any::<u16>(), 256..=256),
            proptest::collection::vec(any::<u16>(), 2..=2),
            Just(vec![0u16, 65535]),
            proptest::collection::vec(any::<u16>(), 2..300),
        ], 1..5)) {
        check_write(8, &tabs);
    }

    #[test]
    fn write16_random(tabs in proptest::collection::vec(proptest::collection::vec(any::<u16>(), 2..300), 1..5)) {
        check_write(16, &tabs);
    }

    #[test]
    fn matrix_read_random(data in proptest::collection::vec(any::<u8>(), 1..120), offset in 0u32..130) {
        let mut vals = [0f64; 12];
        let mut pos = 0u32;
        let c = unsafe { ref_lc_read_matrix(data.as_ptr(), data.len() as u32, offset, vals.as_mut_ptr(), &mut pos) };
        let mut io = MemIo::open_read(&data).unwrap();
        let r = read_matrix(&mut io, offset);
        prop_assert_eq!(c == 1, r.is_ok());
        prop_assert_eq!(io.tell(), pos);
        if let Ok(s) = r {
            match s.data() {
                StageData::Matrix { coeffs, offset } => {
                    assert_bits_eq!(coeffs.as_slice(), &vals[..9]);
                    assert_bits_eq!(offset.as_deref().unwrap(), &vals[9..]);
                }
                _ => panic!("matrix expected"),
            }
        }
    }

    #[test]
    fn matrix_write_random(
        m in proptest::collection::vec(-S15_LIMIT..S15_LIMIT, 9),
        off in proptest::collection::vec(-S15_LIMIT..S15_LIMIT, 3),
        has_off in any::<bool>(),
    ) {
        let mut buf = vec![0u8; 256];
        let mut n = 0u32;
        let c = unsafe {
            ref_lc_write_matrix(m.as_ptr(), 3, 3, if has_off { off.as_ptr() } else { core::ptr::null() },
                buf.as_mut_ptr(), 256, &mut n)
        };
        prop_assert_eq!(c, 1);
        let s = Stage::alloc_matrix(3, 3, &m, if has_off { Some(&off) } else { None }).unwrap();
        let mut io = MemIo::open_write(256).unwrap();
        write_matrix(&mut io, &s).unwrap();
        prop_assert_eq!(io.tell(), n);
        prop_assert_eq!(&io.data()[..n as usize], &buf[..n as usize]);
    }
}

#[test]
fn write8_identity_and_null() {
    check_write(8, &[vec![0, 65535], vec![0, 65535], vec![0, 65535]]);
    check_write(8, &[(0..256).map(|i| (i * 257) as u16).collect()]);
    check_write(8, &[vec![0, 1, 65535]]); // not 256 entries: error
    let mut n = 99u32;
    assert_eq!(unsafe { ref_lc_write8_null(3, &mut n) }, 1);
    assert_eq!(n, 0);
    let mut io = MemIo::open_write(16).unwrap();
    write_8bit_tables(&mut io, 3, None).unwrap();
    assert_eq!(io.tell(), 0);
}

#[test]
fn read_edge_cases() {
    let b = vec![7u8; 4096];
    for nch in [0, 1, 3, 16, 17] {
        check_read8(&b, nch);
    }
    for (nch, nent) in [(0, 0), (3, 0), (3, 1), (0, 4), (3, 256), (17, 4), (16, 8)] {
        check_read16(&b, nch, nent);
    }
}

#[test]
fn matrix_write_wrong_shape_is_err_and_roundtrip() {
    let s = Stage::alloc_identity(3).unwrap();
    let mut io = MemIo::open_write(256).unwrap();
    assert!(write_matrix(&mut io, &s).is_err());
    // non-3x3 shapes: C writes in*out coefficients then out offsets
    for (rows, cols) in [(1u32, 3u32), (3, 1), (2, 4), (4, 2)] {
        let m: Vec<f64> = (0..rows * cols).map(|i| i as f64 * 0.37 - 1.0).collect();
        let off: Vec<f64> = (0..rows).map(|i| i as f64 + 0.5).collect();
        let mut buf = vec![0u8; 256];
        let mut n = 0u32;
        let c = unsafe { ref_lc_write_matrix(m.as_ptr(), rows, cols, off.as_ptr(), buf.as_mut_ptr(), 256, &mut n) };
        assert_eq!(c, 1);
        let s = Stage::alloc_matrix(rows, cols, &m, Some(&off)).unwrap();
        let mut io = MemIo::open_write(256).unwrap();
        write_matrix(&mut io, &s).unwrap();
        assert_eq!(&io.data()[..io.tell() as usize], &buf[..n as usize]);
    }
}

#[test]
fn decide_matches_c() {
    for ver in [0.0, 2.0, 2.1, 3.9, 3.999999, 4.0, 4.2, 5.0, -1.0] {
        for as8 in [false, true] {
            for b2a in [false, true] {
                let mut p = Pipeline::new(3, 3).unwrap();
                p.set_save_as_8bits(as8);
                let v = TagValue::Lut(p);
                let r = if b2a { decide_lut_type_b2a(ver, &v) } else { decide_lut_type_a2b(ver, &v) };
                let c = unsafe { ref_lc_decide(b2a as i32, ver, as8 as i32) };
                assert_eq!(r.0, c, "ver={ver} as8={as8} b2a={b2a}");
            }
        }
    }
}
