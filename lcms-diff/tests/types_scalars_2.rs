//! Differential tests for the types-scalars-2 unit: s15Fixed16 / u16Fixed16 arrays, signature, data,
//! dateTime and measurement tag types of `lcms_core::tagtypes::scalars2` against the static `Type_*` handlers
//! in src/cmstypes.c, reached through the shim TU `c/shim_cmstypes.c` (section types-scalars-2).
//!
//! Reads and writes compare success, position, item count and every byte or bit. Out-of-range inputs that are
//! UB in C (S15Fixed16 beyond +-32768, u16Fixed16 outside [0, 65536)) are excluded (PLAN D9).
#![allow(non_snake_case)]
use lcms_core::context::Context;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::tagtypes::scalars2::*;
use lcms_core::tagtypes::{HandlerCx, TagTypeHandler, TagValue};
use lcms_core::types::{CieXyz, DateTime, IccData, MeasurementConditions};
use lcms_diff as _; // links the C reference and the lcmsref_* libm exports
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn ref_s2_s15_read(
        buf: *const u8,
        size: u32,
        sot: u32,
        out: *mut f64,
        cap: u32,
        n: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_s2_u16f16_read(
        buf: *const u8,
        size: u32,
        sot: u32,
        out: *mut f64,
        cap: u32,
        n: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_s2_sig_read(buf: *const u8, size: u32, sot: u32, out: *mut u32, pos: *mut u32) -> i32;
    fn ref_s2_data_read(
        buf: *const u8,
        size: u32,
        sot: u32,
        flag: *mut u32,
        out: *mut u8,
        cap: u32,
        len: *mut u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_s2_dt_read(buf: *const u8, size: u32, sot: u32, f: *mut u32, pos: *mut u32) -> i32;
    fn ref_s2_mc_read(buf: *const u8, size: u32, sot: u32, u: *mut u32, d: *mut f64, pos: *mut u32) -> i32;

    fn ref_s2_s15_write(inp: *const f64, n: u32, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_s2_u16f16_write(inp: *const f64, n: u32, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_s2_sig_write(v: u32, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_s2_data_write(
        flag: u32,
        data: *const u8,
        len: u32,
        out: *mut u8,
        outsize: u32,
        pos: *mut u32,
    ) -> i32;
    fn ref_s2_dt_write(f: *const u32, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;
    fn ref_s2_mc_write(u: *const u32, d: *const f64, out: *mut u8, outsize: u32, pos: *mut u32) -> i32;

    fn ref_s2_dup_f64(which: i32, inp: *const f64, n: u32, out: *mut f64) -> i32;
    fn ref_s2_dup_sig(v: u32, n: u32, out: *mut u32) -> i32;
    fn ref_s2_dup_data(
        flag: u32,
        data: *const u8,
        len: u32,
        out_flag: *mut u32,
        out: *mut u8,
        cap: u32,
        out_len: *mut u32,
    ) -> i32;
    fn ref_s2_dup_dt(f: *const u32, out: *mut u32) -> i32;
    fn ref_s2_dup_mc(u: *const u32, d: *const f64, uo: *mut u32, dout: *mut f64) -> i32;
}

const CAP: usize = 64;

fn with_cx<R>(f: impl FnOnce(&HandlerCx) -> R) -> R {
    let ctx = Context::new();
    let cx = HandlerCx { ctx: &ctx, icc_version: 0x0400_0000 };
    f(&cx)
}

/// Writes through a Rust closure into a MemIo of `outsize` bytes. Returns (ok, pos, whole block).
fn r_write(outsize: u32, f: impl FnOnce(&mut MemIo) -> lcms_core::error::Result<()>) -> (bool, u32, Vec<u8>) {
    let mut io = MemIo::open_write(outsize).unwrap();
    let r = f(&mut io);
    (r.is_ok(), io.tell(), io.data().to_vec())
}

fn bits(v: &[f64]) -> Vec<u64> {
    v.iter().map(|x| x.to_bits()).collect()
}

/// S15Fixed16 values that stay inside the defined C range, with rounding boundaries.
fn s15_value() -> impl Strategy<Value = f64> {
    prop_oneof![
        -32000.0f64..32000.0,
        Just(0.0),
        Just(-0.0),
        Just(-32768.0),
        Just(32767.99998),
        (-2_000_000_000i32..2_000_000_000).prop_map(|k| k as f64 / 131072.0),
        (-2_000_000_000i32..2_000_000_000).prop_map(|k| k as f64 / 131072.0 + 1e-12),
    ]
}

/// u16Fixed16 values in the defined C range [0, 65536).
fn u16f16_value() -> impl Strategy<Value = f64> {
    prop_oneof![
        0.0f64..65535.9999,
        Just(0.0),
        Just(65535.999984741211),
        (0u32..u32::MAX).prop_map(|k| k as f64 / 65536.0),
        (0u32..u32::MAX).prop_map(|k| (k as f64 + 0.5) / 65536.0),
    ]
}

// ---------------------------------------------------------------------------------------------------------
// Reads
// ---------------------------------------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn s15_read_matches_c(bytes in proptest::collection::vec(any::<u8>(), 1..=64), sot in 0u32..=80) {
        let mut out = vec![0f64; CAP];
        let (mut n, mut pos) = (0u32, 0u32);
        let c = unsafe { ref_s2_s15_read(bytes.as_ptr(), bytes.len() as u32, sot, out.as_mut_ptr(), CAP as u32, &mut n, &mut pos) };
        let mut io = MemIo::open_read(&bytes).unwrap();
        let r = read_s15f16_array(&mut io, sot);
        prop_assert_eq!(r.is_ok(), c == 1, "ok sot={}", sot);
        prop_assert_eq!(io.tell(), pos, "pos sot={}", sot);
        if let Ok(v) = r {
            prop_assert_eq!(v.len() as u32, n);
            prop_assert_eq!(bits(&v), bits(&out[..v.len().min(CAP)]));
        }
    }

    #[test]
    fn u16f16_read_matches_c(bytes in proptest::collection::vec(any::<u8>(), 1..=64), sot in 0u32..=80) {
        let mut out = vec![0f64; CAP];
        let (mut n, mut pos) = (0u32, 0u32);
        let c = unsafe { ref_s2_u16f16_read(bytes.as_ptr(), bytes.len() as u32, sot, out.as_mut_ptr(), CAP as u32, &mut n, &mut pos) };
        let mut io = MemIo::open_read(&bytes).unwrap();
        let r = read_u16f16_array(&mut io, sot);
        prop_assert_eq!(r.is_ok(), c == 1, "ok sot={}", sot);
        prop_assert_eq!(io.tell(), pos);
        if let Ok(v) = r {
            prop_assert_eq!(v.len() as u32, n);
            prop_assert_eq!(bits(&v), bits(&out[..v.len().min(CAP)]));
        }
    }

    #[test]
    fn signature_read_matches_c(bytes in proptest::collection::vec(any::<u8>(), 1..=12), sot in 0u32..=16) {
        let (mut out, mut pos) = (0u32, 0u32);
        let c = unsafe { ref_s2_sig_read(bytes.as_ptr(), bytes.len() as u32, sot, &mut out, &mut pos) };
        let mut io = MemIo::open_read(&bytes).unwrap();
        let r = with_cx(|cx| SignatureType.read(cx, &mut io, sot));
        prop_assert_eq!(r.is_ok(), c == 1);
        prop_assert_eq!(io.tell(), pos);
        if let Ok((TagValue::Signature(s), n)) = r {
            prop_assert_eq!(n, 1);
            prop_assert_eq!(s, out);
        }
    }

    #[test]
    fn data_read_matches_c(bytes in proptest::collection::vec(any::<u8>(), 1..=48), sot in 0u32..=56) {
        let (mut flag, mut len, mut pos) = (0u32, 0u32, 0u32);
        let mut out = vec![0u8; CAP];
        let c = unsafe { ref_s2_data_read(bytes.as_ptr(), bytes.len() as u32, sot, &mut flag, out.as_mut_ptr(), CAP as u32, &mut len, &mut pos) };
        let mut io = MemIo::open_read(&bytes).unwrap();
        let r = read_data(&mut io, sot);
        prop_assert_eq!(r.is_ok(), c == 1, "ok sot={}", sot);
        prop_assert_eq!(io.tell(), pos, "pos sot={}", sot);
        if let Ok(d) = r {
            prop_assert_eq!(d.flag, flag);
            prop_assert_eq!(d.data.len() as u32, len);
            prop_assert_eq!(&d.data[..], &out[..d.data.len().min(CAP)]);
        }
    }

    #[test]
    fn date_time_read_matches_c(bytes in proptest::collection::vec(any::<u8>(), 1..=16), sot in 0u32..=20) {
        let (mut f, mut pos) = ([0u32; 6], 0u32);
        let c = unsafe { ref_s2_dt_read(bytes.as_ptr(), bytes.len() as u32, sot, f.as_mut_ptr(), &mut pos) };
        let mut io = MemIo::open_read(&bytes).unwrap();
        let r = read_date_time(&mut io);
        prop_assert_eq!(r.is_ok(), c == 1);
        prop_assert_eq!(io.tell(), pos);
        if let Ok(d) = r {
            prop_assert_eq!(
                [d.year as u32, d.month as u32, d.day as u32, d.hours as u32, d.minutes as u32, d.seconds as u32],
                f
            );
        }
    }

    #[test]
    fn measurement_read_matches_c(bytes in proptest::collection::vec(any::<u8>(), 1..=40), sot in 0u32..=48) {
        let (mut u, mut d, mut pos) = ([0u32; 3], [0f64; 4], 0u32);
        let c = unsafe { ref_s2_mc_read(bytes.as_ptr(), bytes.len() as u32, sot, u.as_mut_ptr(), d.as_mut_ptr(), &mut pos) };
        let mut io = MemIo::open_read(&bytes).unwrap();
        let r = read_measurement(&mut io);
        prop_assert_eq!(r.is_ok(), c == 1, "ok len={}", bytes.len());
        prop_assert_eq!(io.tell(), pos);
        if let Ok(m) = r {
            prop_assert_eq!([m.observer, m.geometry, m.illuminant_type], u);
            prop_assert_eq!(
                bits(&[m.backing.X, m.backing.Y, m.backing.Z, m.flare]),
                bits(&d)
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Writes
// ---------------------------------------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]

    #[test]
    fn s15_write_matches_c(vals in proptest::collection::vec(s15_value(), 0..=8), outsize in 1u32..=40) {
        let mut c_out = vec![0u8; outsize as usize];
        let mut pos = 0u32;
        let c = unsafe { ref_s2_s15_write(vals.as_ptr(), vals.len() as u32, c_out.as_mut_ptr(), outsize, &mut pos) };
        let (ok, rpos, rout) = r_write(outsize, |io| write_s15f16_array(io, &vals));
        prop_assert_eq!(ok, c == 1);
        prop_assert_eq!(rpos, pos);
        prop_assert_eq!(rout, c_out);
    }

    #[test]
    fn u16f16_write_matches_c(vals in proptest::collection::vec(u16f16_value(), 0..=8), outsize in 1u32..=40) {
        let mut c_out = vec![0u8; outsize as usize];
        let mut pos = 0u32;
        let c = unsafe { ref_s2_u16f16_write(vals.as_ptr(), vals.len() as u32, c_out.as_mut_ptr(), outsize, &mut pos) };
        let (ok, rpos, rout) = r_write(outsize, |io| write_u16f16_array(io, &vals));
        prop_assert_eq!(ok, c == 1);
        prop_assert_eq!(rpos, pos);
        prop_assert_eq!(rout, c_out);
    }

    #[test]
    fn signature_write_matches_c(v in any::<u32>(), outsize in 1u32..=8) {
        let mut c_out = vec![0u8; outsize as usize];
        let mut pos = 0u32;
        let c = unsafe { ref_s2_sig_write(v, c_out.as_mut_ptr(), outsize, &mut pos) };
        let (ok, rpos, rout) = with_cx(|cx| r_write(outsize, |io| SignatureType.write(cx, io, &TagValue::Signature(v), 1)));
        prop_assert_eq!(ok, c == 1);
        prop_assert_eq!(rpos, pos);
        prop_assert_eq!(rout, c_out);
    }

    #[test]
    fn data_write_matches_c(flag in any::<u32>(), data in proptest::collection::vec(any::<u8>(), 0..=40), outsize in 1u32..=64) {
        let mut c_out = vec![0u8; outsize as usize];
        let mut pos = 0u32;
        let c = unsafe { ref_s2_data_write(flag, data.as_ptr(), data.len() as u32, c_out.as_mut_ptr(), outsize, &mut pos) };
        let d = IccData { flag, data };
        let (ok, rpos, rout) = with_cx(|cx| r_write(outsize, |io| DataType.write(cx, io, &TagValue::IccData(d.clone()), 1)));
        prop_assert_eq!(ok, c == 1);
        prop_assert_eq!(rpos, pos);
        prop_assert_eq!(rout, c_out);
    }

    #[test]
    fn date_time_write_matches_c(f in proptest::array::uniform6(any::<u16>()), outsize in 1u32..=16) {
        let fc: [u32; 6] = f.map(|x| x as u32);
        let mut c_out = vec![0u8; outsize as usize];
        let mut pos = 0u32;
        let c = unsafe { ref_s2_dt_write(fc.as_ptr(), c_out.as_mut_ptr(), outsize, &mut pos) };
        let d = DateTime { year: f[0], month: f[1], day: f[2], hours: f[3], minutes: f[4], seconds: f[5] };
        let (ok, rpos, rout) = with_cx(|cx| r_write(outsize, |io| DateTimeType.write(cx, io, &TagValue::DateTime(d), 1)));
        prop_assert_eq!(ok, c == 1);
        prop_assert_eq!(rpos, pos);
        prop_assert_eq!(rout, c_out);
    }

    #[test]
    fn measurement_write_matches_c(
        u in proptest::array::uniform3(any::<u32>()),
        d in proptest::array::uniform4(-30000.0f64..30000.0),
        outsize in 1u32..=40,
    ) {
        let mut c_out = vec![0u8; outsize as usize];
        let mut pos = 0u32;
        let c = unsafe { ref_s2_mc_write(u.as_ptr(), d.as_ptr(), c_out.as_mut_ptr(), outsize, &mut pos) };
        let m = MeasurementConditions {
            observer: u[0],
            geometry: u[1],
            illuminant_type: u[2],
            backing: CieXyz { X: d[0], Y: d[1], Z: d[2] },
            flare: d[3],
        };
        let (ok, rpos, rout) = with_cx(|cx| r_write(outsize, |io| MeasurementType.write(cx, io, &TagValue::Measurement(m), 1)));
        prop_assert_eq!(ok, c == 1);
        prop_assert_eq!(rpos, pos);
        prop_assert_eq!(rout, c_out);
    }
}

// ---------------------------------------------------------------------------------------------------------
// Dup
// ---------------------------------------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig::with_cases(10000))]

    #[test]
    fn f64_dup_matches_c(which in 0i32..2, vals in proptest::collection::vec(-40000.0f64..70000.0, 0..=8), n in 0u32..=8) {
        let n = n.min(vals.len() as u32);
        let mut out = vec![0f64; 8];
        let c = unsafe { ref_s2_dup_f64(which, vals.as_ptr(), n, out.as_mut_ptr()) };
        let v = TagValue::F64Array(vals.clone());
        let r = with_cx(|cx| {
            let _ = cx;
            if which == 0 { S15Fixed16Type.dup(&v, n) } else { U16Fixed16Type.dup(&v, n) }
        });
        prop_assert_eq!(r.is_ok(), c == 1, "dup which={} n={}", which, n);
        if let Ok(TagValue::F64Array(a)) = r {
            prop_assert_eq!(bits(&a), bits(&out[..n as usize]));
        }
    }

    #[test]
    fn signature_dup_matches_c(v in any::<u32>(), n in 0u32..=1) {
        let mut out = 0u32;
        let c = unsafe { ref_s2_dup_sig(v, n, &mut out) };
        let r = with_cx(|cx| {
            let _ = cx;
            SignatureType.dup(&TagValue::Signature(v), n)
        });
        prop_assert_eq!(r.is_ok(), c == 1);
        if let Ok(TagValue::Signature(s)) = r {
            prop_assert_eq!(s, out);
        }
    }

    #[test]
    fn data_dup_matches_c(flag in any::<u32>(), data in proptest::collection::vec(any::<u8>(), 0..=40)) {
        let (mut of, mut ol) = (0u32, 0u32);
        let mut out = vec![0u8; CAP];
        let c = unsafe { ref_s2_dup_data(flag, data.as_ptr(), data.len() as u32, &mut of, out.as_mut_ptr(), CAP as u32, &mut ol) };
        let d = IccData { flag, data: data.clone() };
        let r = with_cx(|cx| {
            let _ = cx;
            DataType.dup(&TagValue::IccData(d), 1)
        });
        prop_assert_eq!(r.is_ok(), c == 1);
        if let Ok(TagValue::IccData(x)) = r {
            prop_assert_eq!((x.flag, x.data.len() as u32), (of, ol));
            prop_assert_eq!(&x.data[..], &out[..x.data.len().min(CAP)]);
        }
    }

    #[test]
    fn date_time_and_measurement_dup_match_c(
        f in proptest::array::uniform6(any::<u16>()),
        u in proptest::array::uniform3(any::<u32>()),
        d in proptest::array::uniform4(-30000.0f64..30000.0),
    ) {
        let fc: [u32; 6] = f.map(|x| x as u32);
        let mut dt_out = [0u32; 6];
        prop_assert_eq!(unsafe { ref_s2_dup_dt(fc.as_ptr(), dt_out.as_mut_ptr()) }, 1);
        let dt = DateTime { year: f[0], month: f[1], day: f[2], hours: f[3], minutes: f[4], seconds: f[5] };
        let r = with_cx(|cx| {
            let _ = cx;
            DateTimeType.dup(&TagValue::DateTime(dt), 1)
        });
        match r {
            Ok(TagValue::DateTime(x)) => prop_assert_eq!(
                [x.year as u32, x.month as u32, x.day as u32, x.hours as u32, x.minutes as u32, x.seconds as u32],
                dt_out
            ),
            _ => prop_assert!(false, "dateTime dup failed"),
        }

        let mut mu = [0u32; 3];
        let mut md = [0f64; 4];
        prop_assert_eq!(unsafe { ref_s2_dup_mc(u.as_ptr(), d.as_ptr(), mu.as_mut_ptr(), md.as_mut_ptr()) }, 1);
        let m = MeasurementConditions {
            observer: u[0],
            geometry: u[1],
            illuminant_type: u[2],
            backing: CieXyz { X: d[0], Y: d[1], Z: d[2] },
            flare: d[3],
        };
        let r = with_cx(|cx| {
            let _ = cx;
            MeasurementType.dup(&TagValue::Measurement(m), 1)
        });
        match r {
            Ok(TagValue::Measurement(x)) => {
                prop_assert_eq!([x.observer, x.geometry, x.illuminant_type], mu);
                prop_assert_eq!(bits(&[x.backing.X, x.backing.Y, x.backing.Z, x.flare]), bits(&md));
            }
            _ => prop_assert!(false, "measurement dup failed"),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------
// Exhaustive and boundary cases
// ---------------------------------------------------------------------------------------------------------

/// Every u16 value in each of the six dateTime fields, the others fixed, read and written.
#[test]
fn date_time_fields_exhaustive() {
    let base = [2026u32, 11, 30, 9, 46, 5];
    let ctx = Context::new();
    let cx = HandlerCx { ctx: &ctx, icc_version: 0x0400_0000 };
    for field in 0..6 {
        for v in 0..=0xffffu32 {
            let mut f = base;
            f[field] = v;
            let mut buf = [0u8; 12];
            let mut pos = 0u32;
            let c = unsafe { ref_s2_dt_write(f.as_ptr(), buf.as_mut_ptr(), 12, &mut pos) };
            assert_eq!(c, 1);
            assert_eq!(pos, 12);
            let d = DateTime {
                year: f[0] as u16,
                month: f[1] as u16,
                day: f[2] as u16,
                hours: f[3] as u16,
                minutes: f[4] as u16,
                seconds: f[5] as u16,
            };
            let (ok, rpos, rout) = r_write(12, |io| DateTimeType.write(&cx, io, &TagValue::DateTime(d), 1));
            assert!(ok && rpos == 12 && rout[..] == buf[..], "field {field} value {v}");
            // And the reader on the same bytes.
            let (mut rf, mut rp) = ([0u32; 6], 0u32);
            let rc = unsafe { ref_s2_dt_read(buf.as_ptr(), 12, 12, rf.as_mut_ptr(), &mut rp) };
            let back = read_date_time(&mut MemIo::open_read(&buf).unwrap()).unwrap();
            assert_eq!(rc, 1);
            assert_eq!(back, d);
            assert_eq!(rf, f);
        }
    }
}

/// Data tag sizes 0..=512 over a fixed 600-byte block: every SizeOfTag boundary.
#[test]
fn data_size_boundaries_exhaustive() {
    let block: Vec<u8> = (0..600u32).map(|i| (i * 7 + 3) as u8).collect();
    for sot in 0..=512u32 {
        let (mut flag, mut len, mut pos) = (0u32, 0u32, 0u32);
        let mut out = vec![0u8; CAP];
        let c = unsafe {
            ref_s2_data_read(
                block.as_ptr(),
                block.len() as u32,
                sot,
                &mut flag,
                out.as_mut_ptr(),
                CAP as u32,
                &mut len,
                &mut pos,
            )
        };
        let mut io = MemIo::open_read(&block).unwrap();
        let r = read_data(&mut io, sot);
        assert_eq!(r.is_ok(), c == 1, "sot {sot}");
        assert_eq!(io.tell(), pos, "sot {sot}");
        if let Ok(d) = r {
            assert_eq!((d.flag, d.data.len() as u32), (flag, len), "sot {sot}");
        }
    }
    // Lengths around INT_MAX and the 32-bit wrap are refused by both.
    for sot in [0x7fff_fffbu32, 0x7fff_fffc, 0x8000_0003, 0x8000_0004, 0xffff_ffff] {
        let (mut flag, mut len, mut pos) = (0u32, 0u32, 0u32);
        let c = unsafe {
            ref_s2_data_read(
                block.as_ptr(),
                block.len() as u32,
                sot,
                &mut flag,
                std::ptr::null_mut(),
                0,
                &mut len,
                &mut pos,
            )
        };
        let r = read_data(&mut MemIo::open_read(&block).unwrap(), sot);
        assert_eq!(r.is_ok(), c == 1, "sot {sot:#x}");
    }
}

/// s15Fixed16 writes on a grid of 2^-16 steps and their half-way points, in the defined C range.
#[test]
fn s15_write_grid() {
    let mut vals = Vec::new();
    for k in -200_000i64..200_000 {
        vals.push(k as f64 / 65536.0);
        vals.push((k as f64 + 0.5) / 65536.0);
    }
    for chunk in vals.chunks(64) {
        let outsize = 4 * chunk.len() as u32;
        let mut c_out = vec![0u8; outsize as usize];
        let mut pos = 0u32;
        let c = unsafe {
            ref_s2_s15_write(chunk.as_ptr(), chunk.len() as u32, c_out.as_mut_ptr(), outsize, &mut pos)
        };
        let (ok, rpos, rout) = r_write(outsize, |io| write_s15f16_array(io, chunk));
        assert_eq!(ok, c == 1);
        assert_eq!(rpos, pos);
        assert_eq!(rout, c_out);
    }
}

/// u16Fixed16 writes over the 2^-16 grid across the full defined range, plus the half-way points.
#[test]
fn u16f16_write_grid() {
    let mut vals = Vec::new();
    for k in (0u32..0x1_0000 * 0x100).step_by(37) {
        vals.push(k as f64 / 65536.0);
        vals.push((k as f64 + 0.5) / 65536.0);
    }
    vals.push(65535.999984741211);
    for chunk in vals.chunks(64) {
        let outsize = 4 * chunk.len() as u32;
        let mut c_out = vec![0u8; outsize as usize];
        let mut pos = 0u32;
        let c = unsafe {
            ref_s2_u16f16_write(chunk.as_ptr(), chunk.len() as u32, c_out.as_mut_ptr(), outsize, &mut pos)
        };
        let (ok, rpos, rout) = r_write(outsize, |io| write_u16f16_array(io, chunk));
        assert_eq!(ok, c == 1);
        assert_eq!(rpos, pos);
        assert_eq!(rout, c_out);
    }
}

/// Hand-checked: 1.5 is 0x00018000 and 0.5/65536 rounds up to one unit. The C side agrees.
#[test]
fn u16f16_hand_values_match_c() {
    for (v, want) in
        [(1.5f64, [0u8, 1, 0x80, 0]), (0.5 / 65536.0, [0, 0, 0, 1]), (0.49 / 65536.0, [0, 0, 0, 0])]
    {
        let mut out = [0u8; 4];
        let mut pos = 0u32;
        let c = unsafe { ref_s2_u16f16_write(&v, 1, out.as_mut_ptr(), 4, &mut pos) };
        assert_eq!(c, 1);
        assert_eq!(out, want, "value {v}");
        let (ok, _, rout) = r_write(4, |io| write_u16f16_array(io, &[v]));
        assert!(ok);
        assert_eq!(rout, out.to_vec());
    }
}
