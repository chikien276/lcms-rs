# types-mlu report

Files: lcms-rs/lcms-core/src/tagtypes/mluc.rs (stub replaced), lcms-rs/lcms-diff/c/shim_cmstypes.c (appended section), lcms-rs/lcms-diff/tests/types_mlu.rs (new).

Ported: Type_MLU_Read -> `read_mlu`, Type_MLU_Write -> `write_mlu` (None = NULL placeholder), Type_MLU_Dup -> `dup_mlu`, Type_MLU_Free -> Drop; `MluHandler` implements `TagTypeHandler`.

Phantom base: the C code never calls Tell; offsets are relative to the type base (record start - 8). `read_mlu`/`write_mlu` take the io positioned at `count`, so the dictionary can call them directly.

Tests: 2 unit tests; 4 diff tests (edge cases, 2x20000 proptest read cases incl. corrupted records, write+dup vs C). All pass in release. wasm32 build OK.

FIDELITY: all u32 wrap/truncation arithmetic replicated. A pool whose byte size is not a multiple of 4 keeps floor(size/4) wchars (C zero-fills the partial wchar). Pool alloc is checked against remaining stream bytes before allocating (C fails in the read anyway; same result).
DIVERGENCE: none.
STUBs: resolved STUB(types-mlu); none created.
Open: handler is not yet registered in the type registry (owned by types-type-registry).

## Review

Reviewed mluc.rs line by line against Type_MLU_Read/Write/Dup/Free in src/cmstypes.c. All branches, u32 wrapping arithmetic and error conditions match. STUB(types-mlu) resolved. No DIVERGENCE needed. Diff tests (4) and unit tests pass in release; wasm32 no_std build OK. No changes made. Verdict: pass.
