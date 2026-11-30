# mlu-store

## Files
- lcms-rs/lcms-core/src/named/mlu.rs (replaced the STUB header; impl block on `named::Mlu`, unit tests)
- lcms-rs/lcms-diff/tests/mlu_store.rs (new; differential tests against the C `cmsMLU*` API)

## C functions ported
| C | Rust |
|---|---|
| cmsMLUalloc | `Mlu::alloc(n_items)` (0 means 2, capacity hint only) |
| SearchMLUEntry | `Mlu::search_entry` (pub(crate)) |
| AddMLUBlock | `Mlu::add_block(block: &[WChar], lang: u16, country: u16) -> bool` (pub(crate)) |
| cmsMLUsetASCII | `Mlu::set_ascii(lang, country, s) -> bool` |
| cmsMLUsetUTF8 | `Mlu::set_utf8(lang, country, s) -> bool` |
| cmsMLUsetWide | `Mlu::set_wide(lang, country, s: &[WChar]) -> bool` |
| cmsMLUdup | `Mlu::dup(&self) -> Option<Mlu>` |
| cmsMLUfree | `Mlu::free(self)` (storage released by Drop) |
| cmsMLUtranslationsCount | `Mlu::translations_count() -> u32` |
| cmsMLUtranslationsCodes | `Mlu::translations_codes(idx) -> Option<([u8;3],[u8;3])>` |
| GrowMLUpool, GrowMLUtable | dropped (Vec growth; overflow checks have no observable effect) |

Signature notes: language and country are `&[u8]` and go through `codec::str_to_16_slice`, so `b"en"` is the code, and an empty slice is 0. The string arguments are `&[u8]`, read up to the first NUL like `strlen`. Callers with a `&str` pass `.as_bytes()`.

## FIDELITY / DIVERGENCE notes
- Zero-length block on an empty pool (`add_block`): returns false, because C's `MemPool` is NULL and `AddMLUBlock` fails on `Ptr == NULL`. Pool state is tracked by `pool.is_empty()`, which is equivalent to C's `MemPool == NULL`.
- `set_utf8` on input that decodes to zero chars (e.g. `F7 BF BF BF`) returns **false**. C allocates the decoded block with `_cmsCalloc(0, 4)`, which returns NULL (`cmsplugin`/`cmserr.c` `_cmsCallocDefaultFn` returns NULL when total is 0), so `cmsMLUsetUTF8` returns FALSE. This corrects the mlu-codec note, which assumed the entry is accepted. The differential test confirms this against the C build.
- `set_ascii` sign-extends bytes (`b as i8 as WChar`), as the C `(wchar_t)(char)` cast does.
- `set_wide` on an empty string stores one NUL wchar. Without a terminator it uses the whole slice (DIVERGENCE(D10), already in `codec::wcslen`).
- `add_block` returns false if a pool offset or length would exceed `u32::MAX` bytes. C would wrap. This is unreachable in practice and is not listed in DIVERGENCES.md.
- `dup` returns None when the pool is empty (C quirk 4.4). Otherwise it is a verbatim clone of entries and pool.

## Tests
- Unit tests (`cargo test -p lcms-core named::mlu`): 14 pass. They cover entry layout (off/len in bytes), codes, ASCII sign extension and NUL truncation, duplicate rejection, UTF-8 decoding, the zero-decode and zero-length rules, wide NUL handling, `str_to_16` codes, dup NULL and verbatim copy, and pool growth (100 entries of 300 chars).
- Differential (`cargo test -p lcms-diff --test mlu_store`): 3 pass. The main test runs random sequences of up to 30 ascii, utf8 and wide sets against the C build, with random lang/country (including code 0 and "e"). It checks every return value, the translation count and codes after each step, and dup NULL-ness at the end. 512 cases by default, and a 5000-case run also passed. The C externs are declared in the test file with `#[link(name="lcms2ref", kind="static", modifiers="+whole-archive")]`, because cmsnamed.o is otherwise not pulled in. `ffi.rs` (diff-harness) was not touched.
- Not covered yet: byte-level content comparison (needs the Rust `cmsMLUgetWide` from mlu-get). The in-crate tests check the pool directly.
- No C-captured goldens were needed, since lcms-diff is available.

## Checks
- `cargo test -p lcms-core named` (includes the mlu-codec tests): 21 pass.
- `cargo clippy -p lcms-core -p lcms-diff --all-targets`: no warnings in my files.
- rustfmt applied to both owned files.
- wasm32-unknown-unknown: target NOT installed (only aarch64-apple-darwin in the sysroot). Not built, as instructed.

## STUBs
None created. The STUB header in mlu.rs was replaced.

## Open issues
- While checking installed targets I ran `rustup target list --installed`. That triggered a toolchain resync (rustc/cargo reinstalled to 1.100.1 with "recovering from a partially installed toolchain"). Builds work afterwards, but this was an unintended side effect from me.
- mlu_store.proptest-regressions was created by a failing run and removed. Failure persistence is off in the test config.
- Other units that need zero-length blocks through `add_block` (e.g. the tag reader in cmstypes) must call `add_block` directly. The setters cannot produce a zero-length entry.

## Review
Reviewed mlu.rs line by line against cmsnamed.c (alloc, AddMLUBlock, setASCII/UTF8/Wide, dup, free, count, codes). All branches match, including the empty-pool zero-length quirk, dup NULL on empty pool, UTF-8 zero-decode false, and sign-extending ASCII. No numeric, unsafe or no_std issues (alloc only). Unit tests (14) and differential tests (3) pass. wasm32 target not installed, not built. No changes needed.
