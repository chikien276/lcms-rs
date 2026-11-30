# cgats-container-api

## Files
- `lcms-rs/lcms-core/src/cgats/api.rs` (was STUB): `impl It8` with the container and property API, plus unit tests.
- `lcms-rs/lcms-core/src/cgats/mod.rs`: header comment only, the STUB marker is removed. Module declarations unchanged.
- `lcms-rs/lcms-diff/tests/cgats_api.rs` (new): differential tests.
- `lcms-rs/lcms-diff/c/shim_cgats.c`: appended `ref_api_*` exports (log capture, `AllocateDataFormat`, `GetDataFormat` in range, state readers).
- `port/DIVERGENCES.md`: appended section `cgats-container-api`.

## Functions ported (C names -> Rust)
- `cmsIT8Alloc` -> `It8::new(&Context)`. The predefined properties and sample IDs are added. Sheet type `CGATS.17`.
- `cmsIT8Free` -> no function. `Drop` frees the owned state.
- `AllocTable` -> `It8::alloc_table` (limit `MAXTABLES - 1`).
- `cmsIT8SetTable` -> `It8::set_table(u32) -> i32`.
- `cmsIT8GetSheetType` / `cmsIT8SetSheetType` -> `get_sheet_type` / `set_sheet_type` (truncation to 1023 bytes, cut at NUL).
- `cmsIT8SetComment` -> `set_comment`.
- `cmsIT8SetPropertyStr` / `Dbl` / `Hex` / `Uncooked` / `Multi` -> `set_property_str` / `set_property_dbl` / `set_property_hex` / `set_property_uncooked` / `set_property_multi`.
- `cmsIT8GetProperty` / `GetPropertyDbl` / `GetPropertyMulti` -> `get_property` / `get_property_dbl` / `get_property_multi`.
- `AllocateDataFormat` -> `It8::allocate_data_format`.
- `GetDataFormat` -> `It8::get_data_format(i32) -> Option<&[u8]>`.
- Helper: `satoi` is reused from `cgats::strings`. `add_header` wraps `AddToList` and turns the duplicate-key error into the C `SynError`.
- Not ported: `AllocChunk`, `AllocBigBlock`, `AllocString`, `StringAlloc` (arena, dropped per spec).

## Tests
- Unit (`cargo test --release -p lcms-core cgats`): 42 pass. 8 are in `cgats::api`: predefined lists, set_table sequence and errors, the 254-table limit, sheet type truncation and NUL cut, comments, property str and duplicate key, `%.10g` values, hex and uncooked modes, multi entries with the C null-subkey quirk, `AllocateDataFormat` bounds, NULL values.
- Differential (`cargo test --release -p lcms-diff --test cgats_api`): 5 pass, about 7 s.
  - `random_operation_sequences_match_c`: 30,000 random sequences of up to 40 ops. Compared after every op: return value, the SynError text (captured by the C log handler), `sy`, table count, sheet type, data-format state and `n_samples`, and every getter (`cmsIT8GetProperty`, `GetPropertyDbl`, `GetPropertyMulti`) over a key/subkey set.
  - `table_sequence_and_limit_match_c`: set_table 0..=260 and the boundary indices.
  - `nul_truncation_matches_c`: sheet type and property value with embedded NUL.
  - `number_of_fields_bounds_match_c`: 11 values including `0`, `32766`, `32767`, `4294967297` and `+5`.
  - `edge_doubles_match_c`: 18 edge values for `%.10g` (zeros, subnormals, extremes, infinities, NaN both signs).
- Ignored tests: none. There was no `#[ignore = "STUB(cgats-container-api)"]` in the tree.
- `cargo build --workspace`: OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- rustfmt: clean on both files. clippy on both files: clean after the fixes.

## FIDELITY / DIVERGENCE
- Bit-exact throughout. Each getter result and each stored `%.10g` string matches C.
- DIVERGENCE(cgats-container-api) 1: `get_data_format` returns `None` for an out-of-range `n`. C reads past the array. Marked in code and in DIVERGENCES.md.
- Fidelity note (DIVERGENCES.md item 2): the `&self` getters do not log the unreachable out-of-range `GetTable` error.
- Fidelity note (DIVERGENCES.md item 3): duplicate-key and NaN-sign text. The reference libc is macOS here, which prints `nan` where glibc prints `-nan`. The test compares those modulo the sign, and the parsed zero that follows it. This matches core-cfmt.
- Reused C-behaviour: the `%.10g` default and an invalid formatter falls back to `%.10g` (same as cgats-lexer `get_val`).

## STUBs
- Created: none.
- Resolved: `STUB(cgats-container-api)` in `cgats/api.rs` and the module header of `cgats/mod.rs`.

## Open issues
- The C reference is built on this darwin host. Its `%g` NaN text differs from glibc. The CI reference is x86-64 Linux, where `-nan` is expected. The test tolerates both.
- `It8::new` takes `&Context`. The NULL-context case of C maps to `Context::default()`, as the PLAN says.
- Part B (`cmsIT8SetDataFormat`, save and load) is not in this unit. It will call `allocate_data_format`, `get_data_format`, `alloc_table` and the `add_header` path through the public methods.

## Review
Reviewed api.rs line by line against cmscgats.c (cmsIT8Alloc/SetTable/AllocTable/sheet type/comment/properties/AllocateDataFormat/GetDataFormat). All branches match (including nSamples being set before the range check, NULL/empty value handling, MAXTABLES-1 limit, strncpy truncation). No STUB markers remain. DIVERGENCE recorded. Unit tests, 5 differential tests (release) and wasm32 no_std build re-run green. No changes needed. Verdict: pass.
