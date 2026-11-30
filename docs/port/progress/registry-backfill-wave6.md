# registry-backfill-wave6

## Files touched
- lcms-rs/lcms-core/src/tagtypes/registry.rs: 27 rows filled in SUPPORTED_TAG_TYPES (C order, incl. Corbis row 26 and Monaco row 27 via AliasHandler); the `table_rows_follow_c_order` unit test now checks a subsequence of C order.
- lcms-rs/lcms-diff/tests/types_registry.rs: `builtin_table_is_complete` (ignored) replaced by `registered_rows_are_complete_and_ordered` (with a PENDING_SIGS list) and `every_registered_type_round_trips_like_c`.
- lcms-rs/lcms-diff/c/shim_cmstypes.c: appended `ref_treg_roundtrip` (uses `_cmsGetTagTypeHandler`).

## Rows registered (27 of 36)
0,1,2,3,4,5,6,7,8,11,12,13,15,16,17,20,21,23,24,25,26,27,30,32,33,34,35.

## Rows left as placeholder comments (9), each names its unit
- [9],[10] LUT8/LUT16: types-lut8-lut16
- [14],[28] ProfileSequenceDesc/Id: types-profile-sequence
- [18],[19] LUTA2B/LUTB2A: types-lut-atob-btoa
- [22] MPE: types-mpe-dispatch
- [29] Dictionary: types-dictionary
- [31] vcgt: types-vcgt
Each comment ends with "(STUB: row not yet registered; its owner must replace this comment with the row)". When a unit registers its row, it must also delete the signature from `PENDING_SIGS` / `PENDING_SIGS_2` in lcms-diff/tests/types_registry.rs and update the `36 - 9` count (the test fails otherwise, by design).

## Other tables audited
- SUPPORTED_TAGS (tagtypes/tags.rs): already complete (66 rows, C order, checked by its own test). Its two `decide_*` LUT selectors remain STUB(types-lut-common).
- Intent table (intents/registry.rs DEFAULT_INTENTS, 10 rows): complete.
- Formatter registry (pack/registry.rs): function-based, no placeholder rows found.
- MPE element table (`SupportedMPEtypes`, cmstypes.c ~4726): does not exist yet. It belongs to types-mpe-dispatch (tagtypes/mpe.rs is a one-line stub). Ready for it: `MpeCurveHandler` (cvst) in mpe_curves.rs and `read_matrix`/`read_clut` codecs in mpe_mc.rs; bACS/eACS are NULL-handler rows in C.

## Tests (cargo test --release)
- lcms-diff types_registry: 4 passed, 0 ignored.
- Round trip: 26 signatures with a hand-built valid sample payload each (all registered except MHC2, which has no sample) are read and written through the registry handler and through C `_cmsGetTagTypeHandler`. Status, nitems, read length and written bytes are bit-equal for the full sample and for every truncation (1..len). Stream position after a failed read is not compared (not observable through the profile API).
- lcms-core --lib tagtypes: 83 passed.
- cargo build --workspace OK; wasm32 no_std build of lcms-core OK.

## FIDELITY/DIVERGENCE
None introduced.

## Open issues
- MHC2 has no round-trip sample (covered by its own unit tests).
- After a failed truncated read, Rust and C can leave the stream at different positions (e.g. MLU truncated to 22 of 30 bytes: Rust 20, C 22). Harmless via the profile API; not recorded as a DIVERGENCE.
