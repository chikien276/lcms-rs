#![no_main]
// Port of fuzzers/fuzzers.c (unit test-profile-walk-fuzz); the driver lives in lcms_core::walk.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = lcms_core::walk::fuzz_profile_roundtrip(data);
});
