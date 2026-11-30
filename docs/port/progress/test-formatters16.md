# test-formatters16

Unit: `test-formatters16` (module `lcms-core/tests`). C: `testbed/testcms2.c` 3905-4160.

## Files
- `lcms-rs/lcms-core/tests/formatters16.rs`: `check_single_formatter16` + test `formatters16`.
- `lcms-rs/lcms-core/tests/formatters16_types.rs`: the 161-entry `C(...)` table (`FORMATS_16`, order and duplicates kept), shared with the diff test.
- `lcms-rs/lcms-diff/tests/testbed_formatters16.rs`, `lcms-rs/lcms-diff/c/shim_formatters16.c` (drives C `_cmsGetFormatter` pack/unpack pair).

## Functions ported
`CheckSingleFormatter16`, `CheckFormatters16` (stops at first failure like `FormatterFailed`). The stride-1 "debug replay" is dropped (no effect on result).

## Tests
- `cargo test --release -p lcms-core --test formatters16`: 1 passed (all 161 types round-trip).
- `cargo test --release -p lcms-diff --test testbed_formatters16`: 2 passed. For every table type, strides 1/2 (testbed value sets) and 1/2/3/7/16 (boundary + random values): formatter presence, packed bytes (1024-byte buffer), unpacked words and returned positions are bit-exact vs C.
- `cargo build --workspace` and the wasm32 no_std build finish.

## Notes
No DIVERGENCE, no STUBs created/resolved (no STUB(test-formatters16) marker existed). The diff test needs `extern crate lcms_diff;` so the C archive is linked.

## Review
Reviewer checked the port against testbed/testcms2.c 3905-4160. The 161-entry type table matches the C `C(...)` list exactly (order and duplicates). The pack/unpack logic, value shifting for 8-bit formats and first-failure stop match C. The dropped stride-1 debug replay has no effect on the result. Release tests pass (lcms-core formatters16: 1, lcms-diff testbed_formatters16: 2) and the wasm32 no_std build is fine. No DIVERGENCEs or STUBs. No changes needed. Verdict: pass.
