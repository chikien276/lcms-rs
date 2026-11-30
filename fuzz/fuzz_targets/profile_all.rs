#![no_main]
// STUB(test-profile-walk-fuzz): port of LLVMFuzzerTestOneInput.
use libfuzzer_sys::fuzz_target;

fuzz_target!(|_data: &[u8]| {});
