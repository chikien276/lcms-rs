# types-vcgt report
Files: lcms-core/src/tagtypes/vcgt.rs (impl + unit tests), tagtypes/registry.rs (row [31] VcgtHandler), lcms-diff/c/shim_cmstypes.c (ref_vcgt_*), lcms-diff/tests/types_vcgt.rs.
Ported: Type_vcgt_Read, Type_vcgt_Write, Type_vcgt_Dup, Type_vcgt_Free (Drop); VcgtHandler.
Tests: 3 unit, 5 diff (exhaustive type/channel grid, Adobe quirk, 2x20000 proptests, write/dup of table and mixed parametric curves); all pass, bit-exact.
FIDELITY/DIVERGENCE: none. Read builds zero tables then fills via table16_mut, as C does.
STUBs: resolved the registry STUB comment for row 31; none created.

## Review
Reviewed vs C Type_vcgt_Read/Write/Dup/Free line by line: branches, Adobe quirk, param mapping, float32/double conversions, pow via math all match. No STUB(types-vcgt) left. 3 unit + 5 diff tests pass (release); wasm32 no_std build OK. No changes needed. Verdict: pass.
