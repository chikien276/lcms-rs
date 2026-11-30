# Unit report: types-tag-registry

## Files touched
- `lcms-rs/lcms-core/src/tagtypes/tags.rs`: replaced the `STUB(types-tag-registry)` shell with the implementation.
- `lcms-rs/lcms-diff/c/shim_cmstypes.c`: appended a `types-tag-registry` section (`ref_tg_*` wrappers). Nothing else in the file was changed.
- `lcms-rs/lcms-diff/tests/types_tag_registry.rs`: new differential test file.
- `port/progress/types-tag-registry.md`: this report.

No other unit's files were edited. `port/DIVERGENCES.md` was not changed because no DIVERGENCE was introduced.

## Functions ported (C names)
- `SupportedTags` (66 descriptors, C order) -> `tags::SUPPORTED_TAGS` (a `static` array). Built from src/cmstypes.c by a script, with each row checked against its `nSupportedTypes` count. The DecideType assignment follows the C table.
- `_cmsGetTagDescriptor` -> `tags::get_tag_descriptor(&Context, TagSig) -> Option<&TagDescriptor>`. Plug-ins are searched first (newest first), then the built-in table. The match is exact, so a plug-in registered with signature 0 is found by a lookup of 0.
- `_cmsRegisterTagPlugin` -> `tags::register_tag_plugin(&mut Context, Option<(TagSig, TagDescriptor)>)`. `Some` goes through `Context::register(Plugin::Tag)`. `None` clears only the plug-in tag list (C `TagPluginChunk->Tag = NULL`). The built-ins remain.
- `_cmsAvoidTypeCheckOnTags` -> `tags::avoid_type_check_on_tags(&Context)`. True if a plug-in has signature 0. Only plug-ins are checked.
- `DupTagList` -> `tags::dup_tag_list(&[..]) -> Vec<..>`. `Context::clone` gives the same copy.
- `_cmsAllocTagPluginChunk` -> `tags::alloc_tag_plugin_chunk(Option<&Context>) -> Vec<..>`. With a source the list is duplicated, otherwise it is empty.

## Decide-function wiring
- `DecideXYZtype`, `DecideCurveType`, `DecideTextType` and `DecideTextDescType` point at the owner functions that already exist: `scalars::decide_xyz`, `curves::decide_curve_type`, `text::decide_text_type` and `text::decide_text_desc_type`.
- `DecideLUTtypeA2B` / `DecideLUTtypeB2A` are owned by `types-lut-common`, which is not written yet. `tags.rs` has `pub fn decide_lut_type_a2b` and `pub fn decide_lut_type_b2a`, each with `todo!("STUB(types-lut-common)")` and a `// STUB(types-lut-common)` marker. The AToB0-2, BToA0-2, Gamut and Preview0-2 descriptors point at them. The types-lut-common owner should replace these two bodies, or re-point the table rows at the real functions.
- `CORBIS_BROKEN_XYZ_TYPE` (0x17A505B8) and `MONACO_BROKEN_CURVE_TYPE` (0x9478ee00) are defined in `tags.rs`. They are not in `sig.rs`.

## Tests
- Rust unit tests (`cargo test --release -p lcms-core --lib tagtypes::tags`): 7 tests, all pass. They cover table size and uniqueness, row spot checks, the DecideType identities, the miss cases, plug-in shadowing and newest-wins, the NULL clear, the signature-0 flag, and alloc/dup order.
- Differential tests (`cargo test --release -p lcms-diff --test types_tag_registry`): 9 tests, all pass in about 0.1 s of test time.
  - `builtin_table_matches_c_order`: all 66 entries, in order, against the C list walked through the shim.
  - `builtin_fields_for_known_tags`, `unknown_signature_misses_in_both`.
  - `lookup_matches_c` (proptest, 4000 cases): random u32 signatures and table members.
  - `plugin_sequence_matches_c` (proptest, 2000 cases): sequences of 0-12 registrations and NULL clears. After every step it compares every lookup, over the whole table plus 0 and u32::MAX, and the avoid flag.
  - `dup_context_matches_c` (proptest, 2000 cases): `cmsDupContext` against `Context::clone`, and checks that later changes on the original do not leak.
  - `plugin_shadows_builtin_then_null_restores`, `signature_zero_plugin_sets_flag_and_matches_lookup_of_zero`, `alloc_chunk_matches_c_dup_order`.
  - The decide function is compared by identity (C pointer vs Rust fn pointer), not by calling it.
- No test carried `#[ignore = "STUB(types-tag-registry)"]`. None needed un-ignoring.

## FIDELITY / DIVERGENCE notes
- None introduced. Lookups, the table and the plug-in semantics match C bit for bit.
- The Rust `supported_types` is a `Vec`/slice, so it has no 20-entry limit. C's `cmsPluginTag` has a fixed array of `MAX_TYPES_IN_LCMS_PLUGIN` (20), and a larger `nSupportedTypes` would overrun it in C. This is an API difference, not a behaviour the tests can reach, so it is not logged as a DIVERGENCE.
- `DecideType` is `fn` pointer only, per PLAN 3.8, so a plug-in cannot supply a closure. This is also the PLAN's signature and is left unchanged.

## STUBs
- Created: `decide_lut_type_a2b`, `decide_lut_type_b2a` (`STUB(types-lut-common)`) in `tags.rs`.
- Resolved: `STUB(types-tag-registry)` in `tags.rs`.

## Build
- `cargo build --workspace`: passes.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: passes.

## Open issues
- The repo has no `AGENTS.md`, which the global instructions ask to read first. `PLAN.md` says the same. Nothing was read in its place.
- `_cmsGetTagTypeHandler` and the type registry belong to `types-type-registry`, not this unit.
- Nothing calls the built-in descriptors' `decide_type` yet. The write path (cmsio0 tag writer) that uses them is a later unit. The LUT placeholders panic if called before types-lut-common lands.

## Review
Reviewer checked SUPPORTED_TAGS (66 rows) against C SupportedTags row by row (elem count, type order, decide fn), plus get/avoid/register/dup/alloc semantics. No problems found, no edits. Unit tests and 9 diff tests pass in release; wasm32 no_std build OK. STUB(types-lut-common) placeholders remain for the owner of that unit.
