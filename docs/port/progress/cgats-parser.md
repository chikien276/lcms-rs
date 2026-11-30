# cgats-parser

## Files
- `lcms-rs/lcms-core/src/cgats/parse.rs` (was a STUB): the parser, plus 4 unit tests.
- `lcms-rs/lcms-core/src/cgats/data.rs`: removed the `cook_pointers` stub (moved to parse.rs).
- `lcms-rs/lcms-diff/c/shim_cgats.c`: appended `ref_IsMyBlock`, `ref_parse_dump`, `ref_parse_free`.
- `lcms-rs/lcms-diff/tests/cgats_parser.rs` (new), `tests/cgats_dataset.rs` (un-ignored `set_by_name_on_fresh_table_matches_c`).
- `port/DIVERGENCES.md`: appended `cgats-parser`.

## Functions ported (C -> Rust)
`DataFormatSection` -> `It8::data_format_section`, `DataSection` -> `data_section`, `HeaderSection` -> `header_section` (WRITE_PAIR splitting by index arithmetic, `strict-cgats` feature honoured), `ReadType` -> `read_type`, `ParseIT8` -> `pub parse_it8(nosheet)`, `CookPointers` -> `pub(crate) cook_pointers`, `IsMyBlock` -> `pub fn is_my_block(&[u8]) -> i32`, `cmsIT8LoadFromMem` -> `It8::load_from_mem(ctx, &[u8]) -> Result<It8>` and `load_from_mem_with(ctx, data, Option<Box<dyn IncludeResolver>>)`. `IsMyFile` is file I/O (lcms-std, std-file-io); it only needs `is_my_block`.
Sticky-error behaviour of C is kept (`DataFormatSection` count mismatch continues; `CookPointers` returns early without restoring `n_table`).

## Tests
- Unit: 4 (`cargo test --release -p lcms-core cgats::parse`), all pass.
- Differential (`cargo test --release -p lcms-diff --test cgats_parser`): 6 pass, about 1.5 s. The C shim dumps the whole loaded handle (tables, sheet types, headers, valid keyword and sample-ID lists, data format, cells, SampleID, sy). Tests: hand corpus (WRITE_PAIR edge cases, count mismatches, LABEL/`$` cooking, multi-table sheet types, CR and CRLF, MAXID/MAXSTR boundaries), 6000 mutated corpus files, 20000 random token streams, `IsMyBlock` exhaustive over an 8-letter alphabet up to length 7 (padded and unpadded) and 20000 random buffers, embedded NUL. On failure the SynError text is compared too.
- `cgats_dataset::set_by_name_on_fresh_table_matches_c` is un-ignored and passes. All other cgats diff tests still pass.
- `cargo build --workspace` OK; wasm32 no_std build OK.

## FIDELITY / DIVERGENCE
Bit-exact. See DIVERGENCES.md (ReadType clamp, `Result` return, duplicate key text).

## STUBs
Resolved: `STUB(cgats-parser)` (parse.rs marker, `It8::cook_pointers`). Created: none.

## Open issues
- `IsMyFile` and `cmsIT8LoadFromFile` are left to std-file-io. They can call `is_my_block` on the first 132 bytes and `parse_it8` with a `ByteStream` source.
- Include files: `load_from_mem_with` takes a resolver, so `$INCLUDE` works only with one.

## Review
Line-by-line comparison of DataFormatSection, DataSection, HeaderSection (WRITE_PAIR splitting, strict-cgats), ReadType, ParseIT8, CookPointers, IsMyBlock and cmsIT8LoadFromMem against src/cmscgats.c found no deviations beyond the recorded DIVERGENCES. No STUB(cgats-parser) markers remain. Re-ran: lcms-core cgats unit tests (75 ok), lcms-diff cgats_parser and cgats_dataset (6 + 6 ok, release), workspace build and wasm32 no_std build OK. No changes made. Verdict: pass.
