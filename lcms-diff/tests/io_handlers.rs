//! Differential tests: `lcms_core::io` (`NullIo`, `MemIo`) against the C NULL and memory handlers of
//! `src/cmsio0.c`, driven through the public `cmsIOHANDLER` vtable (lcms2_plugin.h). No shim is needed,
//! because both constructors are exported. Unit: io-handlers.
//!
//! The extern block is local to this file, as in `core_error.rs`. `ffi.rs` belongs to the diff-harness unit.
use core::ffi::{c_char, c_void};
use lcms_core::io::{close_io_handler, IoHandler, MemIo, NullIo};
// Pulls in the crate so the C reference archive (liblcms2ref.a) is passed to the linker.
use lcms_diff as _;
use proptest::prelude::*;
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

extern "C" {
    fn cmsOpenIOhandlerFromNULL(ctx: *mut c_void) -> *mut CIoHandler;
    fn cmsOpenIOhandlerFromMem(
        ctx: *mut c_void,
        buf: *mut c_void,
        size: u32,
        mode: *const c_char,
    ) -> *mut CIoHandler;
    fn cmsCloseIOhandler(io: *mut CIoHandler) -> i32;
}

/// An open C handler. Dropping it calls `cmsCloseIOhandler`, so declare the backing buffer before it.
struct CIo(*mut CIoHandler);

impl CIo {
    fn open_null() -> Self {
        // SAFETY: a NULL context selects the default context, as the C API documents.
        let h = unsafe { cmsOpenIOhandlerFromNULL(null_mut()) };
        assert!(!h.is_null());
        CIo(h)
    }

    /// `mode` is `b"r\0"` or `b"w\0"`. `buf` is borrowed for `'r` (copied) and written in place for `'w`.
    fn open_mem(buf: *mut c_void, size: u32, mode: &[u8]) -> Option<Self> {
        assert_eq!(mode.last(), Some(&0), "mode must be NUL-terminated");
        // SAFETY: `buf` stays valid for the lifetime of the handler (the caller keeps it alive).
        let h = unsafe { cmsOpenIOhandlerFromMem(null_mut(), buf, size, mode.as_ptr().cast()) };
        // Lazy: a NULL handle must not be wrapped, or its Drop would call cmsCloseIOhandler(NULL).
        (!h.is_null()).then(|| CIo(h))
    }

    fn read(&mut self, size: u32, count: u32, buf: *mut c_void) -> u32 {
        // SAFETY: `self.0` is a live handler and `buf` holds `size * count` bytes whenever C writes to it.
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
    fn write(&mut self, size: u32, data: *const c_void) -> bool {
        // SAFETY: live handler; `data` holds `size` bytes.
        unsafe { ((*self.0).write.expect("Write"))(self.0, size, data) != 0 }
    }
    fn used(&self) -> u32 {
        // SAFETY: live handler.
        unsafe { (*self.0).used_space }
    }
    fn reported(&self) -> u32 {
        // SAFETY: live handler.
        unsafe { (*self.0).reported_size }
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

/// u32 values that sit near the interesting boundaries: small, near `u32::MAX`, near `0x8000_0000`, random.
fn wide_u32() -> impl Strategy<Value = u32> {
    prop_oneof![
        4 => 0u32..=300,
        2 => (u32::MAX - 300)..=u32::MAX,
        1 => 0x7FFF_FFF0u32..=0x8000_0010,
        1 => any::<u32>(),
    ]
}

/// Item sizes and counts for reads, including zero, products that wrap, and products that fit.
fn item_count() -> impl Strategy<Value = u32> {
    prop_oneof![
        4 => 0u32..=12,
        1 => Just(0x10000u32),
        1 => Just(0x10001u32),
        1 => Just(0xFFFF_FFFFu32),
        1 => 0x7FFF_FFF0u32..=0x8000_0010,
        1 => any::<u32>(),
    ]
}

#[derive(Clone, Debug)]
enum NullOp {
    Write(usize),
    Seek(u32),
    Read(u32, u32),
    Tell,
}

fn null_op() -> impl Strategy<Value = NullOp> {
    prop_oneof![
        3 => (0usize..=40).prop_map(NullOp::Write),
        2 => wide_u32().prop_map(NullOp::Seek),
        2 => (item_count(), item_count()).prop_map(|(s, c)| NullOp::Read(s, c)),
        1 => Just(NullOp::Tell),
    ]
}

#[derive(Clone, Debug)]
enum MemReadOp {
    Read(u32, u32),
    Seek(u32),
    Write(Vec<u8>),
}

fn mem_read_op() -> impl Strategy<Value = MemReadOp> {
    prop_oneof![
        4 => (item_count(), item_count()).prop_map(|(s, c)| MemReadOp::Read(s, c)),
        2 => prop_oneof![0u32..=70, wide_u32()].prop_map(MemReadOp::Seek),
        1 => prop::collection::vec(any::<u8>(), 0..=12).prop_map(MemReadOp::Write),
    ]
}

#[derive(Clone, Debug)]
enum MemWriteOp {
    Write(Vec<u8>),
    Seek(u32),
}

fn mem_write_op() -> impl Strategy<Value = MemWriteOp> {
    prop_oneof![
        3 => prop::collection::vec(any::<u8>(), 0..=40).prop_map(MemWriteOp::Write),
        1 => prop_oneof![0u32..=70, wide_u32()].prop_map(MemWriteOp::Seek),
    ]
}

/// Products up to this size are checked byte for byte. Larger or wrapping products cannot write in C, because
/// the block is at most 64 bytes, so both sides get an untouched dummy buffer.
const MAX_CHECKED_READ: u32 = 4096;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    /// NULL handler: random sequences of Write, Seek, Read and Tell. Return values, Tell, UsedSpace and
    /// ReportedSize must match after every step.
    #[test]
    fn null_handler_matches_c(ops in prop::collection::vec(null_op(), 0..40)) {
        let mut c = CIo::open_null();
        let mut r = NullIo::new();
        let mut dummy = [0u8; 4];
        for op in &ops {
            match *op {
                NullOp::Write(n) => {
                    let data = vec![0x5Au8; n];
                    let cw = c.write(n as u32, data.as_ptr().cast());
                    let rw = r.write(&data).is_ok();
                    prop_assert_eq!(cw, rw, "write {} at pos {}", n, c.tell());
                }
                NullOp::Seek(o) => {
                    prop_assert_eq!(c.seek(o), r.seek(o).is_ok(), "seek {}", o);
                }
                NullOp::Read(s, n) => {
                    // NULLRead never looks at the buffer, so both sides may pass a dummy.
                    let cr = c.read(s, n, dummy.as_mut_ptr().cast());
                    let rr = r.read_items(s, n, &mut []).unwrap_or(0);
                    prop_assert_eq!(cr, rr, "read size {} count {}", s, n);
                }
                NullOp::Tell => {}
            }
            prop_assert_eq!(c.tell(), r.tell(), "tell after {:?}", op);
            prop_assert_eq!(c.used(), r.used_space(), "used after {:?}", op);
            prop_assert_eq!(c.reported(), r.reported_size(), "reported after {:?}", op);
        }
    }

    /// Memory handler in read mode: C copies the block. Reads, seeks and writes (into the copy) must agree,
    /// including overflowing products, zero counts, and reads past the end.
    #[test]
    fn mem_read_mode_matches_c(
        bytes in prop::collection::vec(any::<u8>(), 1..=64),
        ops in prop::collection::vec(mem_read_op(), 0..40),
    ) {
        let mut c = CIo::open_mem(bytes.as_ptr().cast_mut().cast(), bytes.len() as u32, b"r\0").unwrap();
        let mut r = MemIo::open_read(&bytes).unwrap();
        prop_assert_eq!(c.reported(), r.reported_size());
        for op in &ops {
            match op {
                MemReadOp::Read(s, n) => {
                    let len = match s.checked_mul(*n) {
                        Some(p) if p <= MAX_CHECKED_READ => p as usize,
                        _ => 0,
                    };
                    let mut cbuf = vec![0xEEu8; len.max(1)];
                    let mut rbuf = vec![0xEEu8; len];
                    let cr = c.read(*s, *n, cbuf.as_mut_ptr().cast());
                    let rr = r.read_items(*s, *n, &mut rbuf).unwrap_or(0);
                    prop_assert_eq!(cr, rr, "read size {} count {}", s, n);
                    prop_assert_eq!(&cbuf[..len], &rbuf[..], "read bytes size {} count {}", s, n);
                }
                MemReadOp::Seek(o) => {
                    prop_assert_eq!(c.seek(*o), r.seek(*o).is_ok(), "seek {}", o);
                }
                MemReadOp::Write(d) => {
                    let cw = c.write(d.len() as u32, d.as_ptr().cast());
                    let rw = r.write(d).is_ok();
                    prop_assert_eq!(cw, rw, "write {} bytes", d.len());
                }
            }
            prop_assert_eq!(c.tell(), r.tell(), "tell after {:?}", op);
            prop_assert_eq!(c.used(), r.used_space(), "used after {:?}", op);
        }
        // The whole block, as the handler now holds it, must match.
        prop_assert!(c.seek(0));
        r.seek(0).unwrap();
        let mut cbuf = vec![0u8; bytes.len()];
        let mut rbuf = vec![0u8; bytes.len()];
        prop_assert_eq!(c.read(1, bytes.len() as u32, cbuf.as_mut_ptr().cast()), bytes.len() as u32);
        prop_assert_eq!(r.read_items(1, bytes.len() as u32, &mut rbuf).unwrap(), bytes.len() as u32);
        prop_assert_eq!(cbuf, rbuf);
    }

    /// Memory handler in write mode: a caller-sized block. Writes are truncated at the end of the block and
    /// still succeed; seeks past the end fail. The final bytes must match.
    #[test]
    fn mem_write_mode_matches_c(
        cap in 0u32..=64,
        ops in prop::collection::vec(mem_write_op(), 0..40),
    ) {
        let mut cbuf = vec![0u8; cap.max(1) as usize];
        let mut c = CIo::open_mem(cbuf.as_mut_ptr().cast(), cap, b"w\0").unwrap();
        let mut r = MemIo::open_write(cap).unwrap();
        prop_assert_eq!(c.reported(), r.reported_size());
        for op in &ops {
            match op {
                MemWriteOp::Write(d) => {
                    let cw = c.write(d.len() as u32, d.as_ptr().cast());
                    let rw = r.write(d).is_ok();
                    prop_assert_eq!(cw, rw, "write {} bytes at {}", d.len(), c.tell());
                }
                MemWriteOp::Seek(o) => {
                    prop_assert_eq!(c.seek(*o), r.seek(*o).is_ok(), "seek {}", o);
                }
            }
            prop_assert_eq!(c.tell(), r.tell(), "tell after {:?}", op);
            prop_assert_eq!(c.used(), r.used_space(), "used after {:?}", op);
        }
        drop(c);
        prop_assert_eq!(&cbuf[..cap as usize], r.data());
    }
}

#[test]
fn empty_read_block_fails_in_both() {
    // C: _cmsMalloc(0) returns NULL, so cmsOpenIOhandlerFromMem("r") with size 0 gives NULL.
    let empty: [u8; 0] = [];
    assert!(CIo::open_mem(empty.as_ptr().cast_mut().cast(), 0, b"r\0").is_none());
    assert!(MemIo::open_read(&empty).is_err());
}

#[test]
fn empty_write_block_opens_in_both() {
    let mut buf = [0u8; 1];
    let c = CIo::open_mem(buf.as_mut_ptr().cast(), 0, b"w\0").expect("C opens a zero-size write block");
    assert_eq!(c.reported(), 0);
    assert_eq!(MemIo::open_write(0).unwrap().reported_size(), 0);
}

#[test]
fn null_write_limit_matches_c() {
    // NULLWrite fails when Pointer + size would pass 0xFFFFFFFF. Seek to 0xFFFFFFF0 and write 32 bytes, then 15.
    let data = [0u8; 32];
    let mut c = CIo::open_null();
    let mut r = NullIo::new();
    assert!(c.seek(0xFFFF_FFF0));
    r.seek(0xFFFF_FFF0).unwrap();
    assert_eq!(c.write(32, data.as_ptr().cast()), r.write(&data).is_ok());
    assert!(!c.write(32, data.as_ptr().cast()));
    assert!(r.write(&data).is_err());
    assert_eq!(c.write(15, data.as_ptr().cast()), r.write(&data[..15]).is_ok());
    assert_eq!((c.tell(), c.used()), (r.tell(), r.used_space()));
    assert_eq!(c.tell(), 0xFFFF_FFFF);
}

#[test]
fn close_reports_true_like_c() {
    // SAFETY: a NULL context selects the default context.
    let h = unsafe { cmsOpenIOhandlerFromNULL(null_mut()) };
    // SAFETY: `h` is a live handler; it is closed exactly once.
    assert_eq!(unsafe { cmsCloseIOhandler(h) }, 1);
    assert!(close_io_handler(NullIo::new()));
}
