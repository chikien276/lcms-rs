# test-fixedpoint

Unit: `test-fixedpoint` (wave 3, module `lcms-core/tests`). C source: `testbed/testcms2.c` lines 792-825 and 891-994.
Spec: `port/analysis/testcms2-a.md` sections 2, 4.1, 4.2, 7.

## Files
- `lcms-rs/lcms-core/tests/fixedpoint.rs` (new): Rust port of the 7 checks, `mod common;` harness.
- `lcms-rs/lcms-diff/tests/testbed_fixedpoint.rs` (new): differential tests against the C reference.
- `port/progress/test-fixedpoint.md` (this report).
No library source, no shim, no STUB and no DIVERGENCE was touched or added.

## Functions ported (C -> Rust tests)
- `TestSingleFixed15_16` -> `test_single_fixed15_16` (returns `Err` when `!(error <= FIXED_PRECISION_15_16)`, same `<=` semantics as C).
- `CheckFixedPoint15_16` -> test `fixed_point_15_16` (11 inputs).
- `TestSingleFixed8_8` -> `test_single_fixed8_8`.
- `CheckFixedPoint8_8` -> test `fixed_point_8_8` (6 inputs).
- `CheckD50Roundtrip` -> test `d50_roundtrip` (Euclidean error <= 1e-5, both constant sets; `sqrt` via `math::sqrt`).
- `CheckQuickFloor` -> test `quick_floor_basic`. C `Die()` becomes `Err` with the same meaning.
- `CheckQuickFloorWord` -> test `quick_floor_word_all_words` (i in 0..65535 at i + 0.1234).

## Tests added and results
`cargo test -p lcms-core --test fixedpoint`: 5 passed, 0 failed.
`cargo test -p lcms-diff --test testbed_fixedpoint`: 7 passed, 0 failed (0.3 s, debug).
- `testcms2_15_16_inputs_bit_exact`: every check input, the D50 literals and +-0 vs `_cmsDoubleTo15Fixed16` / `_cms15Fixed16toDouble` (code and f64 bits).
- `testcms2_8_8_inputs_bit_exact`: the 8.8 inputs vs `_cmsDoubleTo8Fixed8` / `_cms8Fixed8toDouble`.
- `fixed15_16_grid_sweep_bit_exact`: about 1M codes over -32767..32767 (stride 4099) with offsets +-1/131072, bit-exact codes and round trips.
- `fixed8_8_grid_sweep_bit_exact`: all 65536 8.8 codes with +-1/512 offsets.
- `quick_floor_testcms2_inputs_bit_exact`: the 4 `CheckQuickFloor` inputs vs the `ref_QuickFloor` shim.
- `quick_floor_word_all_words_bit_exact`: all 65535 words at 5 offsets (0.1234, 0, 0.5, 1-2^-17, 2^-17) vs `ref_QuickFloorWord`.
- `d50_roundtrip_bit_exact`: 15.16 round trip of the D50 constants and literals, bit-exact vs C.

Regression checks: `cargo test -p lcms-core --test harness` 18 passed; `cargo test -p lcms-diff --test core_fixed` 25 passed.
`cargo build --workspace`: finishes (only pre-existing manifest warnings).
`cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: finishes.

## STUB / ignore status
No `STUB(test-fixedpoint)` marker existed in the tree, and no `#[ignore]` tests refer to this unit. Nothing to replace or un-ignore.

## FIDELITY / DIVERGENCE notes
- No DIVERGENCE introduced. No tolerance beyond the C constants (`FIXED_PRECISION_15_16` = 1/65535, `FIXED_PRECISION_8_8` = 1/255 from `common`).
- Sweeps stay inside +-32767 for 15.16. C `(cmsS15Fixed16Number) floor(v*65536+0.5)` is UB out of range; Rust saturates (D9), so that range is not compared.
- `TestSingleFixed15_16` returns a boolean in C, so a NaN error fails. The Rust port uses the explicit `<=` form, not `IsGoodVal`.

## Open issues
- None for this unit.
- Overlap: `lcms-diff/tests/core_fixed.rs` (core-numeric follow-up) already covers general proptests of these helpers. The new file adds the testbed-specific inputs and sweeps.

## Review
Reviewed fixedpoint.rs and testbed_fixedpoint.rs line by line against testcms2.c (792-825, 891-994). All 7 checks are ported with the same inputs, `<=` semantics, 1e-5 Euclidean bound, and 0..65535 word loop. Re-ran both test targets: 5 and 7 tests pass. No DIVERGENCE, no STUBs, no fixes needed. Verdict: pass.
