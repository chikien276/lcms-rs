# core-error-log report

## Files touched
- `lcms-rs/lcms-core/src/error.rs`: added the log and signature functions (the existing `ErrorCode`, `Error`, `LogSink`, `cms_err!` are unchanged).
- `lcms-rs/lcms-core/src/alloc_util.rs`: added the allocation-cap helpers `check_alloc_size`, `try_calloc`, `try_dup` (existing `try_vec` and `MAX_MEMORY_FOR_ALLOC` unchanged).
- `lcms-rs/lcms-diff/tests/core_error.rs` (new): differential tests against the C build.
- `port/progress/core-error-log.md` (this file).
- Not touched: the C sources, `context.rs`, `ffi.rs`, `build.rs`.

## C functions ported
| C | Rust | Notes |
|---|---|---|
| `cmsGetEncodedCMMversion` | `error::get_encoded_cmm_version()` | returns `sig::LCMS_VERSION` (2200) |
| `cmsstrcasecmp` | `error::strcasecmp(&[u8], &[u8]) -> i32` | slice is read as NUL-terminated (reads past end count as 0); ASCII-only case mapping (C locale) |
| `_cmsTagSignature2String` | `error::tag_signature_to_string(TagSig) -> [u8; 5]` | big-endian bytes plus NUL, endian-independent |
| `MAX_MEMORY_FOR_ALLOC` plus malloc/calloc/dup policy | `alloc_util::MAX_MEMORY_FOR_ALLOC` (existing), `check_alloc_size`, `try_calloc`, `try_dup` | see the policy notes below |
| `cmsSetLogErrorHandlerTHR` | `error::set_log_handler(&mut Context, Option<Arc<dyn LogSink>>)` | delegates to `Context::set_log_sink`; `None` is the default no-op logger |
| `cmsSetLogErrorHandler` (global) | not ported | the context is always explicit (PLAN 3.2) |
| `cmsSignalError` | `error::signal_error(&Context, ErrorCode, &str) -> Error` | truncates, calls `Context::warn` (the optional sink), and returns the `Error` |
| `DefaultLogErrorHandlerFunction` | no code | the default state is `log: None` in `ContextInner` |
| `_cmsAllocLogErrorChunk` | no code | the logger is copied by `ContextInner::clone` (owned by core-context) |

Also added: `MAX_ERROR_MESSAGE_LEN` (1024) and `MAX_LOGGED_MESSAGE_BYTES` (1022) and `truncate_message(&str) -> &str`.

## Tests added and results
- Unit (`cargo test -p lcms-core --lib -- error:: alloc_util`): 15 pass.
  - version is 2200
  - `strcasecmp` golden values, plus an exhaustive 256x256 single-byte check against the C-locale definition
  - tag signature golden values
  - truncation limits (5000 bytes becomes 1022) and the char-boundary case
  - `signal_error` logs through a sink, returns the `Error`, and `None` restores silence
  - the 512 MiB cap constant and the malloc/calloc/dup policy golden values
- Differential (`cargo test -p lcms-diff --test core_error`): 7 pass.
  - `cmsGetEncodedCMMversion` equals `get_encoded_cmm_version()`
  - `cmsstrcasecmp`: exhaustive single bytes (65,536 pairs), and proptest with 100,000 cases each for random bytes and case variants, both directions
  - `_cmsTagSignature2String`: proptest with 100,000 random u32, plus printable and edge values
  - `cmsSignalError` through a real C log handler: text lengths 0, 1, 1021, 1022, 1023, 1024, 5000, plus a `%d/%s` format. Rust truncation matches the C output byte for byte.
- `cargo test -p lcms-core` (whole crate): 115 pass, 0 fail, 3 ignored.
- `cargo clippy -p lcms-core --all-targets`: no warnings in my files. The `lcms-diff` test file is clippy-clean too.
- `rustfmt --check` passes on my three files.
- `cargo build -p lcms-core --no-default-features`: OK.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: NOT RUN. The target is not installed (only `aarch64-apple-darwin` is present). Per the instructions I did not install it. The new code uses only `alloc` and `core`.

## FIDELITY / DIVERGENCE notes
- **Truncation length: the spec is off by one.** `port/analysis/cmserr.md` says "truncate to 1023 bytes". The C source is `vsnprintf(Buffer, MAX_ERROR_MESSAGE_LEN-1, ...)` with `MAX_ERROR_MESSAGE_LEN` 1024. That writes at most 1022 characters plus the NUL. I replicate 1022, and the differential test confirms it against the C build.
- **FIDELITY (UTF-8 boundary):** for multi-byte text, the Rust cut moves back to a char boundary. C may split a character. This is byte-exact for ASCII and is marked in the code with `// FIDELITY:`.
- **Calloc policy:** the C overflow tests (`num >= UINT_MAX/size`, `Total < num`, and so on) are replaced by `u32::checked_mul` plus the cap. I checked by hand that every product that fits in u32 and is at most 512 MiB is accepted in both versions, and every other product is rejected in both. So the accept/reject decisions match. The C `_cmsCallocDefaultFn` is `static`, so there is no C entry point to diff against. Its policy is covered by golden values derived from the C code.
- **Dup policy:** `try_dup` rejects an empty source, because C's `_cmsMalloc(0)` returns NULL. Callers that accept an empty copy should use `to_vec()`. This is a caller-visible decision. No memory-safety divergence, so there is no `DIVERGENCE(Dn)` entry.
- **Logging plus return:** `signal_error` both logs (to the optional sink) and returns `Err`, as the spec suggests. Callers should not log the same error a second time.
- `cmsstrcasecmp` treats a Rust slice as NUL-terminated (the first `0` ends it, and reads past the end count as 0). This matches C for every input the tests cover.
- No DIVERGENCES.md entry is needed from this unit.

## Tooling note for the orchestrator
- An integration test in `lcms-diff/tests/` that does not reference the `lcms_diff` crate fails to link on macOS: the C archive `liblcms2ref.a` is not passed to the linker, and every `cms*` symbol is reported undefined. `smoke.rs` links only because it uses `lcms_diff`. The fix I used is `use lcms_diff as _;` at the top of the test file. Other new `lcms-diff` test files need the same line.
- The `extern` block in `core_error.rs` is local on purpose. Adding decls to `ffi.rs` belongs to the diff-harness unit.

## STUBs
None created. None replaced.

## Open issues
- The wasm32 no_std check was not run (target not installed).
- The truncation off-by-one in the spec should be corrected in `port/analysis/cmserr.md` (the owner of that file is not this unit).
- `try_vec` (existing, infra) does not reject zero-length requests, while `check_alloc_size` does. Callers should pick the right helper for C's zero-size semantics.

## Review
Verdict: pass. Compared error.rs and alloc_util.rs line by line with src/cmserr.c.
- strcasecmp loop is equivalent to the C one; the 1022-byte truncation matches vsnprintf(size 1023); the 512 MiB cap and the malloc/calloc/dup policies match (the C `num >= UINT_MAX/size` check is subsumed by checked_mul plus the cap).
- No unsafe, no floats, no_std clean (alloc and core only). Native build with --no-default-features OK; wasm32 target not installed, not run.
- Tests re-run: 15 lib unit tests and 7 lcms-diff core_error tests all pass.
- No changes were needed.
