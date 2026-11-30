# types-mpe-matrix-clut

Ported: read_matrix, write_matrix, read_clut, write_clut in lcms-core/src/tagtypes/mpe_mc.rs (C: Type_MPEmatrix_*, Type_MPEclut_*). Diff tests: lcms-diff/tests/types_mpe_mc.rs (10), shim in lcms-diff/c/shim_cmstypes.c. DIVERGENCE logged in DIVERGENCES.md.

## Review
- Compared line by line with C; all branches present, floats via read_f32/write_f32, wrapping_mul and u16/u8 truncation match.
- Bug fixed: read_clut sliced a 8-entry grid array with `..in_ch` and panicked for 9..=15 input channels (C returns NULL via the allocator). Array is now 16 long; unit test added.
- Release tests: 11 lib tests and 10 diff tests pass; wasm32 no_std build OK.
- Open: dispatcher (types-mpe-dispatch) must wrap these functions.
