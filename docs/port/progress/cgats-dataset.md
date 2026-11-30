# cgats-dataset

## Files
- `lcms-rs/lcms-core/src/cgats/data.rs` (was a STUB module): dataset layer, plus unit tests (13).
- `lcms-rs/lcms-diff/tests/cgats_dataset.rs` (new): differential tests against the C library.
- `lcms-rs/lcms-diff/c/shim_cgats.c`: appended `ref_satob` (static `satob`), `ref_enum_df`, `ref_enum_props`, `ref_enum_multi` (flat list copies), and `ref_ds_info` (table state).
- `port/DIVERGENCES.md`: appended section `cgats-dataset`.
- `lcms-core/src/cgats/mod.rs` and `types.rs` are unchanged (the `data` module was already declared).

## Functions ported (C names -> Rust)
- `satob` -> `data::satob(Option<&[u8]>) -> Vec<u8>` (binary text of `atoi(v)` as u32; `None` and 0 give `"0"`).
- `SetDataFormat` and `cmsIT8SetDataFormat` -> `It8::set_data_format(n, Option<&[u8]>) -> bool` (one function; see the negative-column divergence).
- `AllocateDataSet` -> `It8::allocate_data_set() -> bool` (limits: `n_samples`/`n_patches` in 0..=0x7ffe, product <= 200000).
- `GetData` -> `It8::get_data_row_col(row, col) -> Option<&[u8]>`. `cmsIT8GetDataRowCol` is the same method.
- `SetData` -> `It8::set_data_row_col(row, col, Option<&[u8]>) -> bool`. `cmsIT8SetDataRowCol` is the same method. A `None` value gives `false` and stores nothing.
- `LocatePatch` -> `It8::locate_patch`. `cmsIT8GetPatchByName` -> `get_patch_by_name`.
- `LocateEmptyPatch` -> `It8::locate_empty_patch`.
- `LocateSample` -> `It8::locate_sample`. `cmsIT8FindDataFormat` -> `find_data_format`.
- `cmsIT8GetDataRowColDbl` -> `get_data_row_col_dbl`.
- `cmsIT8SetDataRowColDbl` -> `set_data_row_col_dbl` (formats into 254 bytes).
- `cmsIT8GetData` -> `It8::get_data(patch, sample)`.
- `cmsIT8GetDataDbl` -> `get_data_dbl`.
- `cmsIT8SetData` -> `It8::set_data(patch, sample, Option<&[u8]>)`. On a table with no grid it calls `cook_pointers` (stub, see below).
- `cmsIT8SetDataDbl` -> `set_data_dbl`.
- `cmsIT8GetPatchName` -> `get_patch_name` (NULL buffer) and `get_patch_name_max` (the copy variant, cut to `MAXSTR - 1`).
- `cmsIT8TableCount` -> `table_count()`.
- `cmsIT8SetTableByLabel` -> `set_table_by_label(set, Option<field>, Option<expected>)`. The `sscanf("%255s %u %255s")` behaviour is in `scan_label`, `scan_word` and `scan_uint`.
- `cmsIT8SetIndexColumn` -> `set_index_column`.
- `cmsIT8DefineDblFormat` -> `define_dbl_format(Option<&[u8]>)` (stops at NUL, cut to 127 bytes).
- `cmsIT8EnumDataFormat` -> `enum_data_format() -> (i32, Option<&[Option<Vec<u8>>]>)`.
- `cmsIT8EnumProperties` -> `enum_properties() -> Vec<&[u8]>`.
- `cmsIT8EnumPropertyMulti` -> `enum_property_multi(prop) -> Vec<Option<&[u8]>>`. Replicates the C bug D14: every entry is the first node's subkey.
- Helper: `format_with_formatter(fmt, v, n)` is the `snprintf(buf, n, DoubleFormatter, v)` call. It uses `cfmt::DblFormat` for one conversion, prints the literal text for a formatter with none, and falls back to `%.10g` otherwise.
- Not in this unit: `cmsIT8GetPropertyMulti` (cgats-container-api), `CookPointers` (cgats-parser), the writer and the parser.

## Tests
- Unit (`cargo test --release -p lcms-core cgats`): 55 pass. 13 are in `cgats::data`: satob values, the sscanf emulation, the formatter paths, `DefineDblFormat` truncation, cell bounds and NUL cut, grid sizes and limits, formats and NULL, name lookups, enumerations, table selection, index column and doubles.
- Differential (`cargo test --release -p lcms-diff --test cgats_dataset`): 5 pass, 1 ignored, about 1 s.
  - `random_dataset_sequences_match_c`: 2000 random sequences of up to 40 ops (table creation, format labels, cells by row/col, doubles, cells by name, index column, `DefineDblFormat`, properties, enumerations). After every op: the return value, the SynError text, `sy`, the table state, every cell of a 7x8 window, the labels, and the property keys all match C.
  - `scan_label_matches_c`: 20000 random LABEL strings, over the characters that matter to sscanf, with four `expected` cases. Compares the return value and the table selection.
  - `satob_matches_c`: 20000 cases: NULL, decimal `i64`, `i32` with padding, and text.
  - `double_cells_match_c`: 20000 cases: 13 formatters, edge doubles (signed zero, subnormal-scale, 1e21, NaN, inf), and the parse back.
  - `long_and_literal_formatters_match_c`: a formatter over 127 bytes (cut), a formatter with no conversion, `%%%%`, and the default.
  - `set_by_name_on_fresh_table_matches_c`: `#[ignore = "STUB(cgats-parser)"]`. It needs CookPointers.
- Mutation check: a deliberately wrong `enum_property_multi` count is caught by the sequence test at op 2, and the change was reverted.
- `cargo test --release -p lcms-diff --test cgats_api --test cgats_lexer --test cgats_keylist --test cgats_numeric --test cgats_strings --test cgats_types --test cgats_dataset`: all green.
- `cargo build --workspace`: OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK. rustfmt applied to both new files.

## FIDELITY / DIVERGENCE
- Bit-exact throughout, including every formatted cell and every `ParseFloatNumber` result (compared as bits).
- The C NaN text is libc-dependent. glibc prints `+nan` for `%+f` and `-nan` for a signed NaN. The macOS reference prints `nan`. The tests compare NaN text with signs and padding removed. This is test-only, and only for text that contains `nan`. Also in the report of cgats-container-api.
- DIVERGENCE(cgats-dataset) 1: `set_data_format` with a negative column. C asserts (abort). Rust returns `false` with a SynError. The differential ops use `n >= 0` only, because the C assert would abort the test process.
- DIVERGENCE(cgats-dataset) 2: `get_data_row_col` past the allocated grid, when `NUMBER_OF_FIELDS` was added after the grid. C reads past the array. Rust returns `None`. The sequences avoid this state (the two properties are set first), because the C read would be undefined.
- DIVERGENCE(cgats-dataset) 3: `set_data_row_col` past the allocated grid. C writes past the array. Rust returns a SynError and `false`.
- The formatter fallback to `%.10g` for a malformed conversion is reused from DIVERGENCE(cgats-lexer). Formatters with no conversion print their literal text, which is what C does.

## STUBs
- Created: `STUB(cgats-parser)` in `data.rs`: `It8::cook_pointers`, which is `todo!`. PLAN 4.6 says the stub goes in the owner's module (`parse.rs`). I put it in `data.rs` to avoid editing the parser unit's file, which that unit rewrites. The cgats-parser unit should move `CookPointers` to `parse.rs` and remove this stub. `cmsIT8SetData` on a table with no grid reaches it.
- Resolved: the `STUB(cgats-dataset)` module marker in `data.rs`. No `#[ignore = "STUB(cgats-dataset)"]` tests existed.
- Ignored: `set_by_name_on_fresh_table_matches_c` (`STUB(cgats-parser)`).

## Open issues
- Inconsistent formatter handling in two units. `get_val` (cgats-lexer) and `It8::format_double` (cgats-container-api) fall back to `%.10g` for a formatter with no conversion, where C prints the literal text. `format_with_formatter` in data.rs is the C-correct version. Those two units should use the same rule (they were not changed here).
- Once `cook_pointers` lands, unignore `set_by_name_on_fresh_table_matches_c`, and consider a by-name sequence test that includes the first-use path.
- `It8::get_table` (lexer) logs an out-of-sequence error. `set_index_column` and `set_data_format` use it, which matches the C `GetTable` call. `set_index_column` indexes `tables[t]` directly in C. Here it uses the checked index, which is the same value because `n_table` is always valid.

## Review
- Reviewed data.rs line by line against cmscgats.c (satob, AllocateDataSet, SetDataFormat, GetData/SetData, Locate*, enum functions incl. D14, SetTableByLabel/sscanf, SetIndexColumn, DefineDblFormat, Dbl accessors). No behavioural discrepancies found; all functions carry `/// C:` docs, DIVERGENCEs are recorded.
- Minor note (not changed): `table_ro` does not emit the C `GetTable` out-of-sequence SynError for `&self` paths; unreachable since `n_table` is always valid.
- Ran lcms-core cgats unit tests, lcms-diff cgats_dataset (5 pass, 1 ignored for STUB(cgats-parser)), wasm32 no_std build: all green.
- Verdict: pass.
