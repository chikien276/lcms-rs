# types-dict-elems

Files: lcms-rs/lcms-core/src/tagtypes/dict_elems.rs (STUB replaced), lcms-rs/lcms-diff/c/shim_cmstypes.c (appended section), lcms-rs/lcms-diff/tests/types_dict_elems.rs, port/DIVERGENCES.md.

Ported: AllocElem, FreeElem/FreeArray (Drop), AllocArray, ReadOneElem, ReadOffsetArray, WriteOneElem, WriteOffsetArray, ReadOneWChar, mywcslen, WriteOneWChar, ReadOneMLUC, WriteOneMLUC.

API: `DicElem{offsets,sizes}`, `DicArray{name,value,display_name,display_value: Option<DicElem>}`; strings `Option<Vec<WChar>>` cut at first NUL; MLU via `Option<Mlu>`; `self` replaced by `&Context`. `write_one_mluc` takes `Option<&mut DicElem>` (None = bug-compatible absent column: MLU bytes written, nothing recorded).

Tests: 11 diff tests (alloc, read/write directory with sot accounting, wchar read/write, MLUC read/write modes; 20000-case proptests) + 2 unit tests; all pass in release.

Notes: alloc_elem(0) fails like C calloc(0). DIVERGENCE(types-dict-elems): write_one_mluc with None mlu and absent column (C NULL deref) is a no-op. Diff test compares stream position after read_one_mluc only on success: on failure read_mlu (types-mlu) pre-checks pool size so the position differs from C (not this unit).
Dictionary callers should pre-check `count * 16 <= remaining` before alloc_array to avoid large allocs (not done here).
No STUBs created. Resolved: STUB(types-dict-elems).

## Review
Reviewed dict_elems.rs line by line against cmstypes.c (AllocElem..WriteOneMLUC): all 13 functions ported with C doc lines, branches and sot accounting match, no STUB markers left, no unsafe, no_std OK. Diff tests (11) and unit tests (2) pass in release; wasm32 build OK. No changes needed.
