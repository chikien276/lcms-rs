# test-exact-golden-xforms

Source: `testbed/testcms2.c` (CheckMatrixSimplify, CheckTransformLineStride, CheckPlanarHalf2int8, CheckPlanarLabDoubleFrom16, CheckSE, distance, Check_sRGB_Rountrips, CheckCenteringOfLab, CheckIntToFloatTransform, CheckSaveLinearizationDevicelink).

## Files
- `lcms-rs/lcms-core/tests/common/golden_xforms.rs` (new): the ten functions; `pub mod golden_xforms;` added to `common/mod.rs`.
- `lcms-rs/lcms-core/tests/golden_xforms.rs` (new): 10 tests.
- `lcms-rs/lcms-diff/c/shim_golden_xforms.c` (new): includes testcms2.c unmodified (non-static symbols renamed `lcms_ge_*`), exports `ge_*` wrappers, `ge_chdir`, `ge_above_rgb`, `ge_distance`.
- `lcms-rs/lcms-diff/tests/testbed_golden_xforms.rs` (new): 10 differential tests.

## Results
- `cargo test --release -p lcms-core --test golden_xforms`: 10 passed.
- `cargo test --release -p lcms-diff --test testbed_golden_xforms`: 10 passed (~0.6 s).
  - verdicts of all nine C checks equal Rust (all pass);
  - sweeps, byte-exact vs C: sRGB->ibm-t61 (RGB8 grid step 5 x 4 intents, RGB16, Lab16, reverse), AboveRGB->sRGB over 7 output formats incl. RGBA_16_SE and a 256 gray ramp, random line-stride buffers (4 format pairs x 40), half->8 planar/chunky, 16->Lab double planar/chunky, sRGB roundtrip finals after 1 and 50 iterations plus forward Lab doubles, Lab16 centering grid, int->double bits, linearization devicelink saved bytes (date zeroed) and 8-bit outputs.
- `cargo build --workspace` and wasm32 no_std build of lcms-core: OK.

## Notes
- No DIVERGENCE. Fixtures come from `fixture()` (embedded); `lin_rgb.icc` is saved to memory. `Fail()` in the devicelink check becomes an `Err` return.
- C checks chdir to the testbed dir (mutex-guarded); the linearization check runs in the temp dir.
- No STUB(test-exact-golden-xforms) markers existed. A transient compile error in `src/samp/detect.rs` (another unit) cleared by itself.

## Review

Reviewed against testcms2.c line by line: all ten functions faithful (constants, formats, flags, thresholds). Re-ran core tests (10) and diff tests (10) in release: pass; wasm32 no_std build OK. No changes needed.
