# bench-speed

Unit: `bench-speed` (wave 14, module `lcms-std/benches`). Source: `testbed/testcms2.c` lines 9062-9727 (`SpeedTest*`, `CreateCurves`, `TitlePerformance`, `PrintPerformance`, `SpeedTest` driver). Spec: `port/analysis/testcms2-c.md`, section 2 and section 6 (T8). Depends on `test-registry-fixtures` (done) and `xform-create` (done).

## Files
- `lcms-rs/lcms-std/benches/speed.rs` (new): criterion harness, `harness = false`. One benchmark per row of the C driver, in C order. The transform is built outside the timed loop. The timed loop is `apply_in_place` on the whole buffer, the C `cmsDoTransform(x, In, In, n)`. Throughput is reported in pixels per second.
- `lcms-rs/lcms-std/benches/support/workloads.rs` (new): shared by the bench and the differential tests (`#[path]` include, no criterion dependency). Holds the 27-row scenario table, the nine input loops, the built-in profile builders (`Create_AboveRGB`, `Create_Gray22/30`, `Create_GrayLab`, `CreateCurves`), the BPC rule, and `build_transform`.
- `lcms-rs/lcms-std/Cargo.toml`: dev-dependency `criterion` 0.7 (`default-features = false`, `cargo_bench_support`), and `[[bench]] name = "speed", harness = false`.
- `lcms-rs/lcms-diff/c/shim_speed.c` (new): `ref_speed_fill` (the C input loops, copied line for line, with the stride as a parameter), `ref_speed_inplace` (`cmsCreateTransform` with `cmsFLAGS_NOCACHE` and `cmsDoTransform(x, buf, buf, n)`), `ref_speed_create_curves`, `ref_speed_roundtrip` (save to memory and reopen, as `OneVirtual` does). It does not include `testcms2.c`, because that would duplicate non-static symbols that `shim_profile_creation.c` already brings in. The built-ins come from the existing `shim_pb_create`.
- `lcms-rs/lcms-diff/tests/bench_speed.rs` (new): differential tests.
- `port/progress/bench-speed.md` (this file).
- `Cargo.lock`: changed by the criterion dependency tree.

## Functions ported (C names)
- `SpeedTest32bits`, `SpeedTest16bits`, `SpeedTest8bits`: the RGB rows. Scenario table plus `Depth::{Rgba32,Rgb16,Rgb8}`.
- `SpeedTest32bitsCMYK`, `SpeedTest16bitsCMYK`, `SpeedTest8bitsCMYK`: `Depth::{Cmyk32,Cmyk16,Cmyk8}`.
- `SpeedTest32bitsGray`, `SpeedTest16bitsGray`, `SpeedTest8bitsGray`: `Depth::{Gray32,Gray16,Gray8}`.
- `CreateCurves`: `workloads::create_curves`, and the C side `ref_speed_create_curves`.
- `SpeedTest` (driver): `workloads::scenarios()`, 27 rows with the C titles and the C intents.
- `TitlePerformance`, `PrintPerformance`: replaced by criterion's reporting (PLAN 6.4). No Rust counterpart.

## Tests added and results
`cargo test --release -p lcms-diff --test bench_speed`: 6 passed, 1 ignored.
- `scenario_table_is_the_27_rows_of_speedtest`: 27 rows, C order, unique titles.
- `benchmark_pixel_counts_match_c`: `NumPixels` for step 4 (64^3) and step 1 (256^3).
- `input_loops_match_c_at_benchmark_size`: all nine loop kinds, bit-exact against C, full size.
- `input_loops_match_c_on_reduced_grid`: six buffer kinds, step 16.
- `speedtest_rows_match_c_on_reduced_grid`: 16 rows compared bit-exact, 11 skipped (see STUB below).
- `speedtest_rows_match_c_full_size`: the same 16 rows at the benchmark size (about 4 s in release), bit-exact.
- `speedtest_bpc_rows_match_c_on_reduced_grid`: `#[ignore = "STUB(bp-detect)..."]`. Runs the 11 BPC rows. It panics at `lcms-core/src/intents/pcs.rs:42` (`todo!`) until bp-detect lands.

`cargo bench -p lcms-std --bench speed -- --test`: runs every non-skipped row once, all succeed.
`cargo test --release -p lcms-std`: existing tests pass (21 + 2 + 3 + 2).
`cargo build --workspace`: OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK. `rustfmt --check` on the three new Rust files: clean.

## FIDELITY / DIVERGENCE notes
- No DIVERGENCE and no FIDELITY tolerance. Every compared buffer is bit-exact.
- The in-place transform is run as `Transform::apply_in_place` (PLAN D7). The bytes match C's in-place pixel loop because the same format is used on both sides.
- The bench does not reproduce the C timing and printing (`clock()`, `printf`). That is intended: PLAN 6.4 says speed tests become criterion benches.

## STUBs created
- `STUB(bp-detect)` in `lcms-std/benches/support/workloads.rs`: `pub const BPC_DETECT_AVAILABLE: bool = false`. Perceptual and saturation intents on v4 profiles force BPC (`cmscnvrt.c:1153`), and BPC calls `cmsDetectBlackPoint`, which is still `todo!`. While the constant is false, the bench skips those rows (printing a message) and the reduced-grid differential test skips them too.
  - Skipped rows (11): the three Matrix-Shaper perceptual rows (aRGB is v4), the two SAME Matrix-Shaper rows on aRGB, the three "curves" rows (the linearization device link is v4), and the three SAME gray-to-gray rows (Gray22 is v4).
  - When bp-detect lands: set the constant to true, and remove the `#[ignore]` on `speedtest_bpc_rows_match_c_on_reduced_grid`. Then all 27 rows run.

## STUBs resolved
- None. There were no `STUB(bench-speed)` markers in the tree, so nothing was un-ignored.

## Open issues
- The criterion bench, run in full (not `--test`), takes a long time: 27 rows of up to 16.7M pixels, with 10 samples each. Run it on demand, not in CI's default job.
- `AGENTS.md` (read first per the user's global instructions) does not exist in this repository, as PLAN.md's status note also says.
- The skipped rows will still panic if someone flips `BPC_DETECT_AVAILABLE` before bp-detect is finished. That is the intended signal.

## Review
- Checked the 27-row scenario table (titles, intents, depths, order), the nine input loops, the pixel counts and the criterion harness against testcms2.c 9062-9727. All match. No DIVERGENCE needed; the timing and printing are replaced by criterion (PLAN 6.4).
- The built-in profiles (aRGB, gray22/30, glab, curves) are rebuilt in memory instead of read from the testbed files. This is documented and the C side uses the same builders through the shim.
- Ran `cargo test --release -p lcms-diff --test bench_speed`: 6 passed, 1 ignored (STUB(bp-detect), valid). `cargo bench -p lcms-std --bench speed -- --test` succeeds for the 16 non-BPC rows.
- No fixes were needed. The STUB(bp-detect) is legitimate (the BPC rows depend on an unported function).
