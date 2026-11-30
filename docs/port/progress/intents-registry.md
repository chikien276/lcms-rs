# intents-registry

Unit: `intents-registry` (wave 4, module `lcms_core::intents::registry`). Source: `src/cmscnvrt.c` (lines 82-163, 492-506, 672-690, 724-728, 1178-1246). Spec: `port/analysis/cmscnvrt.md` (units A, section 2 rows).

## Files
- `lcms-rs/lcms-core/src/intents/registry.rs`: implemented (STUB removed), with 7 unit tests.
- `lcms-rs/lcms-diff/c/shim_cnvrt.c` (new): replaces `src/cmscnvrt.c` in the build. Exports `ref_search_intent`, `ref_translate_non_icc_intents`, `ref_color_space_is_compatible`, `ref_is_cmyk_devicelink`.
- `lcms-rs/lcms-diff/src/ffi.rs`: decls for `cmsGetSupportedIntentsTHR`, `cmsCreateProfilePlaceholder`, `cmsSetDeviceClass`, `cmsSetColorSpace` and the four `ref_*` shims.
- `lcms-rs/lcms-diff/tests/intents_registry.rs` (new): 8 differential tests.
- `lcms-rs/lcms-core/tests/registry.rs`: un-ignored `print_supported_intents_matches_default_table`.
- `lcms-rs/lcms-diff/tests/testbed_registry.rs`: un-ignored `rust_supported_intents_match_c`.

## Functions ported (C -> Rust)
| C | Rust |
|---|---|
| `DefaultIntents[]` | `registry::DEFAULT_INTENTS` (static, `DefaultIntent { intent, description, link: BuiltinLink }`) |
| `SearchIntent` | `search_intent(ctx, intent) -> Option<IntentRef>` (plug-ins newest first, then defaults) |
| `cmsGetSupportedIntentsTHR` / `cmsGetSupportedIntents` | `supported_intents(ctx) -> Vec<(u32, String)>` (nMax dropped, full list returned) |
| `TranslateNonICCIntents` | `translate_non_icc_intents(u32) -> u32` |
| `ColorSpaceIsCompatible` | `color_space_is_compatible(ColorSpaceSig, ColorSpaceSig) -> bool` |
| `is_cmyk_devicelink` | `is_cmyk_devicelink(ProfileClassSig, ColorSpaceSig) -> bool` (pure form, see open issues) |
| `_cmsRegisterRenderingIntentPlugin` | already in `Context::register(Plugin::RenderingIntent)` (core-context); tested here via C `cmsCreateContext` plug-in chains |
| `DupPluginIntentsList`, `_cmsAllocIntentsPluginChunk` | folded into `Context` `Clone`/`dup` (core-context); covered by the `supported_list_is_defaults_then_plugins_newest_first` unit test |

`Data == NULL` reset of the intent list is reached only through `cmsUnregisterPluginsTHR`, which `Context::unregister_plugins` already implements.

Design: `search_intent` returns `IntentRef::Plugin(&IntentEntry)` or `IntentRef::Default(&'static DefaultIntent)`. The linker for a built-in is selected by `BuiltinLink { Icc, KOnly, KPlane }`. The registry does not call linkers; `icc-link`, `black-preserve-k-only` and `black-preserve-k-plane` dispatch on `BuiltinLink`.

## Tests
- `cargo test -p lcms-core --lib intents::registry`: 7 passed.
- `cargo test -p lcms-core --test registry`: 13 passed, 0 ignored.
- `cargo test -p lcms-diff --test testbed_registry`: 6 passed, 0 ignored.
- `cargo test -p lcms-diff --test intents_registry`: 8 passed.
  - `default_context_matches_c`: supported list and `SearchIntent` for codes 0..=20, plus `u32::MAX`.
  - `plugin_overrides_duplicates_and_long_descriptions_match_c`: plug-in override of intent 0, duplicate intent 99 (newest wins), a 300-byte description cut to 255, plug-in override of 13.
  - `chain_order_is_reversed_by_prepend_as_in_c`: three plug-ins with the same intent, newest-in-chain first.
  - `translate_non_icc_matches_c_for_all_16_bit_codes`: exhaustive over 0..=65535, plus `u32::MAX`.
  - `colorspace_compatibility_matches_c_for_all_known_pairs`: 24 x 24 known signatures, plus random pairs (proptest, 2000 cases).
  - `cmyk_devicelink_matches_c_on_profile_objects`: real C placeholder profiles for 7 classes x 5 spaces.
- `cargo build --workspace`: OK.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `rustfmt --check` on my files: clean after formatting.

## FIDELITY / DIVERGENCE notes
- No new DIVERGENCE. All outputs are bit-for-bit equal to C on the tested domains. The table and the comparisons use only integers and strings, so there is no float fidelity question.
- Ownership of `DefaultIntents`: `units.json` notes say `black-preserve-k-plane` owns the table. I defined it here, because `supported_intents` and `search_intent` need it and the notes say it has no linker dependency. `black-preserve-k-plane` should use `registry::DEFAULT_INTENTS` and `BuiltinLink` and must not define a second table.

## STUBs created
- None.

## STUBs resolved
- `STUB(intents-registry)` in `lcms-core/src/intents/registry.rs::supported_intents`.
- Un-ignored: `lcms-core/tests/registry.rs::print_supported_intents_matches_default_table`, `lcms-diff/tests/testbed_registry.rs::rust_supported_intents_match_c`.

## Open issues
1. `is_cmyk_devicelink` is the pure form on the two header fields. The profile wrapper (`Profile` -> class and space) needs the io0-profile-struct header getters, which are still STUB. That wrapper should be added when those getters land, and its test can then use the same C placeholder setup.
2. Non-ASCII plug-in descriptions. `Context::register` (core-context, `context.rs`) cuts the description at a UTF-8 char boundary at or below 255 bytes. C copies 255 raw bytes, which can split a multibyte character. A Rust `String` cannot hold that, so the result can be up to 3 bytes shorter than C. This divergence was introduced by core-context and is not marked there, and it is not in `DIVERGENCES.md`. It should be logged by the core-context owner (or in `DIVERGENCES.md` with a marker in `context.rs`). The differential tests use ASCII only.
3. `lcms-diff/c/shim_cnvrt.c` replaces `src/cmscnvrt.c` in the build. The `pcs-conversion` and `icc-link` units also work on that file. If they need more exports, they should add them to this same shim. A second shim for `cmscnvrt.c` would fail the build with duplicate symbols.

## Review
Reviewed registry.rs against cmscnvrt.c (DefaultIntents, SearchIntent, cmsGetSupportedIntentsTHR, TranslateNonICCIntents, ColorSpaceIsCompatible, is_cmyk_devicelink, register/dup folded into Context). All branches match; no STUBs left. Ran lib (7), diff intents_registry (8), testbed_registry (6) tests and wasm32 build: all pass. Only fix: logged the non-ASCII description truncation divergence in DIVERGENCES.md (marker in context.rs belongs to core-context). Verdict: pass.
