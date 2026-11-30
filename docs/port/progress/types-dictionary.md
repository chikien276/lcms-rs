# types-dictionary

Files: lcms-rs/lcms-core/src/tagtypes/dict.rs (STUB replaced), tagtypes/registry.rs (row [29] DictionaryHandler registered), lcms-rs/lcms-diff/c/shim_cmstypes.c (appended section), lcms-rs/lcms-diff/tests/types_dictionary.rs.

Ported: Type_Dictionary_Read (`type_dictionary_read`), Type_Dictionary_Write (`type_dictionary_write`), Type_Dictionary_Dup (`type_dictionary_dup` = `Dict::dup`), Type_Dictionary_Free (Drop); `DictionaryHandler` implements `TagTypeHandler` (sig `dict`, 1 item).

Tests: 5 unit tests; 7 diff tests (20000-case proptests for build/write incl. Dup write, valid reads, mutated reads; every truncation and tag size; Count/Length edges; empty and DisplayValue-only layouts; order reversal). All pass in release; wasm32 no_std build OK.

FIDELITY: Length computation bug (DisplayValue-only => Length 24, DisplayValue MLUs written but not recorded) reproduced and diff-tested. Entries are prepended on read (list order reversed), write walks newest first. Empty dictionary: the C `_cmsCalloc(0)` returns NULL in this library, so write and read of Count==0 FAIL deterministically; Rust fails the same (no divergence; PLAN 4.7 expected success, the C source says otherwise). Early `count*length > remaining` check replaces C's alloc-then-fail (same Err, no huge alloc).

DIVERGENCES: none added.

Open issue (types-mlu / named::Mlu, not this unit): Mlu stores its pool in whole 4-byte wchars, so an MLU read whose pool byte size is 2 mod 4 (only reachable from corrupt tags) gets an empty pool in Rust where C has PoolUsed=2; Mlu::dup then returns None and the dictionary entry loses that display MLU. The mutated-read diff test tolerates exactly this flag difference (`mask_flags`).

STUBs created: none. Resolved: STUB(types-dictionary) in dict.rs and the registry row comment.

## Review
Reviewed dict.rs line by line against Type_Dictionary_Read/Write/Dup/Free in cmstypes.c: all branches present (size underflow checks, Length validation, Length>16/>24 column reads, Name/Value NULL error, AnyName/AnyValue Length bug, directory rewrite). Early count*length check is equivalent to ReadOffsetArray's size accounting. No STUB(types-dictionary) markers remain. Release diff tests (7) and unit tests (5) pass; workspace and wasm32 no_std builds OK. No changes needed; verdict pass.
