# pcs-colorspace-tables report

## Files
- `lcms-rs/lcms-core/src/pcs/spaces.rs` (replaced the STUB header with the implementation and unit tests).
- `lcms-rs/lcms-diff/tests/pcs_spaces.rs` (new differential test file, no shim TU needed).
- No other files touched. `pcs/mod.rs` already had `pub mod spaces;`. No DIVERGENCE entries were added.

## C functions ported (src/cmspcs.c)
- `_cmsICCcolorSpace` -> `spaces::icc_color_space(i32) -> ColorSpaceSig`. Negative inputs map to 0 via `as u32`.
- `_cmsLCMScolorSpace` -> `spaces::lcms_color_space(ColorSpaceSig) -> i32`. Unknown gives 0.
- `cmsChannelsOfColorSpace` -> `spaces::channels_of_color_space(ColorSpaceSig) -> i32` (-1 for unknown).
- `cmsChannelsOf` -> `spaces::channels_of(ColorSpaceSig) -> u32` (3 for unknown).
- `_cmsReasonableGridpointsByColorspace` -> `spaces::reasonable_gridpoints_by_colorspace(ColorSpaceSig, u32) -> u32`.
- `_cmsEndPointsBySpace` -> `spaces::end_points_by_space(ColorSpaceSig) -> Option<EndPoints>`. The C out-params become
  `EndPoints { white: &'static [u16; 4], black: &'static [u16; 4], n_outputs: u32 }`. The tables are `static` arrays and
  entries past `n_outputs` are zero, as in C. `None` covers the C FALSE case, which is every space except Gray, RGB, Lab, CMYK and CMY.
- Each function has a `/// C:` doc line. Matches are on the `ColorSpaceSig` consts and the `PT_*` consts of `format.rs`.
  `#![allow(non_upper_case_globals)]` keeps the C names `PT_YCbCr`, `PT_Lab` and `PT_Yxy`, as `format.rs` does.

## Tests
- Unit tests (`lcms-core`, `cargo test -p lcms-core pcs::spaces`): 4 pass. They cover the endpoint tables, the PT/ICC
  round trips and the legacy 1/2 aliases, channel counts, and grid-point rules (precalc flags, HIGHRES before LOWRES,
  explicit grid byte masked to 8 bits).
- Differential tests (`cargo test -p lcms-diff --test pcs_spaces`): 11 pass, 2 ignored.
  - `_cmsICCcolorSpace`: exhaustive over i32 in [-70000, 70000] and near both i32 extremes, all PT codes 0..=40, plus
    100k proptest cases over any i32.
  - `_cmsLCMScolorSpace`, `cmsChannelsOfColorSpace`, `cmsChannelsOf`: every known signature, its bit-flip and +/-20
    neighbours, and 0..=0xFFFF, plus proptest over any u32.
  - `_cmsReasonableGridpointsByColorspace`: cross product of known signatures, 0 and an unrelated value, with 7 flag low
    parts times all 256 explicit grid bytes, plus proptest over any (space, flags).
  - `_cmsEndPointsBySpace`: the domain above. Checks that exactly 5 spaces return TRUE, and compares white/black
    arrays and `n_outputs` bit for bit.
  - `#[ignore]` nightly sweeps: `channels_full_u32_domain` and `lcms_color_space_full_u32_domain` cover all 2^32 values.
    Run in release, both pass (about 24 s).
- No `#[ignore = "STUB(pcs-colorspace-tables)"]` tests existed in the tree, so none needed un-ignoring.

## Build checks
- `cargo build --workspace`: OK.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `cargo clippy -p lcms-core -p lcms-diff`: no warnings in my files.
- `rustfmt --check` on both files: clean.
- A concurrent unit's edit in `lcms-core/src/named/ncl.rs` briefly broke the `lcms-core` lib build. It was fixed by the
  time I retried, and I did not touch that file.

## FIDELITY / DIVERGENCE
- None. All six functions are total integer or table logic with no UB, so there is no quirk to fix and no divergence.
  Results match the C reference bit for bit.

## STUBs
- None created. None resolved. (`pcs/mod.rs`, `pcs/lab.rs`, `pcs/delta.rs` and `intents/pcs.rs` still carry their own STUB headers, owned by other units.)

## Open issues
- None for this unit. Only the `pcs-*` units that consume these helpers (for example `pcs-conversion`) will exercise them further.

## Review

Reviewed line by line against src/cmspcs.c 659-955: all six functions and all branches match (tables, aliases, flag order, negative-int handling). No STUBs outstanding. Unit tests (4) and diff tests (11, bit-exact vs C) re-run and pass; wasm32 no_std build OK. No changes needed. Verdict: pass.
