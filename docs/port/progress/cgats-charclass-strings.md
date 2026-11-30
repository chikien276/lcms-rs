# cgats-charclass-strings

Files:
- `lcms-rs/lcms-core/src/cgats/strings.rs` (STUB replaced; the one-line marker is gone)
- `lcms-rs/lcms-diff/tests/cgats_strings.rs` (new, differential tests)
- `lcms-rs/lcms-diff/c/shim_cgats.c` (appended 9 exports: `ref_isseparator`, `ref_ismiddle`, `ref_isidchar`, `ref_isfirstidchar`, `ref_isabsolutepath`, `ref_NoMeta`, `ref_atoi`, `ref_satoi`, `ref_BuildAbsolutePath`; the existing content is unchanged)
- `port/DIVERGENCES.md` (appended section `cgats-charclass-strings`, 2 entries)

Ported (C names):
- `isseparator` -> `isseparator(c: i32)`, `ismiddle` -> `ismiddle`, `isidchar` -> `isidchar`, `isfirstidchar` -> `isfirstidchar`. ASCII only (C locale).
- `StringAlloc`, `StringClear`, `StringAppend`, `StringCat` -> not ported as functions. The arena `string` becomes `Vec<u8>` (`clear`, `push`, `extend_from_slice`), as the cgats-types-tables notes say.
- `StringPtr` -> `string_ptr(&[u8]) -> &[u8]` (bytes up to the first NUL).
- `isabsolutepath` -> `is_absolute_path(path, PathStyle)`. `PathStyle::Unix` is `/`. `PathStyle::Windows` is `\` plus the drive-letter form (`CMS_IS_WINDOWS_`). The Windows variant is Rust-only (see open issues).
- `BuildAbsolutePath` -> `build_absolute_path(rel, base, max_len, PathStyle) -> Option<Vec<u8>>`. Pure string work, no file access.
- `NoMeta` -> `no_meta(&str) -> &str`. Replaces a message containing `%` with the fixed text.
- `satoi` -> `satoi(Option<&[u8]>) -> i32` (`None` gives 0, clamp to +-0x7ffffff0).
- atoi emulation -> `atoi(&[u8]) -> i32`: `(int) strtol(s, NULL, 10)` on a 64-bit host (saturate at i64, then truncate to i32).
- `StringAppend` casts `(char) it8->ch` in C. In Rust the lexer pushes a `u8`, so the cast is the caller's job.

Tests:
- Unit (`cargo test -p lcms-core cgats::strings`): 9 tests, all pass. Covers the classes, `string_ptr`, `no_meta`, absolute paths (Unix and Windows), the join and its edge cases (no separator, empty base, MaxLen 0 and 1, over-long cut), glibc `atoi` examples (overflow, truncation, sign, whitespace), and `satoi` clamping.
- Differential (`cargo test -p lcms-diff --test cgats_strings`): 12 tests, all pass.
  - `char_classes_match_c_exhaustively`: isseparator and ismiddle over -1000..=1000; isidchar and isfirstidchar over -1..=255 (the C domain of `isalnum`).
  - `is_absolute_path_fixed_cases`, `p_is_absolute_path` (100k cases with random byte strings).
  - `no_meta_fixed_cases`, `p_no_meta`.
  - `satoi_fixed_cases` (incl. the 2^31 and 2^63 boundaries and the NULL pointer case), `p_atoi_satoi_numeric` (100k), `p_atoi_satoi_bytes` (100k).
  - `build_absolute_path_small_exhaustive`: every rel and base of length <= 3 over {'/', 'a'}, MaxLen 1..=8 (1800 calls).
  - `build_absolute_path_fixed_cases`, `p_build_absolute_path` (50k cases, long inputs, MaxLen around 256).
  - `build_absolute_path_max_zero_is_rust_only` (no C comparison, see DIVERGENCE 1).
  - Result: 0 mismatches.
- The C side is compiled with the normal host libc. The test padded all inputs to MaxLen + 1 and gave the buffer one extra byte, so C's one-byte strncpy overflow stays inside the test allocation.
- `cargo build --workspace`: OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `rustfmt --check` clean on both Rust files.
- No `#[ignore = "STUB(cgats-charclass-strings)"]` tests existed, so none were un-ignored.

FIDELITY:
- `atoi`/`satoi` overflow: C leaves `atoi` overflow undefined. The emulation follows glibc and macOS on a 64-bit host (saturate at i64, truncate to i32). The differential test checks it on the host it runs on. On a 32-bit-long libc (wasm32) the C result would differ. The Rust code gives the 64-bit result on every target (see open issues).

DIVERGENCE (entries in port/DIVERGENCES.md, code marked `// DIVERGENCE(cgats-charclass-strings)`):
1. `build_absolute_path` with `max_len == 0` returns `None`. C writes `buffer[-1]`.
2. A too-long relative result is cut to `max_len - 1` and is always terminated. C's `strncpy` writes one byte past the buffer and leaves no terminator. Results that fit are identical.

Design notes (not divergences):
- The path functions are pure string work, in lcms-core, so they run on wasm. The file open is left to lcms-std.
- `is_absolute_path` and `build_absolute_path` take `&[u8]`. C's `NULL` path is an empty slice (not absolute).

STUBs: none created. The `STUB(cgats-charclass-strings)` marker in `strings.rs` is resolved. No other unit's STUB markers were touched.

Open issues / notes for downstream units:
- The cgats-lexer unit must implement `isseparator`/`isidchar`/`isfirstidchar` calls on `it8->ch` (an `i32`, may be -1 for EOF) and push bytes with `Vec::push`.
- `PathStyle::Windows` is not differentially tested (C compiles the Windows branch only under `CMS_IS_WINDOWS_`, and the reference build is not Windows). Covered by Rust unit tests only.
- `build_absolute_path` returns the path without the file check. lcms-std's include resolver must open the file and map a `None` to the C message "File path too long".
- The 64-bit `atoi` behaviour is a choice (PLAN open question on `satoi`). A wasm32 build does not match the native C reference on overflowing numbers. Inputs in range match everywhere.

## Review
Reviewed strings.rs line by line against src/cmscgats.c (isseparator, ismiddle, isidchar, isfirstidchar, isabsolutepath, BuildAbsolutePath, NoMeta, satoi). All branches match; the buffer arithmetic of BuildAbsolutePath (room = MaxLen - len - 2) was re-derived and is correct. Both recorded divergences are justified and logged. no_std ok, no unsafe, no STUB markers left. Lib unit tests and the 12 differential tests pass. No changes needed. Verdict: pass.
