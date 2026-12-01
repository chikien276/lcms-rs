//! Differential test for the header plug-in check (unit `test-plugin-header`).
//!
//! C side: the `ReadHeaderPluginSample` / `WriteHeaderPluginSample` plug-in and the `CheckHeaderPlugin` body,
//! copied into `c/shim_plugin_header.c` and run against the unmodified library. The Rust side runs the same
//! sequence. Compared: every accept/reject outcome, the write-call counts (1/3/5), the read count, the
//! reported size and the serialized bytes (the creation date and the profile ID are masked).
use lcms_core::io::{FixedClock, IoHandler};
use lcms_core::profile::{HeaderHandler, Profile};
use lcms_core::types::DateTime;
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::{Context, Plugin};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

#[allow(unused_extern_crates)]
extern crate lcms_diff; // links the C reference archive

extern "C" {
    fn ph_run(out: *mut u32, data1: *mut u8, cap: u32) -> i32;
}

const OFFSET: u32 = 100;
const MARKER: [u8; 4] = [0x4c, 0x43, 0x4d, 0x53];

#[derive(Default)]
struct Sample {
    reads: AtomicU32,
    writes: AtomicU32,
    bad: AtomicBool,
}

impl HeaderHandler for Sample {
    fn read(&self, _p: &mut Profile, io: &mut dyn IoHandler) -> bool {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if io.tell() != 128 {
            self.bad.store(true, Ordering::SeqCst);
            return false;
        }
        if io.seek(OFFSET).is_err() {
            return false;
        }
        let mut m = [0u8; 4];
        io.read(&mut m).is_ok() && m == MARKER
    }
    fn write(&self, _p: &Profile, io: &mut dyn IoHandler) -> bool {
        self.writes.fetch_add(1, Ordering::SeqCst);
        if io.tell() != 128 {
            self.bad.store(true, Ordering::SeqCst);
            return false;
        }
        io.seek(OFFSET).is_ok() && io.write(&MARKER).is_ok()
    }
}

fn clk() -> FixedClock {
    FixedClock(DateTime { year: 2023, month: 11, day: 14, hours: 22, minutes: 13, seconds: 20 })
}

/// Same layout as `out[]` in the C shim (indices 0..=2 are the incomplete-plug-in cases, which cannot
/// exist in Rust: both trait methods are mandatory).
fn rust_run() -> ([u32; 16], Vec<u8>) {
    let mut out = [0u32; 16];
    let s = Arc::new(Sample::default());
    let mut ctx = Context::new();
    out[2] = ctx.register(Plugin::Header { icc_version: 0x0500_0000, handler: s.clone() }).is_ok() as u32;
    let mut p = create_srgb_profile(&ctx).unwrap();
    p.set_encoded_icc_version(0x0510_0000);
    out[3] = p.saved_size().is_ok() as u32;
    p.set_encoded_icc_version(0x0500_0000);
    s.writes.store(0, Ordering::SeqCst);
    let need = p.saved_size().unwrap();
    out[4] = need;
    out[5] = s.writes.load(Ordering::SeqCst);
    let d1 = p.save_to_mem_capped(need, &clk()).unwrap();
    out[6] = s.writes.load(Ordering::SeqCst);
    let d2 = p.save_to_mem_capped(need, &clk()).unwrap();
    out[7] = s.writes.load(Ordering::SeqCst);
    out[8] = (d1 == d2) as u32;
    out[9] = Profile::open_mem(&Context::new(), &d1).is_ok() as u32;
    let plain = Context::new();
    let mut w = create_srgb_profile(&plain).unwrap();
    w.set_encoded_icc_version(0x0440_0000);
    out[10] = w.saved_size().is_ok() as u32;
    w.set_encoded_icc_version(0x0450_0000);
    out[11] = w.saved_size().is_ok() as u32;
    out[12] = Profile::open_mem(&ctx, &d1).is_ok() as u32;
    out[13] = s.reads.load(Ordering::SeqCst);
    out[14] = s.bad.load(Ordering::SeqCst) as u32;
    out[15] = d1.len() as u32;
    (out, d1)
}

#[test]
fn header_plugin_matches_c() {
    let (r, rd) = rust_run();
    let mut c = [0u32; 16];
    let mut buf = vec![0u8; 1 << 16];
    // SAFETY: `c` has 16 slots; `buf` is larger than any sRGB profile the shim writes.
    assert_eq!(unsafe { ph_run(c.as_mut_ptr(), buf.as_mut_ptr(), buf.len() as u32) }, 1);

    // C rejects the incomplete plug-ins; Rust makes them unrepresentable.
    assert_eq!((c[0], c[1], c[2]), (0, 0, 1));
    assert_eq!(&r[3..], &c[3..], "outcome vector differs (C: {c:?}, Rust: {r:?})");
    assert_eq!((c[5], c[6], c[7], c[13]), (1, 3, 5, 1));

    let n = c[15] as usize;
    let mut cd = buf[..n].to_vec();
    let mut rd = rd;
    assert_eq!(rd.len(), n);
    // Header creation date (bytes 24..36) and profile ID (84..100) legitimately differ.
    for d in [&mut cd, &mut rd] {
        d[24..36].fill(0);
        d[84..100].fill(0);
    }
    assert_eq!(cd, rd, "serialized profile bytes differ");
    assert_eq!(&cd[100..104], &MARKER);
}
