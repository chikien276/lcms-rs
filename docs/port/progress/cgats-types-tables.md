# cgats-types-tables

Files:
- `lcms-rs/lcms-core/src/cgats/types.rs` (STUB replaced; was a one-line marker)
- `lcms-rs/lcms-diff/tests/cgats_types.rs` (new, differential tests)
- `lcms-rs/lcms-diff/c/shim_cgats.c` (appended 3 exports: `ref_cgats_table_len`, `ref_cgats_table_entry`, `ref_BinSrchKey`; the existing content is unchanged)

Ported (C names):
- Types: `SYMBOL` -> `Symbol` (repr i32, C values), `WRITEMODE` -> `WriteMode`, `KEYVALUE` -> `KeyVal`, `TABLE` -> `Table`, `KEYWORD` -> `Keyword`, `PROPERTY` -> `Property`, `FILECTX` -> `FileCtx`, `cmsIT8` -> `It8` (+ `Default` = the raw `cmsIT8Alloc` field state), `InputSource`/`ByteStream` (new trait replacing `FILE*`).
- Tables: `TabKeysIT8` -> `TAB_KEYS_IT8` (8), `TabKeysCUBE` -> `TAB_KEYS_CUBE` (9, unsorted, C order kept), `PredefinedProperties` -> `PREDEFINED_PROPERTIES` (26), `PredefinedSampleID` -> `PREDEFINED_SAMPLE_ID` (41). Generated from `src/cmscgats.c` by a script and checked by the differential test, so no hand transcription.
- `BinSrchKey` -> `bin_srch_key(id: &[u8], tab: &[Keyword]) -> Symbol` (1-based bounds, same probe order, `error::strcasecmp`).
- Constants: `MAXID`, `MAXSTR`, `MAXTABLES`, `MAXINCLUDE`, `DEFAULT_DBL_FORMAT`.
- Helper (new): `keyword_table(is_cube)` replaces the `IsCUBE ? NUMKEYS_CUBE/TabKeysCUBE : ...` idiom.

Tests:
- Unit (`cargo test -p lcms-core cgats::types`): 9 tests, all pass. Covers table sizes, C enum values, IT8 sortedness, CUBE unsortedness, bsearch hits and misses, the NUL cut, and `It8::default` state.
- Differential (`cargo test -p lcms-diff --test cgats_types`): 6 tests, all pass.
  - `tables_match_c`: names, lengths and symbol/write-mode values of all four tables.
  - `keyword_tables_are_searched_identically_to_c_on_their_keywords`: each keyword, lower, upper, with a prefix/suffix added or removed.
  - `cube_bsearch_misses_input_range_keywords_in_c_too`: C never finds `LUT_1D_INPUT_RANGE` or `LUT_3D_INPUT_RANGE`, and Rust does not either.
  - `keyword_single_byte_edits_exhaustive`: every substitution, insertion and deletion at every position of every keyword of both tables, with all bytes 1..=255.
  - `edge_identifiers`, and `random_identifiers_match_c` (proptest, 20k cases).
  - Result: 0 mismatches.
- `cargo test -p lcms-diff --test cgats_numeric` still passes after the shim append (6/6).
- `cargo build --workspace`: no errors. The only warnings are in `lcms-wasm` and the workspace manifest, not in this unit.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `rustfmt --check` on the two new Rust files: clean.
- No `#[ignore = "STUB(cgats-types-tables)"]` tests existed, so none were un-ignored.

FIDELITY: none. The unit has no floating-point arithmetic.

DIVERGENCE: none introduced. `port/DIVERGENCES.md` is unchanged.

Design notes (not divergences; behaviour is identical):
- Strings are `Vec<u8>`, not `String`, because C strings are bytes and the truncation rules (for example the 1023-byte SheetType) count bytes.
- `KEYVALUE`'s `Next` and `NextSubkey` links are replaced by the order of a `Vec<KeyVal>`. Subkey chains are the entries with the same keyword in insertion order (cmscgats-a section 4.9). The keylist unit (cgats-keylist) must reproduce `LastPtr` behaviour on top of this.
- `Tab[MAXTABLES]` is `Vec<Table>`. `tables.len()` is `TablesCount`. The `MAXTABLES - 1` limit is enforced by `AllocTable` in cgats-container-api.
- `FILE*` input is `InputSource::{Memory, Stream(Box<dyn ByteStream>)}`. The memory variant stops at a 0 byte, as C's `*Source` does. The include resolver and `IncludeResolver` trait belong to cgats-lexer.
- `It8::default()` only sets the state that `cmsIT8Alloc` sets before it adds the predefined tables. `AllocTable` is not called as a separate step, because `tables` already holds one default `Table`. The predefined properties, the sample IDs and the `CGATS.17` sheet type are added by cgats-container-api.
- `DoubleFormatter` is a `Vec<u8>` initialised to `%.10g`.

STUBs: none created. The `STUB(cgats-types-tables)` marker in `types.rs` is resolved. No other unit's `STUB` markers were touched.

Open issues / notes for downstream units:
- `bin_srch_key` takes the table as an argument. The lexer should call `bin_srch_key(&it8.id, keyword_table(it8.is_cube))`.
- `AGENTS.md` does not exist in the repository, though the global CLAUDE.md asks for it to be read first. `port/PLAN.md` records the same gap.
- The scratchpad directory had a stray compiled file named `gen` (not a project file). I removed it with `rm -f` so a scratch directory could take its name. Nothing in the repository was affected.

## Review
Reviewed types.rs against src/cmscgats.c: enum values, 4 tables (differentially checked), BinSrchKey (1-based, same probe order, strcasecmp), constants. No STUB markers remain. Re-ran diff tests (6/6) and core unit tests; wasm32 build OK. No problems found, no changes made. Note: `It8::default` has empty `id`/`str_buf` and `ch=' '`; container-api must confirm this matches cmsIT8Alloc.
