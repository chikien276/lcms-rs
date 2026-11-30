# io-codec

Files: lcms-core/src/io/codec.rs, lcms-diff/tests/io_codec.rs. 24 C functions ported (cmsplugin.c read/write primitives, type base, alignment, date/time, _cmsGetTime pure part, _cmsIOPrintf). No STUBs. No DIVERGENCE entries; fidelity limit: unix_to_datetime returns None for years outside 0..=65535.

## Review
Line-by-line check against cmsplugin.c: all branches match (float32 double-compare plus fpclassify, 32-bit alignment wrap, printf 2047 limit and NUL-bounded comma scan, XYZ single 12-byte IO). Build, wasm32 no_std build, unit tests and 14 diff tests pass (1 exhaustive 2^32 test ignored by design). No fixes needed.
