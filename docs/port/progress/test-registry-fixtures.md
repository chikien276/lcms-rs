# test-registry-fixtures report

Unit: `test-registry-fixtures` (wave 3, module `lcms-core/tests`). Source: `testbed/testcms2.c` `main()` and `PrintSupportedIntents`. Spec: `port/analysis/testcms2-c.md` (section 2, `main` and `PrintSupportedIntents` rows; section 6, T1). Depends on `test-harness` (done).

## Files
- `lcms-rs/lcms-core/tests/common/registry.rs` (new): the ordered table `CHECKS` (167 rows, C order), `CheckSpec`, `Group`, `Kind`, `Options` and `parse_args` (argc rules of `main`), `should_run`, `DEFAULT_INTENTS`, `format_supported_intents`, `print_supported_intents`, `LCMS_VERSION`.
- `lcms-rs/lcms-core/tests/common/mod.rs`: one line, `pub mod registry;` (test-harness file, mod line only).
- `lcms-rs/lcms-core/tests/registry.rs` (new): 13 tests (12 run, 1 ignored on a STUB).
- `lcms-rs/lcms-core/src/intents/registry.rs`: added the signature `supported_intents(&Context) -> Vec<(u32, String)>` with `todo!("STUB(intents-registry)")`, per PLAN 4.6, so PrintSupportedIntents compiles against its final signature.
- `lcms-rs/lcms-diff/src/ffi.rs`: decls for `cmsGetEncodedCMMversion` and `cmsGetSupportedIntents`.
- `lcms-rs/lcms-diff/tests/testbed_registry.rs` (new): 6 differential tests (5 run, 1 ignored on a STUB).

## Functions ported (C -> Rust)
- `main` (registry part) -> `common::registry::CHECKS` table plus `Options`/`parse_args`/`should_run`. Counts: 8 base rows (`CheckBaseTypes` ... `CreateTestProfiles`), 142 core rows (6 exhaustive), 17 plugin rows. Total 167. Setup rows (`CreateTestProfiles`, `CreateNamedColorProfile`) are marked `Kind::Setup`.
- `main` preamble (`LCMS_VERSION` header check) -> `registry::LCMS_VERSION` (2200), checked against C `cmsGetEncodedCMMversion()`.
- `PrintSupportedIntents` -> `registry::print_supported_intents` (calls the STUB) and `format_supported_intents` (pure, the printf layout).

## Layout decisions
- The table is data. Each row names the C function and group. Check bodies live in their own units' test files, so the table does not call them.
- Exhaustive rows: the six C `Exhaustive` gates (1D `n` and descending, four 3D). Each owning test must be `#[ignore]`. Nightly runs `cargo test -- --include-ignored`.
- Not rows, on purpose: `SpeedTest*` (criterion benches, PLAN 6.4), the Windows-only zoo check (`lcms-std/tests/zoo.rs`), the commented-out `CheckCMYKRelCol`, and the memory-plugin and temp-file cleanup code (PLAN 6.6).
- `CMS_NO_HALF_SUPPORT` is undefined in the reference build, so `CheckFormattersHalf` and `CheckPlanarHalf2int8` stay in the table.
- `--chdir` is accepted and recorded but has no effect, because fixtures are embedded. C ignores any argv that is not exactly `--exhaustive` or `--chdir <dir>`, and so does `parse_args`.
- Titles are trimmed of the C trailing spaces. The table test asserts this.

## Tests added and results
`cargo test -p lcms-core --test registry`: 12 passed, 1 ignored (`print_supported_intents_matches_default_table`, STUB(intents-registry)).
- `table_has_the_shape_of_testcms2_main`, `groups_run_in_c_order`, `titles_and_c_names_are_unique_and_trimmed`, `exhaustive_rows_are_the_six_gated_in_main`, `setup_rows_only_create_fixtures`, `half_float_rows_are_present_because_c_defines_no_null_half_support`.
- `parse_args_follows_the_argc_rules_of_main`, `exhaustive_rows_run_only_with_the_flag`.
- `default_intents_are_in_dictionary_order`, `print_format_matches_the_c_printf_layout`, `lcms_version_is_the_header_value`.
- `fixtures_on_disk_match_the_embedded_set`: the `.icc` files in `testbed/` equal `FIXTURES` in name, size and bytes.

`cargo test -p lcms-diff --test testbed_registry`: 5 passed, 1 ignored (`rust_supported_intents_match_c`, STUB(intents-registry)).
- Differential against C: `c_encoded_cmm_version_is_lcms_version` (C returns 2200), `c_count_does_not_depend_on_nmax` (count 10 with NULL arrays, and a 3-entry request still returns 10 and writes only 3), `c_default_intents_are_the_icc_table` (C codes and descriptions exact), `c_fixtures_open_as_testcms2_expects` (the 8 good fixtures open in C, `bad.icc` and `toosmall.icc` are rejected), `c_rejects_null_and_short_memory_profiles` (`cmsOpenProfileFromMem(NULL,3)` and `"123"` fail, as in `CheckBadProfiles`).
- Ignored `rust_supported_intents_match_c` and `print_supported_intents_matches_default_table` were run with `--include-ignored`. Both fail only with `not yet implemented: STUB(intents-registry)`.

`cargo test -p lcms-core` (whole crate): 185 passed, 3 ignored, 0 failed. The other ignored tests are STUB(gamma-curve) and are unrelated.
`cargo build --workspace`: OK. Only pre-existing manifest warnings.
`cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK (`export PATH=/opt/homebrew/opt/rustup/bin:$PATH` is required; the earlier E0463 problem did not recur).
`rustfmt --check` on the new files: clean.

## FIDELITY / DIVERGENCE notes
- No DIVERGENCE entries. No library arithmetic was written, only test tables and one stub signature.
- The intents order (defaults, then plug-ins) is what the STUB must satisfy. Plug-in intents are not in the default context, so the default-context list is exactly `DEFAULT_INTENTS`.

## STUBs created
- `STUB(intents-registry)`: `lcms-core/src/intents/registry.rs::supported_intents`. Resolved by the intents-registry unit. When it lands, un-ignore `print_supported_intents_matches_default_table` (lcms-core) and `rust_supported_intents_match_c` (lcms-diff).

## STUBs resolved
- None. No `STUB(test-registry-fixtures)` markers existed in the tree.

## Open issues
- The fixture set is the 10 real files in `testbed/`. The temp profiles that `CreateTestProfiles` writes (`lcms2cmyk.icc`, `sRGBlcms2.icc`, and so on) are not fixtures. Their Rust forms belong to the test units that build them in memory.
- `CheckAllocContext` and `CheckMutexPlugin` remain rows with no Rust body yet. Their owners are the test-plugin-* units (PLAN 6.4).
- The registry gives no owner unit per row. The owning unit is set when each check is ported.

## Review
Verdict: pass. Table compared against the Check() calls of main(): same names and order (167 rows; CheckCMYKRelCol is commented out in C; the C typo Chack_sRGB_Float is preserved). PrintSupportedIntents layout matches. No arithmetic, no unsafe, no DIVERGENCE. Tests re-run: lcms-core registry 12 pass / 1 ignored (STUB intents-registry); lcms-diff testbed_registry 5 pass / 1 ignored. Minor: the stub's `ctx` param is unused (warning only). No changes made.
