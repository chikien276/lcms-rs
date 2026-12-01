//! Testbed port, header plug-in check (unit `test-plugin-header`).
//!
//! C: `testbed/testplugin.c` `ReadHeaderPluginSample`, `WriteHeaderPluginSample`, `CheckHeaderPlugin`.
//! The C "incomplete plug-in" assertions (NULL read or write callback) are compile-time guarantees with the
//! `HeaderHandler` trait (port/analysis/testplugin.md). The C `ContextID` argument has no Rust counterpart.
//! Bit-exact comparison against the C library lives in `lcms-diff/tests/testbed_plugin_header.rs`.

use lcms_core::io::{FixedClock, IoHandler};
use lcms_core::profile::{HeaderHandler, Profile};
use lcms_core::types::DateTime;
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::{Context, Plugin};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

/// C: `HEADER_PLUGIN_TEST_OFFSET`.
pub const OFFSET: u32 = 100;
/// C: `HeaderPluginMarker`.
pub const MARKER: [u8; 4] = [0x4c, 0x43, 0x4d, 0x53];
/// C: `sizeof(cmsICCHeader)`.
const ICC_HEADER_SIZE: u32 = 128;

/// C: the `HeaderPluginReadCount` / `WriteCount` / `BadParameters` statics, per test here.
#[derive(Default)]
pub struct Sample {
    pub reads: AtomicU32,
    pub writes: AtomicU32,
    pub bad: AtomicBool,
}

impl HeaderHandler for Sample {
    /// C: `ReadHeaderPluginSample`.
    fn read(&self, _p: &mut Profile, io: &mut dyn IoHandler) -> bool {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if io.tell() != ICC_HEADER_SIZE {
            self.bad.store(true, Ordering::SeqCst);
            return false;
        }
        if io.seek(OFFSET).is_err() {
            return false;
        }
        let mut m = [0u8; 4];
        if io.read(&mut m).is_err() {
            return false;
        }
        // Deliberately leave the cursor displaced. The core must restore it.
        m == MARKER
    }

    /// C: `WriteHeaderPluginSample`.
    fn write(&self, _p: &Profile, io: &mut dyn IoHandler) -> bool {
        self.writes.fetch_add(1, Ordering::SeqCst);
        if io.tell() != ICC_HEADER_SIZE {
            self.bad.store(true, Ordering::SeqCst);
            return false;
        }
        if io.seek(OFFSET).is_err() {
            return false;
        }
        // Deliberately leave the cursor displaced. The core must restore it.
        io.write(&MARKER).is_ok()
    }
}

fn clk() -> FixedClock {
    FixedClock(DateTime { year: 2023, month: 11, day: 14, hours: 22, minutes: 13, seconds: 20 })
}

/// C: `CheckHeaderPlugin`.
#[test]
fn check_header_plugin() {
    let sample = Arc::new(Sample::default());
    let mut ctx = Context::new();
    ctx.register(Plugin::Header { icc_version: 0x0500_0000, handler: sample.clone() }).unwrap();

    let mut profile = create_srgb_profile(&ctx).unwrap();

    // The plug-in ceiling is inclusive. ICC 5.1 must still be rejected.
    profile.set_encoded_icc_version(0x0510_0000);
    assert!(profile.saved_size().is_err(), "header plug-in accepted a profile above its declared version");
    profile.set_encoded_icc_version(0x0500_0000);
    sample.writes.store(0, Ordering::SeqCst);

    let needed = profile.saved_size().unwrap();
    assert_ne!(needed, 0);
    assert_eq!(sample.writes.load(Ordering::SeqCst), 1, "write hook not called once during sizing pass");

    let data1 = profile.save_to_mem_capped(needed, &clk()).unwrap();
    assert_eq!(data1.len() as u32, needed);
    assert_eq!(sample.writes.load(Ordering::SeqCst), 3, "unexpected header write call count");

    let data2 = profile.save_to_mem_capped(needed, &clk()).unwrap();
    assert_eq!(sample.writes.load(Ordering::SeqCst), 5);
    assert_eq!(data1, data2, "header write plug-in is not stateless");
    assert_eq!(&data1[OFFSET as usize..OFFSET as usize + 4], &MARKER);

    // Without a header plug-in the core rejects versions newer than ICC 4.4.
    assert!(Profile::open_mem(&Context::new(), &data1).is_err());

    let plain = Context::new();
    let mut without = create_srgb_profile(&plain).unwrap();
    without.set_encoded_icc_version(0x0440_0000);
    assert!(without.saved_size().is_ok());
    without.set_encoded_icc_version(0x0450_0000);
    assert!(without.saved_size().is_err());

    let round = Profile::open_mem(&ctx, &data1);
    assert!(round.is_ok());
    assert_eq!(sample.reads.load(Ordering::SeqCst), 1, "header read hook count");
    assert!(!sample.bad.load(Ordering::SeqCst), "plug-in saw invalid parameters or I/O position");
}

/// A bad marker makes the read hook (and therefore the open) fail.
#[test]
fn read_hook_rejects_wrong_marker() {
    let sample = Arc::new(Sample::default());
    let mut ctx = Context::new();
    ctx.register(Plugin::Header { icc_version: 0x0500_0000, handler: sample.clone() }).unwrap();
    let mut p = create_srgb_profile(&ctx).unwrap();
    p.set_encoded_icc_version(0x0500_0000);
    let mut data = p.save_to_mem_capped(p.saved_size().unwrap(), &clk()).unwrap();
    data[OFFSET as usize] ^= 0xff;
    assert!(Profile::open_mem(&ctx, &data).is_err());
    assert!(!sample.bad.load(Ordering::SeqCst));
}
