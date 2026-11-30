# namedcolor-list

## Files
- lcms-rs/lcms-core/src/named/ncl.rs (STUB header replaced; `impl NamedColorList` plus unit tests)
- lcms-rs/lcms-core/src/named/mod.rs (field types only: `NamedColor::name`, `NamedColorList::prefix`, `NamedColorList::suffix` changed from `String` to `Vec<u8>`; see Signature notes)
- lcms-rs/lcms-diff/tests/namedcolor_list.rs (new; differential tests against the C `cmsNAMEDCOLORLIST` API)
- port/DIVERGENCES.md (appended section `namedcolor-list`)

## C functions ported
| C | Rust |
|---|---|
| GrowNamedColorList | folded into `alloc`/`append` (power-of-two growth has no observable effect; the cap is `MAX_NAMED_COLORS`) |
| cmsAllocNamedColorList | `NamedColorList::alloc(n, colorant_count, prefix, suffix) -> Option<Self>` |
| cmsFreeNamedColorList | `NamedColorList::free(self)` (storage released by Drop) |
| cmsDupNamedColorList | `NamedColorList::dup(&self) -> Self` (clone) |
| cmsAppendNamedColor | `NamedColorList::append(name: Option<&[u8]>, pcs: Option<&[u16;3]>, colorant: Option<&[u16]>) -> bool` |
| cmsNamedColorCount | `NamedColorList::count() -> u32` |
| cmsNamedColorInfo | `NamedColorList::info(n) -> Option<NamedColorInfo<'_>>` (name, prefix, suffix, pcs, colorant slice of `colorant_count`) |
| cmsNamedColorIndex | `NamedColorList::index_of(name: &[u8]) -> Option<u32>` |

Getters added for the stage and tag units: `colorant_count()`, `prefix()`, `suffix()`.

## Signature notes (for the orchestrator)
- Names and affixes are byte strings (`Vec<u8>`), not `String`. C truncates by byte count (255 for names, 32 for affixes), which can cut a UTF-8 sequence. Only `Vec<u8>` holds the exact result. The shell in named/mod.rs was changed to match. Any other unit that touches these fields must use bytes.
- No `ctx` parameter. Nothing in these functions allocates through the context or reports an error, so this follows the mlu-store precedent (`Mlu::alloc` takes no context).
- `index_of` returns `Option<u32>` instead of the C `i32` -1. The differential test maps it to -1.
- `alloc` returns `Option` for C NULL: `colorant_count > 16` or `n > 65536`.

## FIDELITY / DIVERGENCE notes
- DIVERGENCE(namedcolor-list) 1: after the 65537th append is refused, C's list has a freed array and nColors stays at 65536. Rust keeps the list intact and returns false.
- DIVERGENCE(namedcolor-list) 2: a `colorant` slice shorter than `colorant_count` gives zeros for the missing entries. C reads past the caller's array.
- Colorant slots past `colorant_count` are zeroed on append. C leaves them unspecified. Nothing reads them, so this is not observable.
- NULL name, PCS, colorant and prefix or suffix: C NULL-checks the first three (name → empty, PCS and colorant → zeros). NULL prefix or suffix crashes C. Rust's `&[u8]` signatures cannot express NULL, so the cases are not needed.
- Cap: `MAX_NAMED_COLORS` = 65536, derived from the grow sequence 64..65536 and the 102400 cap (spec 4.8).

## Tests
- Unit tests (`cargo test -p lcms-core named::ncl`): 11 pass. They cover alloc limits (0, 65536, 65537, colorant 16 and 17), affix truncation at 32 bytes and NUL, name truncation at 255 bytes and NUL, non-UTF-8 names, defaults for NULL arguments, a short colorant slice, the 65536-color cap with the list intact after refusal, case-insensitive index search with NUL cut, and dup independence.
- Differential (`cargo test -p lcms-diff --test namedcolor_list`): 5 pass.
  - `list_matches_c`: random alloc and append sequences (names with NULs, high bytes and lengths up to 300, PCS and colorant options, colorant counts 0 to 17). It compares every info index including out of range, dup, and index search over stored names in several cases plus NUL and random probes. 512 cases by default. A run with PROPTEST_CASES=5000 also passed.
  - `alloc_boundaries_match_c`, `affix_truncation_matches_c`.
  - `cap_at_65536_colors_matches_c`: 65536 appends on both sides, spot checks, and the 65537th refused on both.
  - `cap_spot_checks_before_refusal_match_c`.
- Exhaustive: the domain here is not a 2^16 table. The cap is covered by a full 65536-append run on both sides.

## Checks
- `cargo build --workspace`: pass.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: pass.
- `cargo clippy -p lcms-core -p lcms-diff --all-targets`: no warnings in my files.
- rustfmt applied to ncl.rs and namedcolor_list.rs.
- mlu-store tests still pass (3 differential, 14 unit).

## STUBs
- Created: none.
- Resolved: the STUB header in named/ncl.rs. No `#[ignore = "STUB(namedcolor-list)"]` tests existed in the tree, so nothing was un-ignored.

## Open issues
- `named/stage.rs` (namedcolor-stage) is still a STUB. It needs `NamedColorList::info`, `count` and `colorant_count`, which are in place.
- The tag codec (types-named-color) will need `prefix()`/`suffix()` for writing. The bytes type is what the reader must produce.

## Review
Reviewed ncl.rs line by line against cmsnamed.c (Grow/Alloc/Free/Dup/Append/Count/Info/Index). Caps (colorant > 16, n > 65536, 65537th append), truncation (255/32 bytes, NUL cut), NULL defaults and case-insensitive first-match search all agree with C. Both DIVERGENCEs are recorded. No STUB markers remain. Unit tests (11) and differential tests (5) pass; wasm32 no_std build passes. No fixes needed.
