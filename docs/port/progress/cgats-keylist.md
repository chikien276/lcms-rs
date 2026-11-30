# cgats-keylist
Files: lcms-rs/lcms-core/src/cgats/keylist.rs (was STUB), lcms-rs/lcms-core/src/cgats/types.rs (KeyVal gains `next_subkey`), lcms-rs/lcms-diff/tests/cgats_keylist.rs (new), lcms-rs/lcms-diff/c/shim_cgats.c (appended ref_kl_* helpers), port/DIVERGENCES.md.
Ported: IsAvailableOnList -> is_available_on_list, AddToList -> add_to_list, AddAvailableProperty -> add_available_property, AddAvailableSampleID -> add_available_sample_id.
Tests: 4 unit tests; 2 diff tests (20k random op sequences over 2 lists comparing results, LastPtr and the full list with NextSubkey links; directed quirk case). All pass.
DIVERGENCE: see DIVERGENCES.md (next_subkey field; duplicate-key error returned rather than SynError'd).
STUBs: resolved STUB(cgats-keylist). None created.
Open: the SynError message/context signal is not emitted here; table-header callers should handle Err(DuplicateKey) with the lexer unit's syn_error.

## Review
Line-by-line against C (IsAvailableOnList, AddToList, wrappers): control flow, LastPtr semantics, subkey chain quirk, NUL-terminated keys, case-insensitive compare all match. Added missing `// DIVERGENCE(cgats-keylist)` comment in add_to_list. Diff tests (2) and wasm32 build pass. No STUB markers left.
