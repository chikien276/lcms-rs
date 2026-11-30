# cgats-format-fix

Files touched: lcms-rs/lcms-core/src/cgats/api.rs (`format_double`), lcms-rs/lcms-core/src/cgats/lexer.rs (`get_val`), lcms-rs/lcms-diff/tests/cgats_format.rs (new), port/DIVERGENCES.md (appended).

Problem: lexer `get_val` and api `format_double` used `DblFormat::parse(..).unwrap_or(%.10g)`, so a no-conversion formatter printed a number instead of the literal text. `data.rs` (`set_data*_dbl`) already handled this via `format_with_formatter`. Both now use that function.

Test: cgats_format.rs, 20 formatters x 10 values vs C (cmsIT8DefineDblFormat, SetPropertyDbl + GetProperty, SetDataRowColDbl, SaveToMem count and bytes). It failed before the fix (`abc` gave `0`) and passes now. Existing cgats_api/lexer/dataset/writer/parser diff tests and lcms-core cgats unit tests (75) pass. wasm32 no_std build ok.

Audit: `%%` (prefix/suffix, literal-only), width/precision/flags (`%+08.3e`, `%-10.4gZ`, `% .4f`, `%#.3g`), `%E/%G/%F` all match C. Lexer's 127-byte buffer for the number-followed-by-identifier case: not reachable with a user formatter (formatter is only settable after alloc), so get_val uses the default there; no extra test. Writef only joins `%s`/`%d` parts, no user formats.

Divergences: only UB-in-C formatters (non-float conversion, multiple conversions, stray `%`) fall back to `%.10g`; recorded in DIVERGENCES.md.
Open issues: none. Note: `cargo test -p lcms-diff cgats` filters test names, not files; run with `--test cgats_*` per file.
