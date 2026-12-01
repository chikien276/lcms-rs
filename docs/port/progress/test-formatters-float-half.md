# test-formatters-float-half

C: `testbed/testcms2.c` 4164-4375.

## Files
- `lcms-rs/lcms-core/tests/formatters_float_half.rs`: `check_single_formatter_float`, tests `formatters_float` (CheckFormattersFloat), `formatters_half` (CheckFormattersHalf), `change_buffer_format` (CheckOneRGB, CheckOneRGB_double, CheckChangeBufferFormat).
- `lcms-rs/lcms-core/tests/formatters_float_formats.rs`: the 27-entry type list (order and duplicates kept), shared with the diff test.
- `lcms-rs/lcms-diff/tests/testbed_formatters_float_half.rs`, `lcms-rs/lcms-diff/c/shim_formatters_float.c` (C `_cmsGetFormatter` float pack/unpack pair).

## Tests
- core: formatters_float, formatters_half pass; change_buffer_format ignored.
- diff: testbed value sets (strides 1/2), boundary+random incl. NaN/inf/denormal floats (strides 1/2/3/16), all 65536 halves both directions vs C: bit-exact, pass. Change-buffer sequence C vs Rust (500+ random pixels per format, 16-bit, BGR_16, RGB_DBL): ignored.

## Notes
- FIDELITY: C `my_isfinite(x)` is `x != x` (true only for NaN), so the C loop only tests NaN halves. The port checks the intended property (all non-NaN halves, i < 0xffff, round-trip), which is stricter; the diff test also confirms C satisfies it.
- No DIVERGENCE.

## STUBs
- Both change-buffer-format tests are `#[ignore = "STUB(bp-detect)"]`: perceptual sRGB->sRGB calls `cmsDetectBlackPoint` (todo! in intents/pcs.rs). Verified by temporarily using intent 1 that the Rust sequence matches C bit-exactly; restored to intent 0 as in the testbed. Un-ignore once bp-detect lands.
- No STUB(test-formatters-float-half) markers existed.

## Review
- Compared against testcms2.c 4164-4375: all 6 functions ported, type list (27 entries, duplicates) matches, tolerance 1e-9, 5 value sets, change-buffer sequence and tolerances match.
- Ran core (2 pass, 1 ignored) and diff (3 pass, 1 ignored) in release: OK. The two ignores are legitimate (STUB(bp-detect) still todo! in intents/pcs.rs); un-ignore when it lands.
- Stricter half check (all non-NaN halves) is a documented test-side deviation, acceptable. No fixes needed.
