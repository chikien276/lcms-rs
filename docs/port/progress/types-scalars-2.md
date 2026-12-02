# types-scalars-2 report

Files: lcms-core/src/tagtypes/scalars2.rs, tagtypes/mod.rs, lcms-diff/c/shim_cmstypes.c, lcms-diff/tests/types_scalars_2.rs, docs/port/DIVERGENCES.md.
Ported: S15Fixed16, U16Fixed16, Signature, Data, DateTime, Measurement handlers (Read/Write/Dup; Free is Drop). 8 unit tests, 21 diff tests.

## Review
- Compared line by line with src/cmstypes.c: all branches match (zero-count NULL, SizeOfTag<4, INT_MAX, short read, u16f16 floor(v*65536+0.5) cast, field order for measurement).
- Fix: check_count used `n * item_size` which can overflow usize on wasm32 (n up to 2^30 times 8); changed to saturating_mul.
- Diff and unit tests run in release: all pass. wasm32 no_std build passes. No STUBs left. Divergences are documented in DIVERGENCES.md.
