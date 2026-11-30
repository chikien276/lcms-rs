# pseq-dict

## Files
- lcms-rs/lcms-core/src/named/seq.rs (STUB header replaced; `Seq::alloc`, `free`, `dup`; unit tests)
- lcms-rs/lcms-core/src/named/dict.rs (STUB header replaced; `Dict::alloc`, `free`, `add_entry`, `dup`, `iter`, `len`, `is_empty`; unit tests)
- lcms-rs/lcms-core/src/named/mod.rs (one shell change, see Notes: `DictEntry` name and value are `Vec<WChar>`, not `String`. Another unit edited the same file concurrently, the NamedColor fields. Both edits are present.)
- lcms-rs/lcms-diff/tests/pseq_dict.rs (new; differential tests against the C `cmsSEQ` and `cmsDICT` API)

## C functions ported
| C | Rust |
|---|---|
| cmsAllocProfileSequenceDescription | `Seq::alloc(n: u32) -> Option<Seq>` (None for n == 0 or n > 255) |
| cmsFreeProfileSequenceDescription | `Seq::free(self)` (Drop) |
| cmsDupProfileSequenceDescription | `Seq::dup(&self) -> Option<Seq>` (None when there are no descriptors) |
| DupWcs | `dict::prefix_until_nul` (private) |
| cmsDictAlloc | `Dict::alloc() -> Dict` |
| cmsDictFree | `Dict::free(self)` |
| cmsDictAddEntry | `Dict::add_entry(&mut self, name, value: Option<&[WChar]>, display_name: Option<&Mlu>, display_value: Option<&Mlu>) -> bool` (always true) |
| cmsDictDup | `Dict::dup(&self) -> Dict` |
| cmsDictGetEntryList, cmsDictNextEntry | `Dict::iter()` (C list order, newest first) |

## Representation
- `Seq` keeps `Vec<ProfileSeqDesc>`. An empty `Mlu` stands for a C NULL MLU pointer. Both duplicate to NULL (`Mlu::dup` returns None for an empty pool), so `Seq::dup` maps the NULL result back to an empty `Mlu`.
- `Dict` keeps entries in insertion order (`entries`, oldest first) and `iter()` walks them in reverse, which is C's list order. `add_entry` is O(1). `dup` is the reversed clone. In list-order terms, C's dup also reverses the list. A dup of a dup restores the original order (unit test and differential test).
- `name` and `value` are read up to their first NUL, like `DupWcs` (`mywcslen + 1` chars). `value: None` is NULL, and `Some(&[])` is a stored empty value. Display MLUs go through `Mlu::dup`, so an absent or empty MLU is stored as `None`.

## Spec correction
- `port/analysis/cmsnamed.md` section 4.4 says a Seq dup with n == 0 "treat as success with empty vec". The C source says otherwise. `cmsDupProfileSequenceDescription` calls `_cmsCalloc(n = 0, ...)`, and `_cmsCallocDefaultFn` (cmserr.c) returns NULL when `Total == 0`, so the dup fails and returns NULL. `Seq::dup` returns None for an empty `seq`, as C does. The differential test `seq_dup_with_zero_descriptors_fails_in_both` confirms this (it sets the C `n` field to 0 directly).

## FIDELITY / DIVERGENCE notes
- No DIVERGENCE(pseq-dict) entries. No undefined behaviour is fixed in these functions: the C asserts (`_cmsAssert(Name != NULL)`, `dict != NULL`) become required `&[WChar]` arguments and a non-optional `&Dict`.
- `cmsDictAddEntry` and `cmsDictDup` can only fail on allocation failure in C. That path is not modelled, so `add_entry` always returns true.

## Tests
- Unit tests (`cargo test -p lcms-core named`): 48 pass in the whole named module. The pseq-dict ones are 3 in seq and 8 in dict. They cover alloc bounds (0, 255, 256, u32::MAX), zeroed descriptors, dup field copies, empty-MLU-to-empty, the empty-sequence dup, list order, NUL truncation, None vs Some(empty) values, empty display MLU to None, and deep MLU dup.
- Differential (`cargo test -p lcms-diff --test pseq_dict`): 5 pass, and 5 pass with PROPTEST_CASES=5000.
  - seq_alloc_matches_c (proptest): n at 0, 1, 254, 255, 256, u32::MAX and random 0..=300. Presence and length match.
  - seq_fill_and_dup_match_c (proptest): 1 to 5 descriptors with random fields and random MLUs (0 to 3 ascii ops, NULL or present). Dup presence, every scalar field, ProfileID bytes, and each MLU's translation codes match. NULL-ness of C dup results matches empty-ness on the Rust side.
  - dict_build_and_dup_match_c (proptest): 0 to 5 entries with NUL-containing wide names and values, surrogates and negatives, and optional display MLUs. Setter return values, list order, names, values, display MLU codes match after the build, after a dup and after a dup of a dup.
  - seq_dup_with_zero_descriptors_fails_in_both and dict_empty_matches_c (deterministic).
- Byte-level MLU content comparison is not done. It needs Rust `Mlu::get_wide` (mlu-get, not yet implemented). The codes and counts cover the MLU's public state for now.
- wasm32: `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features` finishes.
- `cargo build --workspace` finishes.
- rustfmt check passes on owned files. `cargo clippy -p lcms-core -p lcms-diff --all-targets -- -A clippy::approx_constant` reports nothing for owned files.

## Notes and cross-unit items
- `lcms-core/src/named/mod.rs` edit: `DictEntry.name` and `DictEntry.value` changed from `String` / `Option<String>` to `Vec<codec::WChar>` / `Option<Vec<codec::WChar>>`, as PLAN 3.6 specifies. `String` cannot hold lone surrogates (0xD800..0xDFFF) or negative `wchar_t`, which a `meta` tag can carry, so the round trip would not be bit-exact. Nothing else used `DictEntry`.
- For the tag layer (types-dictionary, types-profile-sequence): a Seq descriptor MLU that is an empty `Mlu` means C NULL. Writers should treat an empty `Mlu` as absent. Dict entries use `Vec<WChar>` with no NUL. Writers add the terminator and narrow to u16 as cmstypes does.
- `cargo clippy -p lcms-core` currently fails on `cam02.rs:12` (`clippy::approx_constant`, the PLAN-mandated truncated pi). That is not in this unit. It was not changed.
- Nothing was un-ignored: there were no `#[ignore = "STUB(pseq-dict)"]` tests in the tree. The two `//! STUB(pseq-dict)` headers in seq.rs and dict.rs were replaced.

## STUBs
- Created: none.
- Resolved: `named/seq.rs`, `named/dict.rs` (the two header markers).

## Open issues
- Byte-level MLU content checks (see Tests).
- The Mlu `set_ascii` tests in the seq/dict differential tests use ASCII ops only. UTF-8 and wide setters are covered by mlu_store.

## Review

Reviewed seq.rs and dict.rs line by line against cmsnamed.c. All 10 functions are ported with C doc lines. Prepend order and the dup reversal are correct. DupWcs NUL-prefix handling is correct, and the n==0 dup returning None matches _cmsCallocDefaultFn. No STUB(pseq-dict) markers remain. Diff tests (5) and unit tests pass, and the wasm32 no_std build is OK. Verdict: pass, no changes needed.
