# cgats-writer

## Files
- `lcms-rs/lcms-core/src/cgats/write.rs`: the STUB module, replaced with the serializer. Unit tests (16).
- `lcms-rs/lcms-diff/tests/cgats_writer.rs` (new): differential tests against the public `cmsIT8SaveToMem` and `cmsIT8SaveToFile`. No C shim was needed, since both are exported from `src/cmscgats.c`.
- `port/DIVERGENCES.md`: appended section `cgats-writer`.
- This report.

## Functions ported (C names -> Rust)
- `WriteStr` -> `Sink::write_str` (the C SAVESTREAM is a `Sink` with `Count`, `Bounded { max }` and `Store` modes; `Used` wraps as in C).
- `Writef` -> `writef(sink, parts)`: joins the parts and keeps the first 4094 bytes (`truncate_snprintf(.., 4095)`).
- `WriteHeader` -> `It8::write_header` (sheet type, comment blocks, the five write modes, the `ValidKeywords` side effect).
- `WriteDataFormat` -> `It8::write_data_format`.
- `WriteData` -> `It8::write_data`.
- `cmsIT8SaveToMem` -> `It8::save_to_mem(mem: Option<&mut [u8]>, bytes_needed: u32) -> u32`. `None` is the count pass. Returns `BytesNeeded`.
- `cmsIT8SaveToFile` (byte part) -> `It8::save_to_vec_partial() -> (Vec<u8>, bool)` and `It8::save_to_vec() -> Result<Vec<u8>>`. Writing the file is lcms-std's job (std-file-io).

## Tests
- Unit (`cargo test --release -p lcms-core --lib cgats::write`): 16 pass. Hand-computed layouts for an empty table, a full table, NULL labels and cells, comment splitting, all write modes, the clamp of hex values, `satob` of -1, the 4094-byte cut for `UNCOOKED` and `STRINGIFY`, the bounded sink dropping crossing writes, the two-pass protocol, a one-byte buffer, a short buffer, an empty buffer, and a partial file.
- Differential (`cargo test --release -p lcms-diff --test cgats_writer`): 2 pass.
  - `random_saves_match_c`: 1500 random sequences of up to 30 public setter calls (tables, sheet types, comments, strings, uncooked, hex, doubles, pairs, formatters, labels, cells, double cells). Values include spaces, tabs, quotes, newlines, empty strings, and strings of 4080 to 4120 and 5000 bytes. After each call the return values match. Then the count pass, buffers of sizes 1, n-1, n, n+1 and n+7, the empty buffer, and the file bytes with the save result are compared with C. A run with `PROPTEST_CASES=30000` also passes.
  - `fixed_cases_match_c`: 5 fixed sequences (comment layout, hex clamp, the 4094 cut, a NULL cell and label, pairs with NULL subkey, a table without DATA).
- Build: `cargo build --workspace` OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features` OK. The other cgats suites (lcms-core `cgats` 75 unit tests, lcms-diff `cgats_dataset`, `cgats_api`, `cgats_keylist`) still pass.
- No `#[ignore = "STUB(cgats-writer)"]` tests existed, so none were un-ignored.

## FIDELITY / DIVERGENCE
- Bit-exact with C in every differential case (bytes, `BytesNeeded`, buffer contents, file bytes, return values).
- DIVERGENCE(cgats-writer) 1: a comment key whose value is NULL. C crashes. Rust writes an empty comment.
- DIVERGENCE(cgats-writer) 2: `save_to_mem` with a buffer shorter than the declared size. C writes past the buffer. Rust caps the write at the buffer, keeps the full returned size, and writes no NUL into an empty buffer.
- FIDELITY: a `WRITE_PAIR` with a NULL subkey prints `(null)`, as the libc `%s` in the reference build does. Kept, not a divergence.
- Not ported: `CMS_STRICT_CGATS` (`KEYWORD "name"` lines). The reference build does not define it.
- `save_to_vec` returns `Err` where C returns `FALSE`. Neither side logs.

## STUBs
- Created: none.
- Resolved: `STUB(cgats-writer)` in `write.rs`.

## Open issues
- For cgats-std-file-io: `cmsIT8SaveToFile` should call `save_to_vec_partial()`, write the bytes to the file (including the partial bytes when the result is `false`), and return the flag. That reproduces C's partial file.
- For cgats-container-api and cgats-lexer (not changed here): `It8::format_double` and `get_val` fall back to `%.10g` for a formatter with no conversion, where C prints the literal text. `cgats-dataset`'s `format_with_formatter` does the C thing. The writer test leaves out the formatter `abc` for this reason. The same gap is in `port/progress/cgats-dataset.md`.
- WRITE_BINARY is reachable only through the parser (the public API never sets it). The writer unit test covers it through `add_to_list`. The cgats-parser round-trip test should cover it through a real file.

## Review
Reviewed write.rs line by line against cmscgats.c (WriteStr, Writef, WriteHeader, WriteDataFormat, WriteData, cmsIT8SaveToMem, cmsIT8SaveToFile byte part). All branches match, including the 4094-byte cut, wrapped Used, Max/overflow drop rule, NULL labels/cells, the hex cast, and the SaveToFile early-exit checks. Divergences are recorded and tagged. no_std OK (wasm32 build passes), no unsafe, no STUB(cgats-writer) left. Re-ran: 16 unit tests and 2 diff tests pass in release. No changes needed.
