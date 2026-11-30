//! Differential tests for the types-mpe-matrix-clut unit: `tagtypes::mpe_mc` against `Type_MPEmatrix_Read/Write`
//! and `Type_MPEclut_Read/Write` (src/cmstypes.c) through the shim TU `c/shim_cmstypes.c`.
//!
//! Reads are compared on acceptance, on the position after the read and on every value. An accepted element
//! must also write back to exactly the input bytes (with the unused grid bytes zeroed), so the round trip is
//! checked in both directions. Writes are compared byte for byte against the C writer.
use lcms_core::context::Context;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::lut::{ClutTable, Stage, StageData};
use lcms_core::tagtypes::mpe_mc::*;
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_mpem_read(
        buf: *const u8,
        size: u32,
        size_of_tag: u32,
        vals: *mut f64,
        vcap: u32,
        rows: *mut u32,
        cols: *mut u32,
        has_off: *mut u32,
        pos_after: *mut u32,
    ) -> i32;
    fn ref_mpem_write(
        m: *const f64,
        rows: u32,
        cols: u32,
        off: *const f64,
        out: *mut u8,
        outsize: u32,
        out_len: *mut u32,
    ) -> i32;
    fn ref_mpec_read(
        buf: *const u8,
        size: u32,
        size_of_tag: u32,
        dims: *mut u32,
        vals: *mut f32,
        vcap: u32,
        in_: *mut u32,
        out: *mut u32,
        n_entries: *mut u32,
        pos_after: *mut u32,
    ) -> i32;
    fn ref_mpec_write(
        dims: *const u32,
        in_: u32,
        out: u32,
        table: *const f32,
        buf: *mut u8,
        bufsize: u32,
        out_len: *mut u32,
    ) -> i32;
}

const OUT: usize = 1 << 18;
/// Capacity of the C value dumps. The largest CLUT generated here has 2^15 * 15 entries.
const VCAP: usize = 1 << 17;

fn rust_matrix_bytes(s: &Stage) -> Vec<u8> {
    let mut io = MemIo::open_write(OUT as u32).unwrap();
    write_matrix(&mut io, s).unwrap();
    let n = io.tell() as usize;
    io.data()[..n].to_vec()
}

fn rust_clut_bytes(s: &Stage) -> Vec<u8> {
    let mut io = MemIo::open_write(OUT as u32).unwrap();
    write_clut(&mut io, s).unwrap();
    let n = io.tell() as usize;
    io.data()[..n].to_vec()
}

fn be16(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}

fn words_be(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}

fn check_read_matrix(bytes: &[u8], size_of_tag: u32) {
    if bytes.is_empty() {
        return; // memory handlers reject empty buffers (covered by io tests)
    }
    let mut vals = vec![0f64; 256];
    let (mut rows, mut cols, mut has_off, mut pos) = (0u32, 0u32, 0u32, 0u32);
    let c = unsafe {
        ref_mpem_read(
            bytes.as_ptr(),
            bytes.len() as u32,
            size_of_tag,
            vals.as_mut_ptr(),
            vals.len() as u32,
            &mut rows,
            &mut cols,
            &mut has_off,
            &mut pos,
        )
    };
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = read_matrix(&mut io, size_of_tag);
    match (c, r) {
        (0, Err(_)) => {}
        (1, Ok(s)) => {
            assert_eq!(io.tell(), pos, "position after read");
            assert_eq!((s.input_channels(), s.output_channels()), (cols, rows), "channels");
            let n = (rows * cols) as usize;
            match s.data() {
                StageData::Matrix { coeffs, offset } => {
                    assert_eq!(has_off, 1, "C has offsets");
                    assert_bits_eq!(coeffs.as_slice(), &vals[..n]);
                    let off = offset.as_deref().expect("offset present");
                    assert_bits_eq!(off, &vals[n..n + rows as usize]);
                }
                _ => panic!("expected matrix payload"),
            }
            assert_eq!(rust_matrix_bytes(&s), &bytes[..pos as usize], "write-back equals input");
        }
        (c, r) => panic!("C status {c} vs Rust ok={}", r.is_ok()),
    }
}

fn check_read_clut(bytes: &[u8], size_of_tag: u32) {
    if bytes.is_empty() {
        return;
    }
    let mut dims = [0u32; 16];
    let mut vals = vec![0f32; VCAP];
    let (mut in_ch, mut out_ch, mut n_e, mut pos) = (0u32, 0u32, 0u32, 0u32);
    let c = unsafe {
        ref_mpec_read(
            bytes.as_ptr(),
            bytes.len() as u32,
            size_of_tag,
            dims.as_mut_ptr(),
            vals.as_mut_ptr(),
            VCAP as u32,
            &mut in_ch,
            &mut out_ch,
            &mut n_e,
            &mut pos,
        )
    };
    let ctx = Context::new();
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = read_clut(&ctx, &mut io, size_of_tag);
    match (c, r) {
        (0, Err(_)) => {}
        (1, Ok(s)) => {
            assert_eq!(io.tell(), pos, "position after read");
            assert_eq!((s.input_channels(), s.output_channels()), (in_ch, out_ch), "channels");
            let clut = match s.data() {
                StageData::Clut(c) => c,
                _ => panic!("expected CLUT payload"),
            };
            assert_eq!(clut.n_entries, n_e, "entry count");
            for k in 0..in_ch as usize {
                assert_eq!(clut.params.n_samples[k], dims[k], "grid {k}");
            }
            match &clut.table {
                ClutTable::F32(t) => assert_bits_eq!(&t[..], &vals[..n_e as usize]),
                _ => panic!("expected float table"),
            }
            // Expected write-back: the input with the unused grid bytes zeroed.
            let mut expected = bytes[..pos as usize].to_vec();
            for k in in_ch as usize..16 {
                expected[4 + k] = 0;
            }
            assert_eq!(rust_clut_bytes(&s), expected, "write-back equals input");
        }
        (c, r) => panic!("C status {c} vs Rust ok={}", r.is_ok()),
    }
}

/// Float32 bit patterns that exercise the sanitizer: random bits, specials, the 1e20 bound and its neighbours.
fn edge_float_bits() -> impl Strategy<Value = u32> {
    let bound = 1e20f32.to_bits();
    prop_oneof![
        3 => any::<u32>(),
        2 => (-1000.0f32..1000.0).prop_map(f32::to_bits),
        2 => prop::sample::select(vec![
            0u32, 0x8000_0000, 0x3f80_0000, 0x7f80_0000, 0xff80_0000, 0x7fc0_0000, 0x0000_0001, 0x007f_ffff,
            0x7f7f_ffff, 0x0080_0000,
        ]),
        1 => prop::sample::select(vec![bound, bound - 1, bound + 1, 1e22f32.to_bits(), 1.0000001e20f32.to_bits()]),
    ]
}

fn edge_f64() -> impl Strategy<Value = f64> {
    prop_oneof![
        3 => -1.0e30f64..1.0e30,
        2 => any::<f32>().prop_map(|v| v as f64),
        1 => prop::sample::select(vec![
            0.0f64, -0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MIN_POSITIVE, 1e-300, -1e-300,
            1.0 / 3.0, 0.1, 65535.0 / 65536.0,
        ]),
    ]
}

fn matrix_case() -> impl Strategy<Value = (u16, u16, Vec<u32>)> {
    (0u16..18, 0u16..18).prop_flat_map(|(i, o)| {
        let n = (i as usize) * (o as usize) + o as usize;
        (Just(i), Just(o), prop::collection::vec(edge_float_bits(), n))
    })
}

/// A CLUT case with a bounded number of entries. Small grids for wide inputs, big grids only for 1-2 inputs.
fn clut_case() -> impl Strategy<Value = (u16, u16, Vec<u8>, Vec<u32>, Vec<u8>)> {
    (1u16..=15, 1u16..=15)
        .prop_flat_map(|(i, o)| {
            let set: Vec<u8> = match i {
                1..=2 => vec![0, 1, 2, 3, 4, 5, 17, 255],
                3..=5 => vec![0, 1, 2, 3, 4],
                _ => vec![0, 1, 2],
            };
            (
                Just(i),
                Just(o),
                prop::collection::vec(prop::sample::select(set), i as usize),
                prop::collection::vec(any::<u8>(), 16 - i as usize),
            )
        })
        .prop_flat_map(|(i, o, dims, tail)| {
            let n: usize = dims.iter().map(|&d| d as usize).product::<usize>() * o as usize;
            let n = if dims.iter().any(|&d| d < 2) { 0 } else { n };
            (Just(i), Just(o), Just(dims), Just(tail), prop::collection::vec(edge_float_bits(), n))
        })
        .prop_map(|(i, o, dims, tail, words)| (i, o, dims, words, tail))
}

fn clut_bytes(i: u16, o: u16, dims: &[u8], tail: &[u8], words: &[u32]) -> Vec<u8> {
    let mut b = be16(&[i, o]);
    b.extend_from_slice(dims);
    b.extend_from_slice(tail);
    b.extend(words_be(words));
    b
}

#[test]
fn read_matrix_fixed_cases() {
    let m = |counts: &[u16], words: &[u32]| [be16(counts), words_be(words)].concat();
    let good = m(
        &[3, 2],
        &[
            1.0f32.to_bits(),
            2.0f32.to_bits(),
            3f32.to_bits(),
            4f32.to_bits(),
            5f32.to_bits(),
            6f32.to_bits(),
            0.5f32.to_bits(),
            (-1.0f32).to_bits(),
        ],
    );
    check_read_matrix(&good, good.len() as u32);
    check_read_matrix(&good, good.len() as u32 + 8);
    check_read_matrix(&good[..good.len() - 2], good.len() as u32); // truncated stream
    check_read_matrix(&m(&[0, 2], &[0; 4]), 100); // zero input channels
    check_read_matrix(&m(&[2, 0], &[0; 4]), 100); // zero output channels
    check_read_matrix(&m(&[16, 1], &[0; 32]), 100); // input at cmsMAXCHANNELS
    check_read_matrix(&m(&[1, 16], &[0; 32]), 100); // output at cmsMAXCHANNELS
    check_read_matrix(&m(&[15, 15], &[0; 240]), 1000); // largest accepted element
    check_read_matrix(&m(&[1, 1], &[f32::NAN.to_bits(), 0]), 100);
    check_read_matrix(&m(&[1, 1], &[1e20f32.to_bits(), 0]), 100); // bound is exclusive for the sanitizer
    check_read_matrix(&m(&[1, 1], &[1.0f32.to_bits(), 1e-40f32.to_bits()]), 100); // subnormal offset
    check_read_matrix(&[], 0);
    check_read_matrix(&be16(&[1]), 2);
}

#[test]
fn read_clut_fixed_cases() {
    let mut good = be16(&[2, 1]);
    good.extend_from_slice(&[2, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    good.extend(words_be(&[
        0.0f32.to_bits(),
        0.25f32.to_bits(),
        0.5f32.to_bits(),
        0.75f32.to_bits(),
        1f32.to_bits(),
        0x8000_0000,
    ]));
    check_read_clut(&good, good.len() as u32);
    check_read_clut(&good[..good.len() - 1], good.len() as u32); // truncated table
    let mut one = good.clone();
    one[4] = 1; // grid of 1 is rejected
    check_read_clut(&one, good.len() as u32);
    let mut zero = good.clone();
    zero[4] = 0; // grid of 0 fails in the allocator
    check_read_clut(&zero, good.len() as u32);
    let mut denorm = good.clone();
    let p = good.len() - 4;
    denorm[p..].copy_from_slice(&1u32.to_be_bytes()); // subnormal table entry
    check_read_clut(&denorm, good.len() as u32);
    let mut nan = good.clone();
    nan[good.len() - 8..good.len() - 4].copy_from_slice(&f32::NAN.to_bits().to_be_bytes());
    check_read_clut(&nan, good.len() as u32);
    // channel counts 0, 16 and 0xffff
    for counts in [[0u16, 1], [1, 0], [16, 1], [1, 16], [0xffff, 0xffff]] {
        let mut b = be16(&counts);
        b.extend_from_slice(&[2u8; 16]);
        b.extend(words_be(&[0; 64]));
        check_read_clut(&b, 1000);
    }
    // a 15-input CLUT with grid 2 on every dimension (2^15 nodes)
    let mut wide = be16(&[15, 1]);
    wide.extend_from_slice(&[2u8; 15]);
    wide.push(0);
    wide.extend(words_be(&vec![0x3f80_0000u32; 1 << 15]));
    check_read_clut(&wide, wide.len() as u32);
    // grid 255 on one input, and grid 0 on every dimension
    let mut big = be16(&[1, 2]);
    big.extend_from_slice(&[255u8; 1]);
    big.extend_from_slice(&[0u8; 15]);
    big.extend(words_be(&vec![0x3f00_0000u32; 255 * 2]));
    check_read_clut(&big, big.len() as u32);
}

#[test]
fn write_matrix_fixed_cases() {
    // identity with and without offsets, a non-square matrix, and a matrix with NaN coefficients
    let cases: [(u32, u32, Vec<f64>, Option<Vec<f64>>); 3] = [
        (3, 3, vec![1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0], None),
        (2, 3, vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6], Some(vec![-0.5, 1e30])),
        (1, 2, vec![f64::NAN, -0.0], Some(vec![f64::INFINITY])),
    ];
    for (rows, cols, m, off) in cases {
        let s = Stage::alloc_matrix(rows, cols, &m, off.as_deref()).unwrap();
        let mut out = vec![0u8; OUT];
        let mut out_len = 0u32;
        let c = unsafe {
            ref_mpem_write(
                m.as_ptr(),
                rows,
                cols,
                off.as_ref().map_or(std::ptr::null(), |o| o.as_ptr()),
                out.as_mut_ptr(),
                OUT as u32,
                &mut out_len,
            )
        };
        assert_eq!(c, 1);
        assert_bits_eq!(rust_matrix_bytes(&s), &out[..out_len as usize]);
    }
}

#[test]
fn write_clut_fixed_cases() {
    let ctx = Context::new();
    // grid 256 is written as 0 by both, and grid 2 with three inputs
    for (dims, in_ch, out_ch) in [(vec![256u32], 1u32, 1u32), (vec![2, 3, 2], 3, 2), (vec![17, 2], 2, 3)] {
        let n: usize = dims.iter().map(|&d| d as usize).product::<usize>() * out_ch as usize;
        let table: Vec<f32> =
            (0..n).map(|k| f32::from_bits(0x3f00_0000u32.wrapping_add(k as u32 * 977))).collect();
        let mut grid = [0u32; 15];
        grid[..dims.len()].copy_from_slice(&dims);
        let s = Stage::alloc_clut_float_granular(&ctx, &dims, in_ch, out_ch, Some(&table)).unwrap();
        let mut out = vec![0u8; OUT];
        let mut out_len = 0u32;
        let c = unsafe {
            ref_mpec_write(
                grid.as_ptr(),
                in_ch,
                out_ch,
                table.as_ptr(),
                out.as_mut_ptr(),
                OUT as u32,
                &mut out_len,
            )
        };
        assert_eq!(c, 1);
        assert_bits_eq!(rust_clut_bytes(&s), &out[..out_len as usize]);
    }
    // a 15-input CLUT with grid 2 (the widest valid one)
    let grid = [2u32; 15];
    let table = vec![0.5f32; 1 << 15];
    let s = Stage::alloc_clut_float_granular(&ctx, &grid, 15, 1, Some(&table)).unwrap();
    let mut out = vec![0u8; OUT];
    let mut out_len = 0u32;
    let c = unsafe {
        ref_mpec_write(grid.as_ptr(), 15, 1, table.as_ptr(), out.as_mut_ptr(), OUT as u32, &mut out_len)
    };
    assert_eq!(c, 1);
    assert_bits_eq!(rust_clut_bytes(&s), &out[..out_len as usize]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn read_matrix_structured(case in matrix_case(), trunc in 0usize..6, extra in 0u32..3, tag_delta in 0u32..4) {
        let (i, o, words) = case;
        let mut words = words;
        for _ in 0..extra { words.push(0x3f80_0000); }
        let mut b = [be16(&[i, o]), words_be(&words)].concat();
        let keep = b.len().saturating_sub(trunc);
        b.truncate(keep);
        check_read_matrix(&b, b.len() as u32 + tag_delta);
    }

    #[test]
    fn read_matrix_random_bytes(b in prop::collection::vec(any::<u8>(), 0..120), size in 0u32..140) {
        let mut b = b;
        if b.len() >= 4 {
            // keep the counts small enough to exercise the coefficient path
            b[0] = 0;
            b[1] = b[1] % 4;
            b[2] = 0;
            b[3] = b[3] % 4;
        }
        check_read_matrix(&b, size);
    }

    #[test]
    fn read_clut_structured((i, o, dims, words, tail) in clut_case(), trunc in 0usize..6, tag_delta in 0u32..4) {
        let mut b = clut_bytes(i, o, &dims, &tail, &words);
        let keep = b.len().saturating_sub(trunc);
        b.truncate(keep);
        check_read_clut(&b, b.len() as u32 + tag_delta);
    }

    #[test]
    fn read_clut_random_bytes(b in prop::collection::vec(any::<u8>(), 0..160), size in 0u32..200) {
        let mut b = b;
        if b.len() >= 4 {
            // small channel counts so the grid stays small; the grid bytes stay random
            b[0] = 0;
            b[1] = 1 + b[1] % 3;
            b[2] = 0;
            b[3] = 1 + b[3] % 3;
        }
        check_read_clut(&b, size);
    }

    #[test]
    fn write_matrix_matches_c(
        dims in (1u32..16, 1u32..16),
        with_off in any::<bool>(),
        seed in prop::collection::vec(edge_f64(), 256),
    ) {
        let (rows, cols) = dims;
        let n = (rows * cols) as usize;
        let m: Vec<f64> = seed[..n].to_vec();
        let off: Option<Vec<f64>> = with_off.then(|| seed[n..n + rows as usize].to_vec());
        let s = Stage::alloc_matrix(rows, cols, &m, off.as_deref()).unwrap();
        let mut out = vec![0u8; OUT];
        let mut out_len = 0u32;
        let c = unsafe {
            ref_mpem_write(
                m.as_ptr(), rows, cols, off.as_ref().map_or(std::ptr::null(), |o| o.as_ptr()), out.as_mut_ptr(),
                OUT as u32, &mut out_len,
            )
        };
        prop_assert_eq!(c, 1);
        prop_assert_eq!(rust_matrix_bytes(&s), &out[..out_len as usize]);
    }

    #[test]
    fn write_clut_matches_c(
        (in_ch, out_ch) in (1u32..=4, 1u32..=4),
        grid_pick in prop::collection::vec(prop::sample::select(vec![1u32, 2, 3, 4, 5, 17, 256]), 4),
        words in prop::collection::vec(any::<u32>(), 0..4096),
    ) {
        let ctx = Context::new();
        let mut dims = [0u32; 15];
        for k in 0..in_ch as usize {
            dims[k] = grid_pick[k];
        }
        let mut n: usize = dims[..in_ch as usize].iter().map(|&d| d as usize).product::<usize>() * out_ch as usize;
        if n > 8192 {
            // Too many nodes for a quick case: fall back to a 2-node grid instead of discarding the case.
            dims[..in_ch as usize].fill(2);
            n = (1usize << in_ch) * out_ch as usize;
        }
        let table: Vec<f32> = (0..n).map(|k| f32::from_bits(*words.get(k).unwrap_or(&(k as u32)))).collect();
        let rust = Stage::alloc_clut_float_granular(&ctx, &dims[..in_ch as usize], in_ch, out_ch, Some(&table));
        let mut out = vec![0u8; OUT];
        let mut out_len = 0u32;
        let c = unsafe { ref_mpec_write(dims.as_ptr(), in_ch, out_ch, table.as_ptr(), out.as_mut_ptr(), OUT as u32, &mut out_len) };
        match rust {
            Ok(s) => {
                prop_assert_eq!(c, 1);
                prop_assert_eq!(rust_clut_bytes(&s), &out[..out_len as usize]);
            }
            Err(_) => prop_assert_eq!(c, -1),
        }
    }
}
