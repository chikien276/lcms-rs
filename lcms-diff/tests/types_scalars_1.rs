//! Differential tests for the types-scalars-1 unit: the XYZ, chromaticity, colorant order and uInt8/uInt32/
//! uInt64 array tag handlers of `lcms_core::tagtypes::scalars` against `Type_*` in src/cmstypes.c, reached
//! through the shim TU `c/shim_cmstypes.c`.
//!
//! Compared: success or failure, item count (on success), the stream position after the call (also on
//! failure), and the decoded values or written bytes, bit for bit.
#![allow(non_snake_case)]
use lcms_core::context::Context;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::tagtypes::scalars::*;
use lcms_core::tagtypes::{HandlerCx, TagTypeHandler, TagValue};
use lcms_core::types::{CieXyY, CieXyYTriple};
use lcms_diff as _; // links the C reference and the lcmsref_* libm exports
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_ts1_xyz_read(
        buf: *const u8,
        size: u32,
        sot: u32,
        out3: *mut f64,
        nitems: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_ts1_xyz_write(in3: *const f64, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_ts1_xyz_dup(in3: *const f64, out3: *mut f64) -> i32;
    fn ref_ts1_chrm_read(
        buf: *const u8,
        size: u32,
        sot: u32,
        out9: *mut f64,
        nitems: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_ts1_chrm_write(in9: *const f64, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_ts1_chrm_dup(in9: *const f64, out9: *mut f64) -> i32;
    fn ref_ts1_clro_read(
        buf: *const u8,
        size: u32,
        sot: u32,
        out16: *mut u8,
        nitems: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_ts1_clro_write(in16: *const u8, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_ts1_clro_dup(in16: *const u8, out16: *mut u8) -> i32;
    fn ref_ts1_u8_read(
        buf: *const u8,
        size: u32,
        sot: u32,
        out: *mut u8,
        outcap: u32,
        nitems: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_ts1_u8_write(input: *const u8, n: u32, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_ts1_u8_dup(input: *const u8, n: u32, out: *mut u8) -> i32;
    fn ref_ts1_u32_read(
        buf: *const u8,
        size: u32,
        sot: u32,
        out: *mut u32,
        outcap: u32,
        nitems: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_ts1_u32_write(input: *const u32, n: u32, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_ts1_u32_dup(input: *const u32, n: u32, out: *mut u32) -> i32;
    fn ref_ts1_u64_read(
        buf: *const u8,
        size: u32,
        sot: u32,
        out: *mut u64,
        outcap: u32,
        nitems: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_ts1_u64_write(input: *const u64, n: u32, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_ts1_u64_dup(input: *const u64, n: u32, out: *mut u64) -> i32;
}

fn ctx() -> &'static Context {
    Box::leak(Box::new(Context::new()))
}

fn hx() -> HandlerCx<'static> {
    HandlerCx { ctx: ctx(), icc_version: 0x0400_0000 }
}

/// Runs a Rust read on `bytes`. Returns (ok, nitems, pos, value).
fn rust_read<T: TagTypeHandler>(h: &T, bytes: &[u8], sot: u32) -> (bool, u32, u32, Option<TagValue>) {
    let mut io = MemIo::open_read(bytes).unwrap();
    let r = h.read(&hx(), &mut io, sot);
    let pos = io.tell();
    match r {
        Ok((v, n)) => (true, n, pos, Some(v)),
        Err(_) => (false, 0, pos, None),
    }
}

/// Runs a Rust write of `v` into a memory block of `outsize` bytes. Returns (ok, pos, block).
fn rust_write<T: TagTypeHandler>(h: &T, v: &TagValue, n: u32, outsize: u32) -> (bool, u32, Vec<u8>) {
    let mut io = MemIo::open_write(outsize).unwrap();
    let r = h.write(&hx(), &mut io, v, n);
    let pos = io.tell();
    (r.is_ok(), pos, io.into_data())
}

fn check_pos(rust_pos: u32, c_pos: u32, what: &str, bytes: &[u8]) {
    assert_eq!(rust_pos, c_pos, "{what}: stream position mismatch for {bytes:02x?}");
}

// ---------------------------------------------------------------------------------------------------------
// XYZ
// ---------------------------------------------------------------------------------------------------------

fn xyz_read_case(bytes: &[u8], sot: u32) {
    let mut c_out = [0f64; 3];
    let (mut c_n, mut c_pos) = (0u32, 0u32);
    let c_ok = unsafe {
        ref_ts1_xyz_read(bytes.as_ptr(), bytes.len() as u32, sot, c_out.as_mut_ptr(), &mut c_n, &mut c_pos)
    };
    let (ok, n, pos, v) = rust_read(&XyzHandler, bytes, sot);
    assert_eq!(ok, c_ok == 1, "XYZ read ok mismatch, bytes {bytes:02x?} sot {sot}");
    check_pos(pos, c_pos, "XYZ read", bytes);
    if ok {
        assert_eq!(n, c_n);
        let Some(TagValue::Xyz(x)) = v else { panic!("XYZ read returned another variant") };
        let r = [x.X, x.Y, x.Z];
        for i in 0..3 {
            assert_eq!(r[i].to_bits(), c_out[i].to_bits(), "XYZ[{i}] bits, bytes {bytes:02x?}");
        }
    }
}

#[test]
fn xyz_read_edge_lengths() {
    let base: Vec<u8> = (0..16u8).map(|i| i.wrapping_mul(37).wrapping_add(0x80)).collect();
    for len in 1..=16 {
        xyz_read_case(&base[..len], 12);
        xyz_read_case(&base[..len], 0);
    }
    // Negative and extreme s15Fixed16 values.
    for words in [[0x8000_0000u32, 0x7fff_ffff, 0xffff_ffff], [0, 1, 0x8000_0001]] {
        let mut b = Vec::new();
        for w in words {
            b.extend_from_slice(&w.to_be_bytes());
        }
        xyz_read_case(&b, 12);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10_000))]

    #[test]
    fn xyz_read_matches_c(bytes in proptest::collection::vec(any::<u8>(), 1..=16), sot in any::<u32>()) {
        xyz_read_case(&bytes, sot);
    }
}

/// XYZ inputs. The C double-to-s15Fixed16 cast is UB out of range (D9), so values stay well inside it.
/// s15.16 encodes about [-32768, 32768). C's `_cmsDoubleTo15Fixed16` casts out-of-range doubles to int (UB): x86-64
/// yields INT_MIN, arm64 saturates like lcms-core. Keep overflow inputs only where C is well-behaved in practice.
/// See DIVERGENCES.md (s15.16 overflow).
const S15_LIMIT: f64 = if cfg!(target_arch = "x86_64") { 32767.0 } else { 40_000.0 };

fn xyz_value() -> impl Strategy<Value = f64> {
    prop_oneof![
        -S15_LIMIT..S15_LIMIT,
        Just(0.0),
        Just(-0.0),
        Just(0.5 / 65536.0),
        Just(-0.5 / 65536.0),
        Just(1.0),
        Just(0.9642),
        Just(32767.0 + 65535.0 / 65536.0),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10_000))]

    #[test]
    fn xyz_write_matches_c(v in proptest::array::uniform3(xyz_value()), outsize in 1u32..=14) {
        let mut c_out = vec![0u8; outsize as usize];
        let mut c_pos = 0u32;
        let c_ok = unsafe { ref_ts1_xyz_write(v.as_ptr(), c_out.as_mut_ptr(), outsize, &mut c_pos) };
        let val = TagValue::Xyz(lcms_core::types::CieXyz { X: v[0], Y: v[1], Z: v[2] });
        let (ok, pos, block) = rust_write(&XyzHandler, &val, 1, outsize);
        prop_assert_eq!(ok, c_ok == 1);
        prop_assert_eq!(pos, c_pos);
        prop_assert_eq!(block, c_out);
    }

    #[test]
    fn xyz_dup_matches_c(v in proptest::array::uniform3(xyz_value())) {
        let mut c_out = [0f64; 3];
        let c_ok = unsafe { ref_ts1_xyz_dup(v.as_ptr(), c_out.as_mut_ptr()) };
        let val = TagValue::Xyz(lcms_core::types::CieXyz { X: v[0], Y: v[1], Z: v[2] });
        let d = XyzHandler.dup(&val, 1).unwrap();
        let TagValue::Xyz(x) = d else { panic!() };
        prop_assert_eq!(c_ok, 1);
        prop_assert_eq!([x.X.to_bits(), x.Y.to_bits(), x.Z.to_bits()], c_out.map(f64::to_bits));
    }
}

// ---------------------------------------------------------------------------------------------------------
// Chromaticity
// ---------------------------------------------------------------------------------------------------------

fn chrm_read_case(bytes: &[u8], sot: u32) {
    let mut c_out = [0f64; 9];
    let (mut c_n, mut c_pos) = (0u32, 0u32);
    let c_ok = unsafe {
        ref_ts1_chrm_read(bytes.as_ptr(), bytes.len() as u32, sot, c_out.as_mut_ptr(), &mut c_n, &mut c_pos)
    };
    let (ok, n, pos, v) = rust_read(&ChromaticityHandler, bytes, sot);
    assert_eq!(ok, c_ok == 1, "chrm read ok mismatch, sot {sot}, bytes {bytes:02x?}");
    check_pos(pos, c_pos, "chrm read", bytes);
    if ok {
        assert_eq!(n, c_n);
        let Some(TagValue::Chromaticity(t)) = v else { panic!("chrm read returned another variant") };
        let r = [t.Red.x, t.Red.y, t.Red.Y, t.Green.x, t.Green.y, t.Green.Y, t.Blue.x, t.Blue.y, t.Blue.Y];
        for i in 0..9 {
            assert_eq!(r[i].to_bits(), c_out[i].to_bits(), "chrm[{i}] bits, bytes {bytes:02x?}");
        }
    }
}

/// Header (nChans, table) followed by six s15Fixed16 values, with the given channel count.
fn chrm_bytes(n_chans: u16, tail: &[u8]) -> Vec<u8> {
    let mut b = n_chans.to_be_bytes().to_vec();
    b.extend_from_slice(&[0, 7]);
    b.extend_from_slice(tail);
    b
}

#[test]
fn chrm_read_exhaustive_channel_counts() {
    // Every nChans value at the three sizes that matter: 31, 32 (lcms1 recovery) and 33 bytes.
    let tail: Vec<u8> = (0..24u8).map(|i| i.wrapping_mul(29).wrapping_add(3)).collect();
    for n in 0..=0xffffu32 {
        let bytes = chrm_bytes(n as u16, &tail);
        for sot in [31u32, 32, 33] {
            chrm_read_case(&bytes, sot);
        }
    }
    // The lcms1 layout: nChans 0, a skipped u16, then nChans 3 and the table. Both 32 and 31 bytes.
    let mut lcms1 = vec![0u8, 0, 0, 0, 0, 3, 0, 7];
    lcms1.extend_from_slice(&tail);
    for sot in [31u32, 32, 33] {
        chrm_read_case(&lcms1, sot);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10_000))]

    #[test]
    fn chrm_read_random_bytes(bytes in proptest::collection::vec(any::<u8>(), 1..=40), sot in prop_oneof![Just(32u32), Just(28), Just(31), any::<u32>()]) {
        chrm_read_case(&bytes, sot);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10_000))]

    #[test]
    fn chrm_write_matches_c(
        xy in proptest::array::uniform6(xyz_value()),
        ys in proptest::array::uniform3(xyz_value()),
        outsize in 1u32..=30,
    ) {
        let v = [xy[0], xy[1], ys[0], xy[2], xy[3], ys[1], xy[4], xy[5], ys[2]];
        let mut c_out = vec![0u8; outsize as usize];
        let mut c_pos = 0u32;
        let c_ok = unsafe { ref_ts1_chrm_write(v.as_ptr(), c_out.as_mut_ptr(), outsize, &mut c_pos) };
        let t = CieXyYTriple {
            Red: CieXyY { x: v[0], y: v[1], Y: v[2] },
            Green: CieXyY { x: v[3], y: v[4], Y: v[5] },
            Blue: CieXyY { x: v[6], y: v[7], Y: v[8] },
        };
        let (ok, pos, block) = rust_write(&ChromaticityHandler, &TagValue::Chromaticity(t), 1, outsize);
        prop_assert_eq!(ok, c_ok == 1);
        prop_assert_eq!(pos, c_pos);
        prop_assert_eq!(block, c_out);
    }

    #[test]
    fn chrm_dup_matches_c(v in proptest::array::uniform9(xyz_value())) {
        let mut c_out = [0f64; 9];
        let c_ok = unsafe { ref_ts1_chrm_dup(v.as_ptr(), c_out.as_mut_ptr()) };
        let t = CieXyYTriple {
            Red: CieXyY { x: v[0], y: v[1], Y: v[2] },
            Green: CieXyY { x: v[3], y: v[4], Y: v[5] },
            Blue: CieXyY { x: v[6], y: v[7], Y: v[8] },
        };
        let d = ChromaticityHandler.dup(&TagValue::Chromaticity(t), 1).unwrap();
        let TagValue::Chromaticity(r) = d else { panic!() };
        prop_assert_eq!(c_ok, 1);
        let got = [r.Red.x, r.Red.y, r.Red.Y, r.Green.x, r.Green.y, r.Green.Y, r.Blue.x, r.Blue.y, r.Blue.Y];
        prop_assert_eq!(got.map(f64::to_bits), c_out.map(f64::to_bits));
    }
}

// ---------------------------------------------------------------------------------------------------------
// Colorant order
// ---------------------------------------------------------------------------------------------------------

fn clro_read_case(bytes: &[u8], sot: u32) {
    let mut c_out = [0u8; 16];
    let (mut c_n, mut c_pos) = (0u32, 0u32);
    let c_ok = unsafe {
        ref_ts1_clro_read(bytes.as_ptr(), bytes.len() as u32, sot, c_out.as_mut_ptr(), &mut c_n, &mut c_pos)
    };
    let (ok, n, pos, v) = rust_read(&ColorantOrderHandler, bytes, sot);
    assert_eq!(ok, c_ok == 1, "clro read ok mismatch, bytes {bytes:02x?}");
    check_pos(pos, c_pos, "clro read", bytes);
    if ok {
        assert_eq!(n, c_n);
        let Some(TagValue::ColorantOrder(o)) = v else { panic!("clro read returned another variant") };
        assert_eq!(&o[..], &c_out[..], "clro buffer, bytes {bytes:02x?}");
    }
}

#[test]
fn clro_read_exhaustive_counts() {
    // Counts 0..=20 and the large values around 16, followed by short, exact and long byte runs.
    let data: Vec<u8> = (0..24u8).map(|i| if i % 5 == 0 { 0xFF } else { i }).collect();
    for count in (0..=20u32).chain([0x8000_0000, 0xffff_ffff]) {
        let mut bytes = count.to_be_bytes().to_vec();
        bytes.extend_from_slice(&data);
        for len in [4usize, 4 + 1, 4 + 8, 4 + 16, 4 + 17, bytes.len()] {
            if len <= bytes.len() {
                clro_read_case(&bytes[..len], 0);
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10_000))]

    #[test]
    fn clro_read_random(count in prop_oneof![0u32..20, any::<u32>()], tail in proptest::collection::vec(any::<u8>(), 0..=24), sot in any::<u32>()) {
        let mut bytes = count.to_be_bytes().to_vec();
        bytes.extend_from_slice(&tail);
        clro_read_case(&bytes, sot);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10_000))]

    /// Holes (0xFF) are frequent, which exercises the count-versus-prefix quirk on write.
    #[test]
    fn clro_write_matches_c(
        v in proptest::collection::vec(prop_oneof![Just(0xFFu8), Just(0xFFu8), any::<u8>()], 16),
        outsize in 1u32..=24,
    ) {
        let mut c_out = vec![0u8; outsize as usize];
        let mut c_pos = 0u32;
        let c_ok = unsafe { ref_ts1_clro_write(v.as_ptr(), c_out.as_mut_ptr(), outsize, &mut c_pos) };
        let (ok, pos, block) = rust_write(&ColorantOrderHandler, &TagValue::ColorantOrder(v.clone()), 1, outsize);
        prop_assert_eq!(ok, c_ok == 1);
        prop_assert_eq!(pos, c_pos);
        prop_assert_eq!(block, c_out);
    }

    #[test]
    fn clro_dup_matches_c(v in proptest::collection::vec(any::<u8>(), 16)) {
        let mut c_out = [0u8; 16];
        let c_ok = unsafe { ref_ts1_clro_dup(v.as_ptr(), c_out.as_mut_ptr()) };
        let d = ColorantOrderHandler.dup(&TagValue::ColorantOrder(v.clone()), 1).unwrap();
        let TagValue::ColorantOrder(o) = d else { panic!() };
        prop_assert_eq!(c_ok, 1);
        prop_assert_eq!(&o[..], &c_out[..]);
    }
}

// ---------------------------------------------------------------------------------------------------------
// uInt8 / uInt32 / uInt64 arrays
// ---------------------------------------------------------------------------------------------------------

macro_rules! array_cases {
    ($mod_name:ident, $T:ty, $handler:ident, $variant:ident, $read:ident, $write:ident, $dup:ident, $elem:expr, $wrap_test:ident) => {
        mod $mod_name {
            use super::*;

            fn read_case(bytes: &[u8], sot: u32) {
                let cap = bytes.len() + 8;
                let mut c_out: Vec<$T> = vec![0 as $T; cap];
                let (mut c_n, mut c_pos) = (0u32, 0u32);
                let c_ok = unsafe {
                    $read(bytes.as_ptr(), bytes.len() as u32, sot, c_out.as_mut_ptr(), cap as u32, &mut c_n, &mut c_pos)
                };
                let (ok, n, pos, v) = rust_read(&$handler, bytes, sot);
                assert_eq!(ok, c_ok == 1, "read ok mismatch, sot {sot}, bytes {bytes:02x?}");
                check_pos(pos, c_pos, "array read", bytes);
                if ok {
                    assert_eq!(n, c_n, "item count mismatch, sot {sot}");
                    let Some(TagValue::$variant(a)) = v else { panic!("array read returned another variant") };
                    assert_eq!(a[..], c_out[..n as usize], "values, sot {sot}, bytes {bytes:02x?}");
                }
            }

            fn write_case(items: &[$T], n: u32, outsize: u32) {
                let mut c_out = vec![0u8; outsize as usize];
                let mut c_pos = 0u32;
                let c_ok = unsafe { $write(items.as_ptr(), n, c_out.as_mut_ptr(), outsize, &mut c_pos) };
                let (ok, pos, block) =
                    rust_write(&$handler, &TagValue::$variant(items.to_vec()), n, outsize);
                assert_eq!(ok, c_ok == 1, "write ok mismatch, n {n}");
                assert_eq!(pos, c_pos, "write position mismatch, n {n}");
                assert_eq!(block, c_out, "write bytes mismatch, n {n}");
            }

            #[test]
            fn read_edge_sizes() {
                let data: Vec<u8> = (0..40u8).map(|i| i.wrapping_mul(53).wrapping_add(11)).collect();
                for len in 0..=data.len() {
                    if len == 0 {
                        continue; // an empty memory block cannot be opened (C: malloc(0))
                    }
                    for sot in 0..=40u32 {
                        read_case(&data[..len], sot);
                    }
                }
                // Sizes over the 512 MiB calloc cap, and the 32-bit extremes.
                for sot in [0x2000_0000u32, 0x2000_0001, 0x7fff_ffff, 0xffff_fffe, 0xffff_ffff] {
                    read_case(&data, sot);
                }
            }

            proptest! {
                #![proptest_config(ProptestConfig::with_cases(10_000))]

                #[test]
                fn read_matches_c(bytes in proptest::collection::vec(any::<u8>(), 1..=64), sot in 0u32..=80) {
                    read_case(&bytes, sot);
                }

                #[test]
                fn write_matches_c(items in proptest::collection::vec(any::<$T>(), 0..=20), extra in 0usize..=20, outsize in 1u32..=96) {
                    let n = items.len().saturating_sub(extra / 4).min(items.len()) as u32;
                    write_case(&items, n, outsize);
                }

                #[test]
                fn dup_matches_c(items in proptest::collection::vec(any::<$T>(), 0..=20), n in 0u32..=20) {
                    if (n as usize) > items.len() {
                        return Ok(());
                    }
                    let mut c_out: Vec<$T> = vec![0 as $T; n as usize];
                    let c_ok = unsafe { $dup(items.as_ptr(), n, c_out.as_mut_ptr()) };
                    let r = $handler.dup(&TagValue::$variant(items.clone()), n);
                    prop_assert_eq!(r.is_ok(), c_ok == 1);
                    if let Ok(TagValue::$variant(a)) = r {
                        prop_assert_eq!(a, c_out);
                    }
                }
            }

            #[test]
            fn $wrap_test() {
                // Writes with no items write nothing and succeed, as in C.
                write_case(&[1 as $T, 2], 0, 4);
                // Trailing bytes after the last whole item are ignored.
                let bytes: Vec<u8> = (0..($elem * 3 + 1) as u8).collect();
                read_case(&bytes, $elem * 3 + 1);
            }
        }
    };
}

array_cases!(
    u8_arrays,
    u8,
    UInt8ArrayHandler,
    U8Array,
    ref_ts1_u8_read,
    ref_ts1_u8_write,
    ref_ts1_u8_dup,
    1,
    u8_trailing
);
array_cases!(
    u32_arrays,
    u32,
    UInt32ArrayHandler,
    U32Array,
    ref_ts1_u32_read,
    ref_ts1_u32_write,
    ref_ts1_u32_dup,
    4,
    u32_trailing
);
array_cases!(
    u64_arrays,
    u64,
    UInt64ArrayHandler,
    U64Array,
    ref_ts1_u64_read,
    ref_ts1_u64_write,
    ref_ts1_u64_dup,
    8,
    u64_trailing
);
