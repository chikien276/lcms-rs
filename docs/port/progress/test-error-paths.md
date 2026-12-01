# test-error-paths

Unit: `test-error-paths` (wave 14, module `lcms-core/tests`). Source: `testbed/testcms2.c` `CheckBadProfiles`, `CheckErrReportingOnBadProfiles`, `CheckBadTransforms`, `CheckErrReportingOnBadTransforms`, `ErrorReportingFunction`. Spec: `port/analysis/testcms2-b.md` section 2 and section 7 item 12.

## Files
- `lcms-rs/lcms-core/tests/error_paths.rs` (new): in-memory bad profiles, bad transforms, and a valid-transform control.
- `lcms-rs/lcms-diff/tests/test_error_paths.rs` (new): differential tests against the C reference (no shim needed; the public C API is reachable).
- `lcms-rs/lcms-std/tests/error_paths.rs` (new): file-name bad-profile cases through `lcms_std::io::open_profile_from_file`.
- `port/progress/test-error-paths.md`: this report.

No `STUB(test-error-paths)` markers existed in the tree and no `#[ignore]` tests carry that tag, so nothing was un-ignored. No library source was touched.

## Functions ported (C -> tests)
- `CheckBadProfiles`: in-memory cases in `bad_profiles_in_memory_fail` (Rust) and `bad_profile_buffers_fail_in_both` (C vs Rust); file-name cases in `bad_profile_file_names_fail` (lcms-std). The C `SimultaneousErrors == 9` count is not reproduced (spec: assert on `Err`).
- `CheckErrReportingOnBadProfiles`: the handler swap is dropped. The library's `CaptureSink` is drained for each expected error (`expect_open_err`).
- `CheckBadTransforms`: `bad_transforms_fail` (Rust) and `bad_transforms_fail_in_both` (C vs Rust), covering intent 12345, CMYK_8 input and output on an RGB profile, one-profile Lab_8 output, and BGR_8 from a CMYK profile. Also an empty profile list.
- `CheckErrReportingOnBadTransforms`: handler swap dropped, sink drained (`expect_transform_err`).
- `ErrorReportingFunction`: dropped (errors are `Result` values; the sink replaces it).
- Control cases: `valid_transform_control_succeeds`, plus the valid control inside `bad_transforms_fail_in_both`, so the error checks are not passing for an unrelated reason.

## Cases not representable
- The C NULL-profile transform cases (`cmsCreateTransform(NULL, 0, NULL, 0, 0, 0)` and NULL input with Lab_8) cannot be expressed: `Transform::new` takes `&Profile`. Dropped by the type system.
- The C NULL pointer with size 3 is an empty slice in Rust (`Profile::open_mem(&[])`). Both sides fail.

## Tests added and results (release)
- `cargo test --release -p lcms-core --test error_paths`: 3 passed.
- `cargo test --release -p lcms-diff --test test_error_paths`: 4 passed, about 5 s.
  - `bad_profile_buffers_fail_in_both`: C returns NULL and Rust `Err` for empty, "123", bad.icc, toosmall.icc, and a 127-byte prefix of sRGB.
  - `every_prefix_open_agrees_with_c`: for every length 0..len of the sRGB image and of testbed/test5.icc, open success matches C.
  - `bad_transforms_fail_in_both`: the five bad transform cases fail on both sides, and the valid control succeeds on both.
  - `corrupted_header_agrees_with_c` (proptest, 2000 cases, release): 1 to 3 random byte flips in bytes 0..132 of the sRGB image. Rust must not panic, and open success and transform creation (relative colorimetric, sRGB output) must match C.
- `cargo test --release -p lcms-std --test error_paths`: 2 passed.
- `cargo build --workspace`: finished, no errors.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: finished, no errors. (The lcms-core library source was not changed.)

## FIDELITY / DIVERGENCE notes
- No DIVERGENCE entries. No tolerances, no FIDELITY comments. Validation parity only: C NULL vs Rust `Err`.
- Relative colorimetric is used for the valid transform controls and for the corruption proptest. The perceptual path reaches `STUB(bp-detect)` (`lcms-core/src/intents/pcs.rs`, `detect_black_point` is `todo!`) and panics. The control in `error_paths.rs` was first written with perceptual and failed on that stub; it was switched to relative colorimetric.
- The bad-transform cases with perceptual intent (CMYK input on RGB, BGR_8 from CMYK) return `Err` before reaching the black point path, so they pass today. They will still pass once bp-detect lands.

## STUBs created
None.

## Open issues
- When `bp-detect` lands, the perceptual control can be restored (switch back to `INTENT_PERCEPTUAL` in `valid_transform_control_succeeds` and in the valid case of `bad_transforms_fail_in_both`). Not required for correctness now.
- The corruption proptest only mutates bytes 0..132 (header and tag count). Corruption inside the tag directory and tag bodies is not covered here; the spec's suggested fuzz corpus (item 12) would extend it.
- The one-profile transform path in the corruption test was not used (it needs the same sRGB output on both sides), so it is a two-profile check.

## Review
Reviewed against testbed/testcms2.c CheckBadProfiles/CheckBadTransforms. Cases and intents match the C; control cases present; no unsafe beyond FFI in diff tests; no library files touched. Re-ran all three test targets in release: 3 + 4 + 2 passed. No changes needed. Verdict: pass.
