//! Differential tests for the testbed registry (unit `test-registry-fixtures`).
//!
//! Compares the C reference (src/cmscnvrt.c, src/cmsio0.c, include/lcms2.h) with the values that
//! `lcms-core/tests/common/registry.rs` and the testbed fixtures rely on.
use lcms_diff::ffi::*;
use std::ffi::{c_char, CStr};
use std::path::PathBuf;

/// C: `DefaultIntents[]`, src/cmscnvrt.c lines 84-93, copied verbatim. The C reference must produce exactly these.
const C_DEFAULT_INTENTS: &[(u32, &str)] = &[
    (0, "Perceptual"),
    (1, "Relative colorimetric"),
    (2, "Saturation"),
    (3, "Absolute colorimetric"),
    (10, "Perceptual preserving black ink"),
    (11, "Relative colorimetric preserving black ink"),
    (12, "Saturation preserving black ink"),
    (13, "Perceptual preserving black plane"),
    (14, "Relative colorimetric preserving black plane"),
    (15, "Saturation preserving black plane"),
];

/// Reads the C intents list with the two-call protocol of `cmsGetSupportedIntents`.
fn c_supported_intents() -> Vec<(u32, String)> {
    // SAFETY: first call with NULL arrays only counts; second call writes exactly `n` entries.
    unsafe {
        let n = cmsGetSupportedIntents(0, core::ptr::null_mut(), core::ptr::null_mut());
        let mut codes = vec![0u32; n as usize];
        let mut descs: Vec<*mut c_char> = vec![core::ptr::null_mut(); n as usize];
        let m = cmsGetSupportedIntents(n, codes.as_mut_ptr(), descs.as_mut_ptr());
        assert_eq!(m, n, "count changed between calls");
        codes
            .into_iter()
            .zip(descs)
            .map(|(c, d)| {
                assert!(!d.is_null(), "NULL description");
                (c, CStr::from_ptr(d).to_string_lossy().into_owned())
            })
            .collect()
    }
}

fn testbed_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../littlecms/testbed")
}

/// C: `cmsOpenProfileFromMem`. Returns true when the C reference opens the bytes.
fn c_opens(bytes: &[u8]) -> bool {
    // SAFETY: the handle is closed before returning; the buffer outlives the call.
    unsafe {
        let h = cmsOpenProfileFromMem(bytes.as_ptr().cast(), bytes.len() as u32);
        if h.is_null() {
            return false;
        }
        cmsCloseProfile(h);
        true
    }
}

#[test]
fn c_encoded_cmm_version_is_lcms_version() {
    // C: include/lcms2.h LCMS_VERSION = 2200. main() aborts when they differ.
    // SAFETY: plain getter with no arguments.
    assert_eq!(unsafe { cmsGetEncodedCMMversion() }, 2200);
}

#[test]
fn c_count_does_not_depend_on_nmax() {
    // SAFETY: NULL arrays are allowed when only the count is wanted.
    unsafe {
        let total = cmsGetSupportedIntents(0, core::ptr::null_mut(), core::ptr::null_mut());
        assert_eq!(total, 10);
        // Asking for fewer entries still returns the total, and writes only the first `nmax`.
        let mut codes = [0xFFFF_FFFFu32; 3];
        let n = cmsGetSupportedIntents(3, codes.as_mut_ptr(), core::ptr::null_mut());
        assert_eq!(n, 10);
        assert_eq!(codes, [0, 1, 2]);
    }
}

#[test]
fn c_default_intents_are_the_icc_table() {
    assert_eq!(
        c_supported_intents(),
        C_DEFAULT_INTENTS.iter().map(|(c, d)| (*c, d.to_string())).collect::<Vec<_>>()
    );
}

#[test]
fn c_fixtures_open_as_testcms2_expects() {
    // The 8 well-formed fixtures open. bad.icc and toosmall.icc must be rejected (CheckBadProfiles).
    let dir = testbed_dir();
    for good in [
        "test1.icc",
        "test2.icc",
        "test3.icc",
        "test4.icc",
        "test5.icc",
        "ibm-t61.icc",
        "crayons.icc",
        "bad_mpe.icc",
    ] {
        let bytes = std::fs::read(dir.join(good)).expect("fixture");
        assert!(c_opens(&bytes), "C reference refuses {good}");
    }
    for bad in ["bad.icc", "toosmall.icc"] {
        let bytes = std::fs::read(dir.join(bad)).expect("fixture");
        assert!(!c_opens(&bytes), "C reference accepts {bad}");
    }
}

#[test]
fn c_rejects_null_and_short_memory_profiles() {
    // CheckBadProfiles: NULL with size 3, and the 3-byte string "123".
    assert!(!c_opens(&[]));
    assert!(!c_opens(b"123"));
}

#[test]
fn rust_supported_intents_match_c() {
    let rust = lcms_core::intents::registry::supported_intents(&lcms_core::Context::new());
    assert_eq!(rust, c_supported_intents());
}
