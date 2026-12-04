# test-harness report

Unit: `test-harness` (wave 2, module `lcms-core/tests`). Source: `testbed/testcms2.c` (harness functions). Spec: `docs/port/analysis/testcms2-a.md` sections 2.1, 2.3.

## Files
- `lcms-core/tests/common/mod.rs`: shared glue (`mod common;` from test files). Harness, IsGood comparators, Check runner, CaptureSink, fixture loader, FIXTURES size table.
- `lcms-core/tests/harness.rs`: 18 tests for the glue, plus CheckBaseTypes and CheckEndianness.
- `docs/port/progress/test-harness.md`: this report.

## Functions ported (C -> Rust)
- `Die` -> `common::die` (panics).
- `Fail` -> `Err(String)` (`TestResult`), with the same message text as the C `Fail()` format.
- `SubTest` -> `Harness::sub_test`.
- `Check` -> `common::check(title, |h| ...)`. Panics on `Err` or on any signalled library error.
- `IsGoodVal` -> `Harness::is_good_val` (updates `Harness::max_err`, which replaces the global `MaxErr`).
- `IsGoodFixed15_16`, `IsGoodFixed8_8` -> `Harness::is_good_fixed15_16`, `is_good_fixed8_8`.
- `IsGoodWord`, `IsGoodWordPrec` -> `Harness::is_good_word`, `is_good_word_prec` (difference computed in i32, as in C).
- `CheckBaseTypes` -> compile-time `const _` asserts plus runtime test `check_base_types`.
- `CheckEndianness` -> test `check_endianness`.
- Fixture loader (replaces on-disk `testbed/*.icc` reads) -> `common::fixture(name)` with `include_bytes!`, and `FIXTURES` pinning the sizes.
- Error-sink capture (replaces `FatalErrorQuit` / `TrappedError`) -> `CaptureSink` (a `LogSink`), installed by `Harness::new()`.

## Tests added and results
`cargo test -p lcms-core --test harness`: 18 passed, 0 failed.
- Base types and endianness: `check_base_types`, `check_endianness`.
- Tolerances: `is_good_val_accepts_within_tolerance_and_tracks_max_err`, `is_good_val_rejects_outside_tolerance_with_c_message`, `is_good_val_boundary_is_inclusive`, `is_good_val_nan_error_passes_like_c`, `is_good_fixed_wrappers_use_c_precisions`, `is_good_word_is_exact_and_formats_hex`, `is_good_word_prec_uses_signed_difference`.
- Runner and sink: `check_passes_silently_when_body_is_ok`, `check_panics_with_reason_and_subtest`, `check_fails_when_library_signals_an_error`, `check_allows_expected_error_when_drained`, `error_sink_captures_context_warnings`.
- Fixtures: `fixtures_have_pinned_sizes`, `good_fixtures_carry_icc_signature`, `bad_fixture_is_not_a_profile`, `unknown_fixture_dies`.
- `cargo clippy -p lcms-core --test harness`: no warnings in the new files. rustfmt applied to both files.

## FIDELITY / DIVERGENCE notes
- No `DIVERGENCE` entries. `CMS_USE_BIG_ENDIAN` has no Rust toggle: the codec always uses explicit `to_be_bytes`/`from_be_bytes`, so `check_endianness` checks host detection and explicit byte order instead. This is a harness-level change, not a library behaviour change.
- The IsGood comparators are methods on `Harness`, so `MaxErr` is per check and not a process global.
- `Check` takes a closure. C's trapped-error rule is kept: any error signalled through the log sink fails the check, unless the test drains it with `CaptureSink::take()`.
- NaN handling in `is_good_val` matches C: a NaN error passes and does not update `max_err`.

## Differential tests
None in this unit. The C functions here are test scaffolding with no library counterpart, and the type sizes are not observable through the lcms-diff FFI. Fixture-opening differential checks (e.g. `cmsOpenProfileFromMem` on each embedded fixture) would belong to the lcms-diff owner.

## STUBs created
None.

## Open issues
- wasm32 check (`cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`) could not run. `rustup target list --installed` lists `wasm32-unknown-unknown`, but cargo fails with `E0463: can't find crate for core` while compiling `libm`, so the wasm std is not visible to the active toolchain. This is an environment problem, not caused by this unit. No toolchains were installed. The test files are host-only and do not change `lcms-core` sources.
- The fixture embedding path (`../../../littlecms/testbed/*.icc` from `lcms-core/tests/common/`) depends on the repo layout (the C sources in the vendored `littlecms/` directory).

## Review
Reviewed `tests/common/mod.rs` and `tests/harness.rs` line by line against `testbed/testcms2.c` (Die, Fail, SubTest, Check, IsGoodVal, IsGoodFixed15_16/8_8, IsGoodWord, IsGoodWordPrec, CheckBaseTypes, CheckEndianness) and the memory-plugin drop (PLAN 4.7). No defects found: constants verbatim, NaN/boundary semantics match C, word diff computed in i32, Fail message formats match, Check keeps the trapped-error rule and the "more than one error" info. `cargo test -p lcms-core --test harness`: 18 passed. wasm32 check skipped (toolchain env issue, test-only unit, no lcms-core source touched). No changes made. Verdict: pass.
