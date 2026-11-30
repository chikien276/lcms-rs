# io1-profile-sequence

## Files
- lcms-rs/lcms-core/src/iccio/seq.rs (STUB header replaced; 4 C functions ported; 11 unit tests)
- lcms-rs/lcms-diff/tests/io1_profile_sequence.rs (new; 7 differential tests, 2000/2000/2000 proptest cases)
- port/progress/io1-profile-sequence.md (this report)
- port/DIVERGENCES.md: unchanged (no divergence introduced)

## C functions ported
| C | Rust |
|---|---|
| _cmsReadProfileSequence | `iccio::seq::read_profile_sequence(&Profile) -> Option<Seq>` |
| _cmsWriteProfileSequence | `iccio::seq::write_profile_sequence(&mut Profile, &Seq) -> Result<()>` (Err where C returns FALSE) |
| GetMLUFromProfile (static) | private `get_mlu_from_profile(&Profile, TagSig) -> Option<Mlu>` |
| _cmsCompileProfileSequence | `iccio::seq::compile_profile_sequence(&[&Profile]) -> Option<Seq>` (ContextID dropped) |

Private helpers: `read_opt` (C `cmsReadTag` as NULL-or-value), `seq_of`, `compile_desc` (the loop body).

## Representation
- A missing tag, or a tag that fails to read, is `None`. C's `cmsReadTag` returns NULL for both, so `read_tag` errors are mapped to absent.
- An empty `Mlu` stands for a NULL MLU in a descriptor, as in pseq-dict. `Mlu::dup` already maps an empty pool to None, so `unwrap_or_default()` gives C's NULL.
- `read_profile_sequence` merges as C does. With equal counts, each descriptor takes the `psid` ProfileID and a dup of the `psid` description, which replaces the `pseq` one. With unequal counts, the `pseq` dup is returned.
- Version gate: `encoded_icc_version() >= 0x0400_0000` (C `0x4000000`).

## Tests
- Unit (`cargo test --release -p lcms-core --lib iccio::seq`): 11 pass. Cover both tags absent, pseq-only, psid-only, merge with replaced description, mismatched counts, v2 and v4 writes, empty-sequence write failure, compile from header and tags (technology, MLUs, absent tags), count bounds 0, 255, 256, and the empty-MLU-is-NULL case.
- Differential (`cargo test --release -p lcms-diff --test io1_profile_sequence`): 7 pass, about 0.04 s.
  - read_profile_sequence_matches_c (proptest, 2000): C writes both tags, one, or neither, through the cooked writer or as raw bytes (random bodies, count 0). It also gives psid the same count as pseq in some cases. Compared: NULL-ness, every field, every MLU's translation codes and ASCII text, on the same saved image opened on both sides. About 40% of cases return NULL and the rest return sequences of 1, 2 or 3 descriptors.
  - write_profile_sequence_matches_c (proptest, 2000): versions 2.1, 3.0, 4.0, 4.3, 0 to 3 descriptors. Compared: write status, then the raw bytes of pseq and psid on both sides.
  - compile_profile_sequence_matches_c (proptest, 2000): 1 to 4 C-built profiles with random header fields, technology and MLU tags. Compared: all descriptor fields and MLUs.
  - read_none_when_both_absent_matches_c, read_merge_and_mismatch_match_c, read_zero_count_tag_is_null_in_both, compile_zero_and_too_many_profiles_match_c (deterministic; 0, 255 and 256 profiles).
- Build: `cargo build --workspace` passes. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features` passes. rustfmt is clean on both owned files. clippy reports nothing for these files.

## FIDELITY / DIVERGENCE notes
- No DIVERGENCE(io1-profile-sequence) entries. The C functions have no undefined behaviour that needed fixing here.
- `get_mlu_from_profile` returns None for a tag whose decoded value is not `TagValue::Mlu`. C would reinterpret the payload. The tag registry only allows desc and mluc types for these tags, so this arm is unreachable and is not a divergence in practice.
- C allows several C-side quirks that the port keeps: a dup of a count-0 sequence is NULL, and a psid description replaces the pseq one.

## STUBs
- Created: none.
- Resolved: `iccio/seq.rs` header marker. No `#[ignore = "STUB(io1-profile-sequence)"]` tests existed in the tree, so none were un-ignored.

## Cross-unit observations (not changed)
- lcms-diff test writers must avoid a second MLU translation with the same language and country. C `AddMLUBlock` and Rust `add_block` both refuse it, so the diff generator deduplicates. Other units that build MLUs in C may hit the same refusal.
- Inherited from types-profile-sequence: a v2 `desc` MLU is padded on write but not consumed on read, so a pseq round trip with an unaligned v2 manufacturer misreads the model. Both C and Rust do this. The compile and read paths here do not change it.

## Open issues
- None for this unit.

## Review
Reviewed seq.rs line by line against cmsio1.c (read/write/GetMLUFromProfile/compile): all branches match, no STUB markers remain, no_std clean, no unsafe, no divergences needed. Unit tests (11), diff tests (7) and wasm32 build pass. No changes made.
