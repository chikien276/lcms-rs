# types-profile-sequence

## Files
- lcms-rs/lcms-core/src/tagtypes/pseq.rs (STUB header replaced; handlers, readers and writers; 9 unit tests)
- lcms-rs/lcms-core/src/tagtypes/registry.rs (two rows added at index 14 `pseq` and 28 `psid`, plus one `use` line)
- lcms-rs/lcms-diff/c/shim_cmstypes.c (section `types-profile-sequence` appended: `ref_ps_read`, `ref_ps_build_write`)
- lcms-rs/lcms-diff/tests/types_profile_sequence.rs (new; 8 differential tests)
- lcms-rs/lcms-diff/tests/types_registry.rs (cross-unit: `PENDING_SIGS` loses PROFILE_SEQUENCE_DESC and PROFILE_SEQUENCE_ID, count 36 - 9 becomes 36 - 7, as that file's rule requires)

## C functions ported
| C | Rust |
|---|---|
| ReadEmbeddedText | `pseq::read_embedded_text(cx, io, size) -> Result<Mlu>` |
| SaveDescription | `pseq::save_description(cx, io, &Mlu) -> Result<()>` (v2 `desc`, v4 `mluc`) |
| Type_ProfileSequenceDesc_Read | `pseq::read_profile_sequence_desc` |
| Type_ProfileSequenceDesc_Write | `pseq::write_profile_sequence_desc` |
| Type_ProfileSequenceDesc_Dup / _Free | `ProfileSequenceDescHandler::dup` (via `Seq::dup`), Free = Drop |
| ReadSeqID | `pseq::read_seq_id` (private; closure passed to `common::read_position_table`) |
| Type_ProfileSequenceId_Read | `pseq::read_profile_sequence_id` |
| WriteSeqID | `pseq::write_seq_id` (private; closure passed to `common::write_position_table`) |
| Type_ProfileSequenceId_Write | `pseq::write_profile_sequence_id` |
| Type_ProfileSequenceId_Dup / _Free | `ProfileSequenceIdHandler::dup`, Free = Drop |

Handlers: `ProfileSequenceDescHandler` (`pseq`), `ProfileSequenceIdHandler` (`psid`). Both return `TagValue::ProfileSeq(Seq)` with `n_items = 1`.

## Representation and reuse
- `Seq` (pseq-dict) and `Mlu` (mlu-store) are reused as is. An empty `Mlu` is C's NULL. No special case is needed because C's NULL and empty MLU writers emit identical bytes (MLU placeholder count 0 / record 12; text-description empty block).
- Embedded readers reuse `text::type_text_read`, `text::type_text_description_read`, `mluc::read_mlu`. Writers reuse `text::type_text_description_write` and `mluc::write_mlu`.
- Position tables reuse `common::read_position_table` and `common::write_position_table`.
- The position-table callbacks become closures (PLAN 3.8 / cmstypes-b section 3).

## Tests
- Unit (`cargo test --release -p lcms-core --lib tagtypes::pseq`): 9 pass. Cover the version-dependent type choice, pseq/psid round trips (v2 and v4), the psid base-offset rule (tag base at position 16), count bounds (0, 256, u32::MAX), the fixed-field size accounting (every tag size from 0), unknown embedded base types, dup and wrong-payload errors, handler signatures.
- Differential (`cargo test --release -p lcms-diff --test types_profile_sequence`): 8 pass, about 0.8 s.
  - build_write_matches_c (proptest, 20000 cases): random 1 to 4 records, random fields and texts (absent, empty, high bytes), all five ICC versions in use (2.1, 3.0, 3.4, 4.0, 4.3), pseq and psid. Bytes equal.
  - read_of_mutated_tags_matches_c (proptest, 20000): valid C tags cut at a random length, tag size +-12 around the true size, optional byte flip. Status, position after read and the rewrite bytes agree.
  - read_of_valid_tags_matches_c (proptest, 20000): exact tag size. Non-vacuity: psid and v4 pseq must read back on both sides.
  - every_truncation_and_tag_size_matches_c: every cut point and every tag size (0 to size + 4), fixed pseq and psid cases.
  - count_and_size_edges_match_c: counts 0, 1, 2, 254, 255, 256, 2^31-1, u32::MAX, tag sizes 0 to 200.
  - embedded_base_types_match_c: all manufacturer and model base types (text, desc, mluc, unknown) in pseq, v2 and v4, every tag size; two-record pseq; psid with mixed description types.
  - v2_desc_padding_is_not_consumed_by_the_reader and text_embedded_reads_the_full_size_of_tag: fixed cases for two C quirks (below).
- Not run: `PROPTEST_CASES` above the default; the nightly `--include-ignored` set (none for this unit).

## FIDELITY / DIVERGENCE notes
- No DIVERGENCE(types-profile-sequence) entries. No undefined behaviour in these functions needed fixing. `port/DIVERGENCES.md` is unchanged by this unit.
- Quirks replicated, confirmed against the C build by the differential tests:
  1. A v2 `desc` value is padded by the writer to a 4-byte multiple (`SaveDescription` -> `Type_Text_Description_Write`), but `Type_Text_Description_Read` does not consume the padding. A pseq record with a v2 `desc` manufacturer whose length needs padding therefore misreads the model value. Round trips of such pseq tags fail in C too. The unit test uses one-character texts (aligned) for v2.
  2. A `text` embedded value reads `SizeOfTag` bytes, not just its text. The size passed on is the one that stands at that point in the record (`SizeOfTag` is not reduced by embedded values).
- `read_embedded_text` returns `Err` for an unknown base type where C returns FALSE. Both fail the tag.
- Reuse note (not a divergence of this unit): the embedded `text` read inherits the size pre-check of `type_text_read` (DIVERGENCE(types-text-desc)).
- wasm32: `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features` finishes.

## STUBs
- Created: none.
- Resolved: `tagtypes/pseq.rs` header marker. No `#[ignore = "STUB(types-profile-sequence)"]` tests existed in the tree, so none were un-ignored.

## Shim note (for the concurrent work)
- The first version of `ref_ps_*` used a file-level `static` handler struct. Cargo runs tests in parallel threads, so concurrent calls overwrote `ICCVersion` and produced reversed `desc`/`mluc` output. The shim now declares the handler per call. The other `types-*` shims (`td_self`, `psm_self`, `mlu_self`, `sc2_self`, `mpemc_self`, `de_self`, `vcgt_self`) are file-level statics too. Owners should check that none of them is written from a parallel test if it reads `ICCVersion`.

## Cross-unit items
- `types_registry::registered_rows_are_complete_and_ordered` currently fails on VCGT (0x76636774): the `types-vcgt` unit registered its row at index 31 without removing VCGT from `PENDING_SIGS_2` in `lcms-diff/tests/types_registry.rs`. This unit's rows pass (the check reaches index 28 before index 31). Left for the vcgt owner.
- `cargo build --workspace` prints unused-dependency warnings in other crates (lcms-std / lcms-wasm). Not from this unit.

## Open issues
- None for this unit.

## Review
Reviewer checked pseq.rs line by line against cmstypes.c (ReadEmbeddedText, SaveDescription, Desc/Id Read/Write/Dup, ReadSeqID/WriteSeqID): all branches, SizeOfTag accounting, BaseOffset wrapping and count bounds match. No STUB markers remain. No fixes needed. Unit tests (9) and diff tests (8) pass in release; workspace and wasm32 no_std builds pass. Verdict: pass.
