# io0-tag-dir report

## Files touched
- `lcms-rs/lcms-core/src/profile/tagdir.rs`: replaces the placeholder. Tag directory lookup, slot creation and
  deletion, link queries, and the bodies of `cmsWriteRawTag` and `cmsLinkTag`. Unit tests (21).
- `lcms-rs/lcms-diff/c/shim_io0_version.c`: appended the `io0-tag-dir` wrappers (`ref_search_one_tag`,
  `ref_new_tag`, `ref_delete_tag_by_pos`, `ref_free_one_tag`, `ref_is_type_supported`, `ref_dir_entry`). The file
  header says other io0 units add their static-helper wrappers here. Nothing else in it changed.
- `lcms-rs/lcms-diff/tests/io0_tag_dir.rs` (new): differential tests against the C reference (6 tests).
- `port/DIVERGENCES.md`: appended section `## io0-tag-dir` (3 items).
- `port/progress/io0-tag-dir.md` (this file).
- Not touched: the C sources, `profile/tagrw.rs` (io0-tag-rw), `profile/mod.rs`, other units' files.

## C functions ported
| C | Rust | Notes |
|---|---|---|
| `SearchOneTag` (static) | `Profile::search_one_tag(sig) -> Option<usize>` | First slot with the signature. |
| `_cmsSearchTag` | `Profile::search_tag(sig, follow_links) -> Option<usize>` | Cycle guard, DIVERGENCE 1. |
| `_cmsDeleteTagByPos` | `Profile::delete_tag_by_pos(i)` | Keeps the slot and its handler. DIVERGENCE 2 and 3. |
| `_cmsNewTag` | `Profile::new_tag(sig) -> Result<usize>` | Appends a slot named 0, as C leaves `TagNames` unset. Range error at 100 slots. |
| `cmsIsTag` | `Profile::is_tag(sig) -> bool` | |
| `freeOneTag` (static) | `Profile::free_one_tag(i)` | Drops the payload, keeps `save_as_raw`. Needed by the close path (io0-save or profile close). |
| `IsTypeSupported` (static) | `profile::tagdir::is_type_supported(&TagDescriptor, TagTypeSig) -> bool` | Only the first 20 types are looked at. |
| `cmsLinkTag` | `Profile::dir_link_tag(sig, dest) -> Result<()>` | Body only. See open issue 1. |
| `cmsTagLinkedTo` | `Profile::tag_linked_to(sig) -> Option<TagSig>` | `None` for missing and unlinked. |
| `cmsWriteRawTag` | `Profile::dir_write_raw_tag(sig, data) -> Result<()>` | Body only. See open issue 1. |
| `_cmsGetTagTrueType` | `Profile::tag_true_type(sig) -> Option<TagTypeSig>` | Follows links. |

Test hooks (`#[doc(hidden)]`): `DirEntry` and `Profile::tag_dir_entries()`, a snapshot of all parallel C arrays.

## Tests and results
- Unit (`cargo test --release -p lcms-core --lib profile::tagdir`): 21 pass. They cover search and chain
  following, the longest acyclic chain (99 links, no false cycle), cycles and self links, the 100-slot cap,
  payload deletion, handler retention, raw writes (copy, offset kept, empty placeholder, link and handler cleared),
  links (extent zeroed, link-to-0 is unlinked), `tag_true_type`, the 20-type cap in `is_type_supported`, and
  directory snapshots.
- Differential (`cargo test --release -p lcms-diff --test io0_tag_dir`): 6 pass.
  - `dir_ops_match_c`: proptest, 3000 cases of 1 to 39 random operations on a 6-name pool (writes including empty
    payloads, links including to 0, new slots, deletes, frees, queries). The whole directory is compared after every
    step. Queries on cyclic chains are checked on the Rust side only.
  - `cap_of_one_hundred_slots_matches_c`: 100 slots, then refusals at the cap, and position reuse for existing names.
  - `longest_acyclic_chain_matches_c`: 99 links plus a raw tail, followed on both sides.
  - `write_empty_raw_tag_leaves_placeholder_like_c`: empty write, placeholder named 0.
  - `is_type_supported_matches_c` (proptest, 3000 cases) and `is_type_supported_all_builtin_pairs_match_c`: every
    built-in descriptor against every built-in type, random words, and missing descriptors (C -1).
- Neighbouring io0 differential tests still pass: `io0_profile_struct` (8), `io0_header_rw` (5), `io0_version` (7).
- `cargo build --workspace`: OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `rustfmt --check` on both new files: clean.

## FIDELITY / DIVERGENCE
- DIVERGENCE(io0-tag-dir) 1: a cyclic link chain makes `search_tag` (and `tag_true_type`) return `None` after 100 links. C does not terminate. Listed in `port/DIVERGENCES.md`.
- DIVERGENCE(io0-tag-dir) 2: `delete_tag_by_pos` also frees a decoded payload on a slot with no handler. C leaks it there. Listed.
- DIVERGENCE(io0-tag-dir) 3: `delete_tag_by_pos` and `free_one_tag` ignore out-of-range indices. C reads out of bounds. Listed.
- No float arithmetic here. No FIDELITY notes.
- Semantics kept on purpose: `_cmsNewTag` on an existing name deletes the payload and keeps the position, the offset, the size, the link and the handler. `cmsWriteRawTag` keeps the old offset. `cmsLinkTag` keeps the old handler. A failed raw copy leaves signature 0 and the raw flag set.

## STUBs
- Created: none.
- Resolved: the placeholder `tagdir.rs` (its `STUB(io0-tag-dir)` marker is gone, and no other STUB(io0-tag-dir) remains in the tree).
- Un-ignored: none. No test carried `#[ignore = "STUB(io0-tag-dir)"]`.
- Still open, owned by io0-tag-rw: `tagrw.rs` `write_raw_tag` and `link_tag` are `todo!("STUB(io0-tag-rw)")`.

## Open issues
1. **Wiring, owned by io0-tag-rw.** `profile/tagrw.rs` has `write_raw_tag` and `link_tag` as `todo!` stubs marked `STUB(io0-tag-rw)`. This unit was not allowed to edit that file. Their bodies are `Profile::dir_write_raw_tag` and `Profile::dir_link_tag`. The io0-tag-rw coder should change those two methods to delegate to them (one line each). Until then the public `Profile::write_raw_tag` and `Profile::link_tag` panic, and the differential tests call the `dir_*` names.
2. **`new_tag` contract.** A new slot is named 0 until the caller names it, as in C. `write_tag` (io0-tag-rw) must set `slot.sig` after `new_tag`. `dir_*` do this already.
3. `freeOneTag` (`free_one_tag`) is ready for the profile close path in io0-save.

## Review
Reviewed tagdir.rs line by line against cmsio0.c (SearchOneTag, _cmsSearchTag, _cmsDeleteTagByPos, _cmsNewTag, cmsIsTag, freeOneTag, IsTypeSupported, cmsLinkTag, cmsTagLinkedTo, cmsWriteRawTag, _cmsGetTagTrueType). All branches match; the three DIVERGENCEs are marked in code and listed in DIVERGENCES.md. No float math, no unsafe, no_std OK. Re-ran: 21 unit and 6 differential tests pass (release), wasm32 build OK. No changes needed. Open: tagrw.rs write_raw_tag/link_tag must delegate to dir_* (io0-tag-rw).
