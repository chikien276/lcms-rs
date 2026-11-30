# pack-helpers report

## Files
- `lcms-rs/lcms-core/src/pack/helpers.rs`: replaced the STUB body. Helpers, `FormatInfo`, re-exports, unit tests.
- `lcms-rs/lcms-diff/c/shim_pack.c`: appended `ref_*` exports of the cmspack.c helpers (no existing lines changed).
- `lcms-rs/lcms-diff/tests/pack_helpers.rs`: new differential test file.
- `port/progress/pack-helpers.md`: this report.
- No changes to `pack/mod.rs` (already declares `pub mod helpers;`), `pack/*` siblings, `format.rs`, `fixed.rs`, `PLAN.md`, `units.json` or the C sources. No DIVERGENCE added.

## C items ported (src/cmspack.c)
- `CHANGE_ENDIAN` (macro) → `change_endian(u16) -> u16` (`swap_bytes`).
- `REVERSE_FLAVOR_8` / `REVERSE_FLAVOR_16` (macros) → `reverse_flavor_8(u8)`, `reverse_flavor_16(u16)`.
- `FomLabV2ToLabV4` → `fom_lab_v2_to_lab_v4(u16) -> u16`. The dead saturation test is kept.
- `FomLabV4ToLabV2` → `fom_lab_v4_to_lab_v2(u16) -> u16`.
- `IsInkSpace` → `is_ink_space(PixelFormat) -> bool` (CMY, CMYK, MCH5..MCH15) and `FormatInfo::is_ink()`.
- `PixelSize` → `pixel_size(PixelFormat) -> u32` (`bytes_per_sample`, 0 maps to 8) and `FormatInfo::pixel_size()`.
- `ExtraFirst = DoSwap ^ SwapFirst` (repeated in every unroller and packer) → `FormatInfo::extra_first()`.
- `FormatInfo` decoder: `FormatInfo::decode(PixelFormat)` reads all `T_*` fields once. Fields: `raw`, `nchan`, `extra`, `bytes`, `colorspace`, `planar`, `do_swap`, `swap_first`, `flavor`, `endian16`, `premul`, `float`. Integer fields are `u32`, not `u8` as the spec sketch suggested, so index arithmetic matches C's `cmsUInt32Number`.
- Formatter fn types and cursor convention: already defined in `crate::format` (unit core-pixel-format): `Unroll16`, `Pack16`, `UnrollF`, `PackF`, `Formatter`, `TransformInfo`. They are re-exported from `pack::helpers` and not duplicated.

## Design notes
- FROM_8_TO_16, FROM_16_TO_8 and `quick_saturate_word` are not in this module. They come from `crate::fixed` (core-numeric), per PLAN 4.1.
- `FormatInfo` is `Copy` and holds no references, so it can be decoded once in each formatter selector.

## Tests
- Unit tests (`cargo test -p lcms-core --lib pack::helpers`): 6 pass.
  - `change_endian_swaps`, `reverse_flavor`, `lab_v2_v4_known_values` (V2 0xff00 maps to 0xffff, V4 0xffff maps to 0xff00, 0x80 maps to 0x80, checked against an independent restatement), `ink_space_classes`, `pixel_size_zero_is_double`, `format_info_decodes_fields` (`TYPE_BGRA_8` has DoSwap and SwapFirst set, so ExtraFirst is 0).
- Differential tests (`cargo test -p lcms-diff --test pack_helpers`): 10 pass in about 1.6 s.
  - Exhaustive: `change_endian` (65536), `reverse_flavor_8` (256), `reverse_flavor_16` (65536), `fom_lab_v2_to_lab_v4` (65536), `fom_lab_v4_to_lab_v2` (65536), `is_ink_space` over all 32 colour spaces in 5 contexts.
  - Proptest, 1e5 cases each, over format words biased to the colour-space, channel and byte fields: `is_ink_space`, `pixel_size` (also via `FormatInfo`), `extra_first`, and every `FormatInfo` field against the C `T_*` accessors.
  - All compare bit-exact (`assert_bits_eq!`). No tolerances, no FIDELITY notes.
- No `#[ignore = "STUB(pack-helpers)"]` tests existed in the tree, so none were un-ignored.

## Verification
- `cargo build --workspace`: OK (only pre-existing manifest warnings).
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `cargo clippy -p lcms-core`: no warnings in `pack/helpers.rs`.
- `rustfmt --check --edition 2021` on both of my Rust files: clean.

## FIDELITY / DIVERGENCE
- None. Every helper is exact against C for all inputs tested. No `DIVERGENCE(pack-helpers)` entry was needed.

## STUBs
- Created: none.
- Resolved: `lcms-core/src/pack/helpers.rs` (the STUB marker comment is gone).

## Open issues
- None for this unit.
- Other units in the same tree depend on these names: `change_endian`, `reverse_flavor_8`, `reverse_flavor_16`, `fom_lab_v2_to_lab_v4`, `fom_lab_v4_to_lab_v2`, `is_ink_space`, `pixel_size`, `FormatInfo::{decode, extra_first, pixel_size, is_ink}`.

## Review
Reviewed against src/cmspack.c lines 36-60 and 1058-1090. All helpers match C (dead saturation test kept, MCH5..=MCH15 range contiguous, PixelSize 0 -> 8). Diff tests (10) and unit tests (6) pass; wasm32 no_std build OK; no STUB(pack-helpers) markers remain; no divergences. No changes needed. Verdict: pass.
