//! Differential tests: `lcms_core::io::codec` against the C primitives of `src/cmsplugin.c`. All of them are
//! exported symbols, so no shim is needed. The byte streams come from the C memory and NULL handlers of
//! `src/cmsio0.c`, driven through the public `cmsIOHANDLER` vtable (mirror of `struct _cms_io_handler`).
//! `_cmsGetTime` runs against the fixed clock of `lcms-diff` (`time()` is redirected). Unit: io-codec.
use core::ffi::{c_char, c_void};
use lcms_core::io::codec::*;
use lcms_core::io::{IoHandler, MemIo, NullIo};
use lcms_core::sig::TagTypeSig;
use lcms_core::types::{CieXyz, DateTime};
use lcms_diff::ffi::Tm;
use lcms_diff::set_fixed_time;
use proptest::prelude::*;
use proptest::test_runner::{TestCaseError, TestCaseResult};
use std::ptr::null_mut;

/// Mirror of `struct _cms_io_handler` (lcms2_plugin.h). `cmsBool` is `int`, `cmsMAX_PATH` is 256.
#[repr(C)]
pub struct CIoHandler {
    stream: *mut c_void,
    context_id: *mut c_void,
    used_space: u32,
    reported_size: u32,
    physical_file: [c_char; 256],
    read: Option<unsafe extern "C" fn(*mut CIoHandler, *mut c_void, u32, u32) -> u32>,
    seek: Option<unsafe extern "C" fn(*mut CIoHandler, u32) -> i32>,
    close: Option<unsafe extern "C" fn(*mut CIoHandler) -> i32>,
    tell: Option<unsafe extern "C" fn(*mut CIoHandler) -> u32>,
    write: Option<unsafe extern "C" fn(*mut CIoHandler, u32, *const c_void) -> i32>,
}

/// Mirror of `cmsCIEXYZ` (three doubles).
#[repr(C)]
#[derive(Clone, Copy, Default)]
#[allow(non_snake_case)]
pub struct CXyz {
    X: f64,
    Y: f64,
    Z: f64,
}

extern "C" {
    fn cmsOpenIOhandlerFromNULL(ctx: *mut c_void) -> *mut CIoHandler;
    fn cmsOpenIOhandlerFromMem(
        ctx: *mut c_void,
        buf: *mut c_void,
        size: u32,
        mode: *const c_char,
    ) -> *mut CIoHandler;
    fn cmsCloseIOhandler(io: *mut CIoHandler) -> i32;

    fn _cmsReadUInt8Number(io: *mut CIoHandler, n: *mut u8) -> i32;
    fn _cmsReadUInt16Number(io: *mut CIoHandler, n: *mut u16) -> i32;
    fn _cmsReadUInt16Array(io: *mut CIoHandler, n: u32, array: *mut u16) -> i32;
    fn _cmsReadUInt32Number(io: *mut CIoHandler, n: *mut u32) -> i32;
    fn _cmsReadUInt64Number(io: *mut CIoHandler, n: *mut u64) -> i32;
    fn _cmsReadFloat32Number(io: *mut CIoHandler, n: *mut f32) -> i32;
    fn _cmsRead15Fixed16Number(io: *mut CIoHandler, n: *mut f64) -> i32;
    fn _cmsReadXYZNumber(io: *mut CIoHandler, xyz: *mut CXyz) -> i32;
    fn _cmsWriteUInt8Number(io: *mut CIoHandler, n: u8) -> i32;
    fn _cmsWriteUInt16Number(io: *mut CIoHandler, n: u16) -> i32;
    fn _cmsWriteUInt16Array(io: *mut CIoHandler, n: u32, array: *const u16) -> i32;
    fn _cmsWriteUInt32Number(io: *mut CIoHandler, n: u32) -> i32;
    fn _cmsWriteUInt64Number(io: *mut CIoHandler, n: *mut u64) -> i32;
    fn _cmsWriteFloat32Number(io: *mut CIoHandler, n: f32) -> i32;
    fn _cmsWrite15Fixed16Number(io: *mut CIoHandler, n: f64) -> i32;
    fn _cmsWriteXYZNumber(io: *mut CIoHandler, xyz: *const CXyz) -> i32;
    fn _cmsReadTypeBase(io: *mut CIoHandler) -> u32;
    fn _cmsWriteTypeBase(io: *mut CIoHandler, sig: u32) -> i32;
    fn _cmsReadAlignment(io: *mut CIoHandler) -> i32;
    fn _cmsWriteAlignment(io: *mut CIoHandler) -> i32;
    fn _cmsDecodeDateTimeNumber(src: *const [u8; 12], dst: *mut Tm);
    fn _cmsEncodeDateTimeNumber(dst: *mut [u8; 12], src: *const Tm);
    fn _cmsGetTime(tm: *mut Tm) -> i32;
    fn _cmsIOPrintf(io: *mut CIoHandler, fmt: *const c_char, ...) -> i32;
}

/// An open C handler. Dropping it calls `cmsCloseIOhandler`, so declare the backing buffer before it.
struct CIo(*mut CIoHandler);

impl CIo {
    fn null() -> Self {
        // SAFETY: NULL context selects the default context, as the C API documents.
        let h = unsafe { cmsOpenIOhandlerFromNULL(null_mut()) };
        assert!(!h.is_null());
        CIo(h)
    }

    /// `"r"` copies the block. `"w"` writes into `buf` in place, so `buf` must outlive the handler.
    fn mem(buf: *mut c_void, size: u32, mode: &[u8]) -> Option<Self> {
        assert_eq!(mode.last(), Some(&0));
        // SAFETY: the caller keeps `buf` alive for the handler's lifetime.
        let h = unsafe { cmsOpenIOhandlerFromMem(null_mut(), buf, size, mode.as_ptr().cast()) };
        (!h.is_null()).then(|| CIo(h))
    }

    fn read_raw(&mut self, size: u32, count: u32, buf: *mut c_void) -> u32 {
        // SAFETY: live handler; `buf` holds `size * count` bytes whenever C writes to it.
        unsafe { ((*self.0).read.expect("Read"))(self.0, buf, size, count) }
    }
    fn seek(&mut self, off: u32) -> bool {
        // SAFETY: live handler.
        unsafe { ((*self.0).seek.expect("Seek"))(self.0, off) != 0 }
    }
    fn tell(&self) -> u32 {
        // SAFETY: live handler.
        unsafe { ((*self.0).tell.expect("Tell"))(self.0) }
    }
    fn used(&self) -> u32 {
        // SAFETY: live handler.
        unsafe { (*self.0).used_space }
    }
    fn ptr(&self) -> *mut CIoHandler {
        self.0
    }
}

impl Drop for CIo {
    fn drop(&mut self) {
        // SAFETY: each handler is closed exactly once, here.
        unsafe {
            cmsCloseIOhandler(self.0);
        }
    }
}

fn zero_xyz() -> CXyz {
    CXyz::default()
}

fn to_cxyz(x: &CieXyz) -> CXyz {
    CXyz { X: x.X, Y: x.Y, Z: x.Z }
}

fn xyz_bits(x: &CieXyz) -> [u64; 3] {
    [x.X.to_bits(), x.Y.to_bits(), x.Z.to_bits()]
}

fn cxyz_bits(x: &CXyz) -> [u64; 3] {
    [x.X.to_bits(), x.Y.to_bits(), x.Z.to_bits()]
}

/// Maps a `DateTime` to the `struct tm` the C encoder expects (year - 1900, month - 1).
fn tm_from(d: &DateTime) -> Tm {
    Tm {
        tm_year: d.year as i32 - 1900,
        tm_mon: d.month as i32 - 1,
        tm_mday: d.day as i32,
        tm_hour: d.hours as i32,
        tm_min: d.minutes as i32,
        tm_sec: d.seconds as i32,
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------------------------------------
// Read sequences over a shared byte stream.
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum ReadOp {
    U8,
    U16,
    U32,
    U64,
    F32,
    S15,
    Xyz,
    Array(u32),
    Skip(u32),
    TypeBase,
    Alignment,
    Date,
    Seek(u32),
}

fn read_op() -> impl Strategy<Value = ReadOp> {
    prop_oneof![
        2 => Just(ReadOp::U8),
        2 => Just(ReadOp::U16),
        2 => Just(ReadOp::U32),
        1 => Just(ReadOp::U64),
        2 => Just(ReadOp::F32),
        2 => Just(ReadOp::S15),
        1 => Just(ReadOp::Xyz),
        2 => (0u32..=4).prop_map(ReadOp::Array),
        1 => (0u32..=4).prop_map(ReadOp::Skip),
        1 => Just(ReadOp::TypeBase),
        1 => Just(ReadOp::Alignment),
        1 => Just(ReadOp::Date),
        1 => (0u32..=50).prop_map(ReadOp::Seek),
    ]
}

/// Runs one read op on both sides and compares the result and the position.
fn run_read(op: &ReadOp, r: &mut MemIo, c: &mut CIo) -> TestCaseResult {
    match op {
        ReadOp::U8 => {
            let rr = read_u8(r);
            let mut v = 0u8;
            let ret = unsafe { _cmsReadUInt8Number(c.ptr(), &mut v) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
            if let Ok(x) = rr {
                prop_assert_eq!(x, v);
            }
        }
        ReadOp::U16 => {
            let rr = read_u16(r);
            let mut v = 0u16;
            let ret = unsafe { _cmsReadUInt16Number(c.ptr(), &mut v) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
            if let Ok(x) = rr {
                prop_assert_eq!(x, v);
            }
        }
        ReadOp::U32 => {
            let rr = read_u32(r);
            let mut v = 0u32;
            let ret = unsafe { _cmsReadUInt32Number(c.ptr(), &mut v) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
            if let Ok(x) = rr {
                prop_assert_eq!(x, v);
            }
        }
        ReadOp::U64 => {
            let rr = read_u64(r);
            let mut v = 0u64;
            let ret = unsafe { _cmsReadUInt64Number(c.ptr(), &mut v) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
            if let Ok(x) = rr {
                prop_assert_eq!(x, v);
            }
        }
        ReadOp::F32 => {
            let rr = read_f32(r);
            let mut v = 0f32;
            let ret = unsafe { _cmsReadFloat32Number(c.ptr(), &mut v) };
            prop_assert_eq!(rr.is_ok(), ret != 0, "float32 acceptance differs");
            if let Ok(x) = rr {
                prop_assert_eq!(x.to_bits(), v.to_bits());
            }
        }
        ReadOp::S15 => {
            let rr = read_s15f16(r);
            let mut v = 0f64;
            let ret = unsafe { _cmsRead15Fixed16Number(c.ptr(), &mut v) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
            if let Ok(x) = rr {
                prop_assert_eq!(x.to_bits(), v.to_bits());
            }
        }
        ReadOp::Xyz => {
            let rr = read_xyz(r);
            let mut v = zero_xyz();
            let ret = unsafe { _cmsReadXYZNumber(c.ptr(), &mut v) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
            if let Ok(x) = rr {
                prop_assert_eq!(xyz_bits(&x), cxyz_bits(&v));
            }
        }
        ReadOp::Array(n) => {
            let mut out_r = vec![0xEEEEu16; *n as usize];
            let rr = read_u16_array(r, &mut out_r);
            let mut out_c = vec![0xEEEEu16; *n as usize];
            let ret = unsafe { _cmsReadUInt16Array(c.ptr(), *n, out_c.as_mut_ptr()) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
            // Partial output on failure must match too: C stores each element as it goes.
            prop_assert_eq!(out_r, out_c);
        }
        ReadOp::Skip(n) => {
            let rr = skip_u16_array(r, *n);
            let ret = unsafe { _cmsReadUInt16Array(c.ptr(), *n, null_mut()) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        ReadOp::TypeBase => {
            let before = c.tell();
            let rr = read_type_base(r);
            let raw = unsafe { _cmsReadTypeBase(c.ptr()) };
            // C reports a short read as 0 and does not advance, so success shows up as a moved position.
            let c_ok = c.tell() == before.wrapping_add(8);
            prop_assert_eq!(rr.is_ok(), c_ok);
            match rr {
                Ok(sig) => prop_assert_eq!(sig.0, raw),
                Err(_) => prop_assert_eq!(raw, 0),
            }
        }
        ReadOp::Alignment => {
            let rr = read_alignment(r);
            let ret = unsafe { _cmsReadAlignment(c.ptr()) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        ReadOp::Date => {
            let rr = read_date_time_number(r);
            let mut raw = [0u8; 12];
            let got = c.read_raw(12, 1, raw.as_mut_ptr().cast());
            prop_assert_eq!(rr.is_ok(), got == 1);
            if let Ok(d) = rr {
                let mut tm = Tm::default();
                unsafe { _cmsDecodeDateTimeNumber(&raw, &mut tm) };
                prop_assert_eq!(d.year as i32, tm.tm_year + 1900);
                prop_assert_eq!(d.month as i32, tm.tm_mon + 1);
                prop_assert_eq!(d.day as i32, tm.tm_mday);
                prop_assert_eq!(d.hours as i32, tm.tm_hour);
                prop_assert_eq!(d.minutes as i32, tm.tm_min);
                prop_assert_eq!(d.seconds as i32, tm.tm_sec);
            }
        }
        ReadOp::Seek(p) => {
            let rs = r.seek(*p).is_ok();
            let cs = c.seek(*p);
            prop_assert_eq!(rs, cs);
        }
    }
    prop_assert_eq!(r.tell(), c.tell(), "position after {:?}", op);
    Ok(())
}

fn run_read_sequence(bytes: &[u8], ops: &[ReadOp]) -> TestCaseResult {
    let Some(mut c) = CIo::mem(bytes.as_ptr() as *mut c_void, bytes.len() as u32, b"r\0") else {
        // C refuses to open the block, so Rust must refuse it too.
        prop_assert!(MemIo::open_read(bytes).is_err());
        return Ok(());
    };
    let mut r = MemIo::open_read(bytes).map_err(|e| TestCaseError::fail(format!("open_read: {e}")))?;
    for op in ops {
        run_read(op, &mut r, &mut c)?;
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    /// Random primitive sequences over random streams: values, acceptance, partial output and positions.
    #[test]
    fn read_sequences_match_c(
        bytes in prop::collection::vec(any::<u8>(), 1..=48),
        ops in prop::collection::vec(read_op(), 1..=12),
    ) {
        run_read_sequence(&bytes, &ops)?;
    }

    /// Streams made of values near the interesting float32 and date boundaries.
    #[test]
    fn read_sequences_match_c_on_edge_words(
        words in prop::collection::vec(prop_oneof![
            4 => any::<u32>(),
            2 => 0u32..=2,
            1 => Just(0x7F80_0000u32),
            1 => Just(0xFF80_0000u32),
            1 => Just(0x7FC0_0000u32),
            1 => Just(0x007F_FFFFu32),
            1 => Just(0x0080_0000u32),
            1 => Just(0x7F7F_FFFFu32),
            1 => Just(1e20f32.to_bits()),
            1 => Just(1e20f32.to_bits() - 1),
            1 => Just((-1e20f32).to_bits()),
            1 => Just((-1e20f32).to_bits() + 1),
            1 => Just(0x0000_0000u32),
        ], 1..=8),
        ops in prop::collection::vec(read_op(), 1..=10),
    ) {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        run_read_sequence(&bytes, &ops)?;
    }
}

// ---------------------------------------------------------------------------------------------------------
// Write sequences into a fixed-size block.
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum WriteOp {
    U8(u8),
    U16(u16),
    Array(Vec<u16>),
    U32(u32),
    U64(u64),
    F32(u32),
    S15(f64),
    Xyz([f64; 3]),
    TypeBase(u32),
    Alignment,
    Printf(Vec<u8>),
    Date(DateTime),
    Seek(u32),
}

/// s15Fixed16 inputs inside the representable range, with half-unit ties and signed zeros.
fn s15_input() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => -32000.0f64..32000.0,
        2 => (-2_000_000i64..2_000_000).prop_map(|k| k as f64 / 131072.0),
        1 => Just(0.0f64),
        1 => Just(-0.0f64),
        1 => Just(1.0 / 65536.0 / 2.0),
        1 => Just(-1.0 / 65536.0 / 2.0),
    ]
}

fn write_op() -> impl Strategy<Value = WriteOp> {
    prop_oneof![
        2 => any::<u8>().prop_map(WriteOp::U8),
        2 => any::<u16>().prop_map(WriteOp::U16),
        2 => prop::collection::vec(any::<u16>(), 0..=4).prop_map(WriteOp::Array),
        2 => any::<u32>().prop_map(WriteOp::U32),
        1 => any::<u64>().prop_map(WriteOp::U64),
        2 => any::<u32>().prop_map(WriteOp::F32),
        2 => s15_input().prop_map(WriteOp::S15),
        1 => [s15_input(), s15_input(), s15_input()].prop_map(WriteOp::Xyz),
        1 => any::<u32>().prop_map(WriteOp::TypeBase),
        1 => Just(WriteOp::Alignment),
        2 => prop::collection::vec(prop_oneof![Just(b','), 0x20u8..0x7F], 0..=40).prop_map(WriteOp::Printf),
        1 => (any::<u16>(), any::<u16>(), any::<u16>(), any::<u16>(), any::<u16>(), any::<u16>())
            .prop_map(|(y, m, d, h, mi, s)| WriteOp::Date(DateTime { year: y, month: m, day: d, hours: h, minutes: mi, seconds: s })),
        1 => (0u32..=60).prop_map(WriteOp::Seek),
    ]
}

fn run_write(op: &WriteOp, w: &mut MemIo, c: &mut CIo) -> TestCaseResult {
    match op {
        WriteOp::U8(v) => {
            let rr = write_u8(w, *v);
            let ret = unsafe { _cmsWriteUInt8Number(c.ptr(), *v) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        WriteOp::U16(v) => {
            let rr = write_u16(w, *v);
            let ret = unsafe { _cmsWriteUInt16Number(c.ptr(), *v) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        WriteOp::Array(v) => {
            let rr = write_u16_array(w, v);
            let ret = unsafe { _cmsWriteUInt16Array(c.ptr(), v.len() as u32, v.as_ptr()) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        WriteOp::U32(v) => {
            let rr = write_u32(w, *v);
            let ret = unsafe { _cmsWriteUInt32Number(c.ptr(), *v) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        WriteOp::U64(v) => {
            let rr = write_u64(w, *v);
            let mut tmp = *v;
            let ret = unsafe { _cmsWriteUInt64Number(c.ptr(), &mut tmp) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        WriteOp::F32(bits) => {
            let f = f32::from_bits(*bits);
            let rr = write_f32(w, f);
            let ret = unsafe { _cmsWriteFloat32Number(c.ptr(), f) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        WriteOp::S15(v) => {
            let rr = write_s15f16(w, *v);
            let ret = unsafe { _cmsWrite15Fixed16Number(c.ptr(), *v) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        WriteOp::Xyz(v) => {
            let x = CieXyz { X: v[0], Y: v[1], Z: v[2] };
            let rr = write_xyz(w, &x);
            let cx = to_cxyz(&x);
            let ret = unsafe { _cmsWriteXYZNumber(c.ptr(), &cx) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        WriteOp::TypeBase(sig) => {
            let rr = write_type_base(w, TagTypeSig(*sig));
            let ret = unsafe { _cmsWriteTypeBase(c.ptr(), *sig) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        WriteOp::Alignment => {
            let rr = write_alignment(w);
            let ret = unsafe { _cmsWriteAlignment(c.ptr()) };
            prop_assert_eq!(rr.is_ok(), ret != 0);
        }
        WriteOp::Printf(text) => {
            let rr = io_printf(w, text);
            let mut z = text.clone();
            z.push(0);
            let ret = unsafe { _cmsIOPrintf(c.ptr(), b"%s\0".as_ptr().cast(), z.as_ptr() as *const c_char) };
            prop_assert_eq!(rr.is_ok(), ret != 0, "printf of {} bytes", text.len());
        }
        WriteOp::Date(d) => {
            let rr = write_date_time_number(w, d);
            let mut raw = [0u8; 12];
            unsafe { _cmsEncodeDateTimeNumber(&mut raw, &tm_from(d)) };
            let got = c.write_raw_12(&raw);
            prop_assert_eq!(rr.is_ok(), got);
        }
        WriteOp::Seek(p) => {
            let rs = w.seek(*p).is_ok();
            let cs = c.seek(*p);
            prop_assert_eq!(rs, cs);
        }
    }
    prop_assert_eq!(w.tell(), c.tell(), "position after {:?}", op);
    Ok(())
}

impl CIo {
    /// Writes 12 raw bytes through the vtable (C `Write(io, 12, raw)`).
    fn write_raw_12(&mut self, raw: &[u8; 12]) -> bool {
        // SAFETY: live handler; `raw` holds 12 bytes.
        unsafe { ((*self.0).write.expect("Write"))(self.0, 12, raw.as_ptr().cast()) != 0 }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    /// Random write sequences into a block of 0 to 48 bytes: acceptance, truncation, positions and final bytes.
    #[test]
    fn write_sequences_match_c(
        size in 0u32..=48,
        ops in prop::collection::vec(write_op(), 1..=12),
    ) {
        let mut cbuf = vec![0u8; size as usize];
        let mut w = MemIo::open_write(size).map_err(|e| TestCaseError::fail(format!("open_write: {e}")))?;
        {
            let Some(mut c) = CIo::mem(cbuf.as_mut_ptr().cast(), size, b"w\0") else {
                return Ok(());
            };
            for op in &ops {
                run_write(op, &mut w, &mut c)?;
            }
            prop_assert_eq!(w.used_space(), c.used(), "UsedSpace");
        }
        prop_assert_eq!(w.into_data(), cbuf);
    }
}

// ---------------------------------------------------------------------------------------------------------
// Exhaustive and wide primitive sweeps.
// ---------------------------------------------------------------------------------------------------------

#[test]
fn u16_exhaustive_read_and_write_match_c() {
    for v in 0..=u16::MAX {
        // Write: both sides produce the same two big-endian bytes.
        let mut w = MemIo::open_write(2).unwrap();
        write_u16(&mut w, v).unwrap();
        let mut cbuf = [0u8; 2];
        let c = CIo::mem(cbuf.as_mut_ptr().cast(), 2, b"w\0").unwrap();
        assert_eq!(unsafe { _cmsWriteUInt16Number(c.ptr(), v) }, 1);
        drop(c);
        assert_eq!(w.into_data(), cbuf.to_vec(), "write {v:#06x}");
        // Read: the same two bytes give the same value on both sides.
        let bytes = v.to_be_bytes();
        let mut r = MemIo::open_read(&bytes).unwrap();
        let c = CIo::mem(bytes.as_ptr() as *mut c_void, 2, b"r\0").unwrap();
        let mut out = 0u16;
        assert_eq!(unsafe { _cmsReadUInt16Number(c.ptr(), &mut out) }, 1);
        assert_eq!(read_u16(&mut r).unwrap(), out, "read {v:#06x}");
    }
}

/// One 32-bit pattern through `_cmsReadFloat32Number`: acceptance and bits must match. Both sides open a
/// fresh 4-byte stream, because the C handler copies its block.
fn float32_case(bits: u32) -> TestCaseResult {
    let block = bits.to_be_bytes();
    let mut r = MemIo::open_read(&block).unwrap();
    let c = CIo::mem(block.as_ptr() as *mut c_void, 4, b"r\0").unwrap();
    let rr = read_f32(&mut r);
    let mut v = 0f32;
    let ret = unsafe { _cmsReadFloat32Number(c.ptr(), &mut v) };
    prop_assert_eq!(rr.is_ok(), ret != 0, "acceptance for {:#010x}", bits);
    if let Ok(x) = rr {
        prop_assert_eq!(x.to_bits(), v.to_bits(), "value for {:#010x}", bits);
    }
    Ok(())
}

#[test]
fn float32_read_edges_match_c() {
    let mut words: Vec<u32> = vec![
        0,
        1,
        0x007F_FFFF,
        0x0080_0000,
        0x7F7F_FFFF,
        0x7F80_0000,
        0xFF80_0000,
        0x7FC0_0000,
        0xFFC0_0000,
        0x8000_0000,
        0x8000_0001,
        0x7F7F_FFFE,
        0x3F80_0000,
    ];
    for d in -4i32..=4 {
        words.push(1e20f32.to_bits().wrapping_add(d as u32));
        words.push((-1e20f32).to_bits().wrapping_add(d as u32));
    }
    for w in words {
        float32_case(w).unwrap();
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100_000))]

    /// 100000 random 32-bit patterns through `_cmsReadFloat32Number`.
    #[test]
    fn float32_read_matches_c(bits in any::<u32>()) {
        float32_case(bits)?;
    }

    /// `_cmsRead15Fixed16Number` and `_cmsReadXYZNumber` over random 32-bit words (every value is in range).
    #[test]
    fn s15f16_and_xyz_reads_match_c(words in prop::array::uniform3(any::<u32>())) {
        let block: Vec<u8> = words.iter().flat_map(|w| w.to_be_bytes()).collect();
        let mut r = MemIo::open_read(&block).unwrap();
        let c = CIo::mem(block.as_ptr() as *mut c_void, 12, b"r\0").unwrap();
        let mut d = 0f64;
        prop_assert_eq!(unsafe { _cmsRead15Fixed16Number(c.ptr(), &mut d) } != 0, true);
        prop_assert_eq!(read_s15f16(&mut r).unwrap().to_bits(), d.to_bits());
        let c2 = CIo::mem(block.as_ptr() as *mut c_void, 12, b"r\0").unwrap();
        let mut x = zero_xyz();
        prop_assert_eq!(unsafe { _cmsReadXYZNumber(c2.ptr(), &mut x) } != 0, true);
        let mut r2 = MemIo::open_read(&block).unwrap();
        prop_assert_eq!(xyz_bits(&read_xyz(&mut r2).unwrap()), cxyz_bits(&x));
    }

    /// `_cmsWrite15Fixed16Number` and `_cmsWriteXYZNumber` over in-range doubles: the bytes must match.
    #[test]
    fn s15f16_and_xyz_writes_match_c(v in prop::array::uniform3(s15_input())) {
        let mut cbuf = [0u8; 12];
        let mut w = MemIo::open_write(12).unwrap();
        {
            let c = CIo::mem(cbuf.as_mut_ptr().cast(), 12, b"w\0").unwrap();
            let ret = unsafe { _cmsWrite15Fixed16Number(c.ptr(), v[0]) };
            prop_assert!(ret != 0);
            drop(c);
        }
        write_s15f16(&mut w, v[0]).unwrap();
        prop_assert_eq!(&w.into_data()[..4], &cbuf[..4]);

        let x = CieXyz { X: v[0], Y: v[1], Z: v[2] };
        let mut cbuf = [0u8; 12];
        {
            let c = CIo::mem(cbuf.as_mut_ptr().cast(), 12, b"w\0").unwrap();
            let cx = to_cxyz(&x);
            let ret = unsafe { _cmsWriteXYZNumber(c.ptr(), &cx) };
            prop_assert!(ret != 0);
        }
        let mut w = MemIo::open_write(12).unwrap();
        write_xyz(&mut w, &x).unwrap();
        prop_assert_eq!(w.into_data(), cbuf.to_vec());
    }

    /// `_cmsDecodeDateTimeNumber` over random 12-byte records, and `_cmsEncodeDateTimeNumber` over random
    /// fields. Every bit pattern is in range for the `u16` fields.
    #[test]
    fn date_time_decode_and_encode_match_c(raw in prop::array::uniform12(any::<u8>())) {
        let d = decode_date_time_number(&raw);
        let mut tm = Tm::default();
        unsafe { _cmsDecodeDateTimeNumber(&raw, &mut tm) };
        prop_assert_eq!(d.year as i32, tm.tm_year + 1900);
        prop_assert_eq!(d.month as i32, tm.tm_mon + 1);
        prop_assert_eq!(d.day as i32, tm.tm_mday);
        prop_assert_eq!(d.hours as i32, tm.tm_hour);
        prop_assert_eq!(d.minutes as i32, tm.tm_min);
        prop_assert_eq!(d.seconds as i32, tm.tm_sec);

        let mut cenc = [0u8; 12];
        unsafe { _cmsEncodeDateTimeNumber(&mut cenc, &tm_from(&d)) };
        prop_assert_eq!(encode_date_time_number(&d), cenc);
        prop_assert_eq!(cenc, raw);
    }

    /// `_cmsWriteFloat32Number` writes the raw bits, NaN payloads included.
    #[test]
    fn float32_write_matches_c(bits in any::<u32>()) {
        let mut cbuf = [0u8; 4];
        {
            let c = CIo::mem(cbuf.as_mut_ptr().cast(), 4, b"w\0").unwrap();
            let ret = unsafe { _cmsWriteFloat32Number(c.ptr(), f32::from_bits(bits)) };
            prop_assert!(ret != 0);
        }
        let mut w = MemIo::open_write(4).unwrap();
        write_f32(&mut w, f32::from_bits(bits)).unwrap();
        prop_assert_eq!(w.into_data(), cbuf.to_vec());
    }

}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1_000))]

    /// `_cmsIOPrintf` on text of 0 to 2100 bytes: lengths near 2047 must be rejected on both sides, and
    /// commas must be replaced the same way.
    #[test]
    fn printf_matches_c(
        text in prop_oneof![
            3 => prop::collection::vec(prop_oneof![Just(b','), 0x20u8..0x7F], 0..=120),
            2 => prop::collection::vec(prop_oneof![Just(b','), 0x20u8..0x7F], 2040..=2050),
            1 => prop::collection::vec(prop_oneof![Just(b','), 0x20u8..0x7F], 0..=2100),
        ],
    ) {
        let mut cbuf = vec![0u8; 4096];
        let mut z = text.clone();
        z.push(0);
        let (c_ok, c_len) = {
            let c = CIo::mem(cbuf.as_mut_ptr().cast(), 4096, b"w\0").unwrap();
            let ret = unsafe { _cmsIOPrintf(c.ptr(), b"%s\0".as_ptr().cast(), z.as_ptr() as *const c_char) };
            (ret != 0, c.tell())
        };
        let mut w = MemIo::open_write(4096).unwrap();
        let rr = io_printf(&mut w, &text);
        prop_assert_eq!(rr.is_ok(), c_ok, "length {}", text.len());
        prop_assert_eq!(w.tell(), c_len);
        prop_assert_eq!(&w.into_data()[..c_len as usize], &cbuf[..c_len as usize]);
    }
}

/// Alignment through the NULL handler, from positions near 0 and near `u32::MAX`. The NULL handler keeps no
/// bytes, so only the position and the result are compared.
#[test]
fn alignment_on_null_handler_matches_c() {
    let edge: Vec<u32> = (0u32..=20).chain(0xFFFF_FFF0..=u32::MAX).collect();
    for &pos in &edge {
        for is_write in [false, true] {
            let mut r = NullIo::new();
            r.seek(pos).unwrap();
            let mut c = CIo::null();
            assert!(c.seek(pos));
            let (rr, ret) = if is_write {
                (write_alignment(&mut r).is_ok(), unsafe { _cmsWriteAlignment(c.ptr()) })
            } else {
                (read_alignment(&mut r).is_ok(), unsafe { _cmsReadAlignment(c.ptr()) })
            };
            assert_eq!(rr, ret != 0, "alignment result at {pos:#x} write={is_write}");
            assert_eq!(r.tell(), c.tell(), "position at {pos:#x} write={is_write}");
        }
    }
}

/// `_cmsGetTime` with a fixed clock against the pure `unix_to_datetime`. Only one test touches the global
/// clock, so the cases run in sequence here.
#[test]
fn unix_time_matches_c_gmtime() {
    // Years 0 to 9999, then years up to about 33700, which still fit a DateTime year.
    let mut times: Vec<i64> = (-62_167_219_200i64..=253_402_300_799).step_by(86_400 * 97 + 3_601).collect();
    times.extend([
        -62_167_219_200,
        -62_167_219_200 + 1,
        0,
        951_782_400,
        951_827_696,
        4_107_542_400,
        1_000_000_000_000,
    ]);
    for t in times {
        set_fixed_time(t);
        let mut tm = Tm::default();
        let ret = unsafe { _cmsGetTime(&mut tm) };
        assert_ne!(ret, 0, "_cmsGetTime failed at {t}");
        let got = unix_to_datetime(t).unwrap_or_else(|| panic!("unix_to_datetime({t}) out of range"));
        assert_eq!(got.year as i32, tm.tm_year + 1900, "year at {t}");
        assert_eq!(got.month as i32, tm.tm_mon + 1, "month at {t}");
        assert_eq!(got.day as i32, tm.tm_mday, "day at {t}");
        assert_eq!(got.hours as i32, tm.tm_hour, "hour at {t}");
        assert_eq!(got.minutes as i32, tm.tm_min, "minute at {t}");
        assert_eq!(got.seconds as i32, tm.tm_sec, "second at {t}");
    }
    // Outside 0..=65535 the Rust side returns None, while C still builds a tm. Check that those are the
    // only cases and that C agrees on the year.
    for t in [-62_167_219_201i64, -1_000_000_000_000_000, 1_000_000_000_000_000, 3_000_000_000_000_000] {
        set_fixed_time(t);
        let mut tm = Tm::default();
        assert_ne!(unsafe { _cmsGetTime(&mut tm) }, 0);
        let year = tm.tm_year as i64 + 1900;
        assert!(!(0..=65_535).contains(&year), "C year {year} at {t}");
        assert!(unix_to_datetime(t).is_none(), "year {year} at {t}");
    }
    set_fixed_time(lcms_diff::FIXED_TIME_DEFAULT);
}

#[test]
fn null_write_limit_matches_c_on_xyz_and_u64() {
    // A 12-byte write at 0xFFFFFFF8 passes the NULL limit check only when it fits, on both sides.
    for pos in [0xFFFF_FFF8u32, 0xFFFF_FFF4, 0] {
        let mut r = NullIo::new();
        r.seek(pos).unwrap();
        let x = CieXyz { X: 1.0, Y: 2.0, Z: 3.0 };
        let rr = write_xyz(&mut r, &x).is_ok();
        let mut c = CIo::null();
        c.seek(pos);
        let cx = to_cxyz(&x);
        let ret = unsafe { _cmsWriteXYZNumber(c.ptr(), &cx) };
        assert_eq!(rr, ret != 0, "xyz at {pos:#x}");
        assert_eq!(r.tell(), c.tell());
        let mut r = NullIo::new();
        r.seek(pos).unwrap();
        let rr = write_u64(&mut r, 7).is_ok();
        let mut c = CIo::null();
        c.seek(pos);
        let mut tmp = 7u64;
        let ret = unsafe { _cmsWriteUInt64Number(c.ptr(), &mut tmp) };
        assert_eq!(rr, ret != 0, "u64 at {pos:#x}");
        assert_eq!(r.tell(), c.tell());
    }
}

/// Full 2^32 sweep of `_cmsReadFloat32Number`. Slow, so it runs in the nightly job (`-- --include-ignored`).
#[test]
#[ignore = "exhaustive: 2^32 patterns, run with --release --include-ignored"]
fn float32_read_exhaustive_match_c() {
    for bits in 0..=u32::MAX {
        float32_case(bits).unwrap();
    }
}
