# types-lut-common

Files: lcms-core/src/tagtypes/lut_common.rs (new content), tagtypes/tags.rs (stubs replaced by re-export of
lut_common::decide_lut_type_a2b/_b2a), lcms-diff/c/shim_cmstypes.c (types-lut-common section appended),
lcms-diff/tests/types_lut_common.rs.

Ported: uipow, Read8bitTables, Write8bitTables, Read16bitTables, Write16bitTables, ReadMatrix, WriteMatrix,
DecideLUTtypeA2B, DecideLUTtypeB2A (snake_case; read_* append the stage to a &mut Pipeline).

Tests: 12 diff tests (proptest 20000 cases for random reads/writes/uipow; edge cases), all pass in release; 1 unit test.
No DIVERGENCE. Notes: write_matrix errors on a non-matrix stage and write_8bit_tables on too few curves (C reads
OOB); decide_* treat a non-Lut TagValue as a 16-bit LUT.
STUBs resolved: the two decide_lut_type_* placeholders in tags.rs. None created.

## Review
Reviewed lut_common.rs line by line against cmstypes.c: all 9 functions ported with C: docs, branches match
(uipow wrapping/overflow, 8-bit ident-curve special case, 16-bit n_entries 0/1 handling, matrix offset None -> zeros,
decide_*). No STUB(types-lut-common) markers remain. No fixes needed. 12 diff tests pass (release), wasm32 and
workspace builds succeed. Verdict: pass.
