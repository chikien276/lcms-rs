//! Differential tests for the test-profile builders of `testbed/testcms2.c` 361-730 (unit
//! `test-profile-builders`). The C builders are static in testcms2.c; they are reached through
//! `c/shim_profile_creation.c`, which compiles the testbed unmodified. The Rust side is
//! `lcms-core/tests/common/profiles.rs` (pulled in here with `#[path]`). Saved profiles are compared byte for
//! byte with the creation date (header bytes 24..36) zeroed.
//!
//! The fake CMYK profile needs perceptual transforms, which call `cmsDetectBlackPoint` (STUB(bp-detect), wave
//! 15), so the tests that build it are `#[ignore = "STUB(bp-detect)"]` until that unit lands.
#![allow(dead_code)]
use core::ffi::c_void;
use std::path::PathBuf;

#[path = "../../lcms-core/tests/common/mod.rs"]
mod common;

use common::profiles::*;
use common::*;
use lcms_core::context::Context;
use lcms_diff::ffi::save_profile_to_vec;

type H = *mut c_void;

/// The C runs change the process working directory; keep them from overlapping.
static CWD: std::sync::Mutex<()> = std::sync::Mutex::new(());

extern "C" {
    fn shim_pb_create(which: i32) -> H;
    fn shim_pb_clip(v: f64) -> f64;
    fn shim_pb_create_test_profiles() -> i32;
    fn shim_pb_remove_test_profiles();
    fn cmsCloseProfile(h: H) -> i32;
}

fn norm(mut v: Vec<u8>) -> Vec<u8> {
    v[24..36].fill(0);
    v
}

fn c_bytes(which: i32) -> Vec<u8> {
    unsafe {
        let h = shim_pb_create(which);
        assert!(!h.is_null(), "C builder {which}");
        let b = norm(save_profile_to_vec(h));
        cmsCloseProfile(h);
        b
    }
}

fn rs_bytes(r: Result<lcms_core::profile::Profile, String>) -> Vec<u8> {
    norm(save_bytes(&r.expect("Rust builder")).unwrap())
}

fn same(name: &str, c: Vec<u8>, r: Vec<u8>) {
    assert_eq!(c.len(), r.len(), "{name}: length");
    if let Some(i) = (0..c.len()).find(|&i| c[i] != r[i]) {
        panic!("{name}: first difference at byte {i} (C {:02x}, Rust {:02x})", c[i], r[i]);
    }
}

#[test]
fn simple_builders_match_c() {
    let ctx = Context::new();
    same("AboveRGB", c_bytes(0), rs_bytes(create_above_rgb(&ctx)));
    same("Gray22", c_bytes(1), rs_bytes(create_gray22(&ctx)));
    same("Gray30", c_bytes(2), rs_bytes(create_gray30(&ctx)));
    same("GrayLab", c_bytes(3), rs_bytes(create_gray_lab(&ctx)));
    same("CMYK devicelink", c_bytes(4), rs_bytes(create_cmyk_device_link(&ctx)));
}

#[test]
fn clip_matches_c() {
    let mut vals = vec![-1e300, -1.0, -0.0, 0.0, 1e-300, 0.5, 1.0, 1.0000000000000002, 2.0, 1e300, f64::INFINITY, f64::NEG_INFINITY];
    for i in 0..=1000 {
        vals.push(i as f64 / 1000.0 - 0.1);
    }
    for v in vals {
        let (c, r) = (unsafe { shim_pb_clip(v) }, clip(v));
        assert_eq!(c.to_bits(), r.to_bits(), "clip({v})");
    }
    assert!(unsafe { shim_pb_clip(f64::NAN) }.is_nan() && clip(f64::NAN).is_nan());
}

#[test]
fn fake_cmyk_matches_c() {
    let ctx = Context::new();
    same("FakeCMYK 300 sRGB", c_bytes(5), rs_bytes(create_fake_cmyk(&ctx, 300.0, false)));
    same("FakeCMYK 300 AboveRGB", c_bytes(6), rs_bytes(create_fake_cmyk(&ctx, 300.0, true)));
    same("FakeCMYK 150 sRGB", c_bytes(7), rs_bytes(create_fake_cmyk(&ctx, 150.0, false)));
}

/// Runs the real C `CreateTestProfiles` in a scratch directory and compares each of the 14 files with the
/// Rust bytes. The fake CMYK file is skipped while bp-detect is a stub (`fake_cmyk_matches_c` covers it).
fn run_c_create_test_profiles(skip_cmyk: bool) {
    let _g = CWD.lock().unwrap_or_else(|e| e.into_inner());
    let dir: PathBuf = std::env::temp_dir().join(format!("lcms_pb_{}_{}", std::process::id(), skip_cmyk));
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_current_dir(&dir).unwrap();
    assert_eq!(unsafe { shim_pb_create_test_profiles() }, 1, "C CreateTestProfiles");
    let mut c_files = Vec::new();
    for (_, f) in TEST_PROFILE_FILES {
        c_files.push((f, std::fs::read(dir.join(f)).unwrap()));
    }
    unsafe { shim_pb_remove_test_profiles() };
    for f in REMOVED_FILES {
        assert!(!dir.join(f).exists(), "{f} not removed");
    }
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    std::fs::remove_dir_all(&dir).ok();

    if skip_cmyk {
        c_files.retain(|(f, _)| *f != "lcms2cmyk.icc");
    }
    let mut h = Harness::new();
    let rs = create_test_profiles_opt(&mut h, !skip_cmyk).unwrap();
    assert_eq!(c_files.len(), rs.len());
    for ((cf, cb), (rf, rb)) in c_files.into_iter().zip(rs) {
        assert_eq!(cf, rf);
        same(cf, norm(cb), norm(rb));
    }
}

#[test]
fn create_test_profiles_match_c_except_cmyk() {
    run_c_create_test_profiles(true);
}

#[test]
fn create_test_profiles_match_c() {
    run_c_create_test_profiles(false);
}
