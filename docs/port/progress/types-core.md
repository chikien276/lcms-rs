# types-core
Files: lcms-core/src/tagtypes/common.rs, lcms-diff/c/shim_cmstypes.c (new shim replacing src/cmstypes.c; other types-* units append wrappers), lcms-diff/tests/types_core.rs, docs/port/DIVERGENCES.md.
Ported: is_surrogate, is_high_surrogate, is_low_surrogate, surrogate_to_utf32, convert_utf16_to_utf32, _cmsReadWCharArray (read_wchar_array), _cmsWriteWCharArray (write_wchar_array), ReadPositionTable, WritePositionTable (closure callbacks). HandlerCx/TagTypeHandler/TagValue already finalised in tagtypes/mod.rs; left unchanged.
Tests: 4 unit tests, 9 diff tests (exhaustive u16 predicates, proptest 20k read/write wchar, position table cases incl. u32 wrap, count 0, failing callbacks, short output). All pass; wasm32 no_std build ok.
FIDELITY: count==0 fails in both position-table functions (C calloc(0)==NULL); surrogate as last unit consumes an extra u16; write maps non-BMP/surrogates/negatives to '?'; n>=2^31 treated as negative i32.
DIVERGENCE: bounds-checked output in convert_utf16_to_utf32.
STUBs: resolved STUB(types-core) in common.rs; none created. No #[ignore] tests to un-ignore.
Open: other units must append to shim_cmstypes.c, not create a second shim including cmstypes.c.

## Review
Reviewed common.rs line by line against src/cmstypes.c (surrogate helpers, convert_utf16_to_utf32, _cmsRead/WriteWCharArray, Read/WritePositionTable): no discrepancies. Wrapping arithmetic, extra-unit consumption, count==0 failure and error paths match C. DIVERGENCE(types-core) recorded in DIVERGENCES.md. No STUB markers remain. Re-ran unit tests (4), diff tests (9), workspace build and wasm32 no_std build: all pass. Verdict: pass, no changes.
