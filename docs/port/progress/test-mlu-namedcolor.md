# test-mlu-namedcolor report

Unit: `test-mlu-namedcolor` (wave 9, module `lcms-core/tests`). Source: `testbed/testcms2.c` lines 3594-3907.
Spec: `port/analysis/testcms2-b.md` (T2 mlu_namedcolor_tests). Depends on test-harness, io0-tag-rw, mlu-get.

## Files
- `lcms-rs/lcms-core/tests/mlu_namedcolor.rs` (new): Rust testbed port, 4 `#[test]`s using `common::check`.
- `lcms-rs/lcms-diff/tests/testbed_mlu_namedcolor.rs` (new): differential tests against the C library, 6 `#[test]`s.
- `port/progress/test-mlu-namedcolor.md`: this report.
- No library source touched. No STUB markers existed for this unit, so none were replaced or un-ignored.

## C functions covered
| C | Rust test | Differential |
|---|---|---|
| CheckMLU | `check_mlu` | `mlu_4096_profile_bytes_match_c` |
| CheckMLU_UTF8 | `check_mlu_utf8` | `check_mlu_utf8_testbed_string_matches_c`, `wide_utf8_matches_c` (512 proptest cases) |
| CheckNamedColorList | `check_named_color_list` | `named_color_list_profile_bytes_match_c`, `rust_named_color_profile_reads_back_in_c` |
| CreateNamedColorProfile | `create_named_color_profile` | `create_named_color_profile_bytes_match_c` |

## Port notes
- File-based steps (`mlucheck.icc`, `namedcol.icc`, `named.icc`) are replaced by in-memory profiles: `Profile::save_to_vec` then `Profile::open_mem`. Profile creation date is normalised (header bytes 24..36) in the byte comparisons, as in io0-save.
- C always returns 1 from CreateNamedColorProfile. The Rust port asserts the profile's contents (device class, spaces, intent, description, copyright, white point, named colors) instead.
- The white point round trip is checked with `FIXED_PRECISION_15_16` (XYZ tags are s15Fixed16), not exact equality.
- Language codes use two bytes `[i % 255, i / 255]`, which matches C `strTo16` (the third byte is ignored).

## Tests and results
- `cargo test --release -p lcms-core --test mlu_namedcolor`: 4 passed.
- `cargo test --release -p lcms-diff --test testbed_mlu_namedcolor`: 6 passed.
  - Byte-identical saved profiles (creation date normalised) for the 4096-locale MLU, the 4096-entry NamedColor2 list and the full named-color profile.
  - C reads the Rust-saved bytes: MLU strings for all 4096 locales, named-color count, index of "#123", and per-entry pcs, colorant and name.
  - Rust reads the C-saved bytes: MLU strings, named-color list and prefix/suffix.
  - Wide to UTF-8: C and Rust return the same length and the same 256-byte buffer.
- `cargo build --workspace`: pass.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: pass.
- `cargo clippy` on both test targets: no warnings in the new files.
- rustfmt applied to both files.

## FIDELITY / DIVERGENCE notes
- No DIVERGENCE introduced. No entries added to `port/DIVERGENCES.md`.
- No FIDELITY tolerances. The only tolerance is the C `IsGoodFixed15_16` check on the D50 white point round trip through s15Fixed16.

## STUBs
- Created: none.
- Resolved: none (none existed for this unit).

## Open issues
- The `testbed/*.icc` file-based variants are not part of this unit. The file-name error cases belong to lcms-std.
- Only lcms-core and lcms-diff were run. The wasm32 test target (`wasm-bindgen-test`) was not run.

## Review
- Reviewed all four ports line by line against testbed/testcms2.c 3594-3907; branches and checks faithful (in-memory profiles replace files). No STUB markers. Both test targets re-run in release: 4 + 6 pass. No changes needed. Verdict: pass.
