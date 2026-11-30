# core-sig-consts report

## Files
- `lcms-rs/lcms-core/src/sig.rs` (rewritten; the 8 newtypes and `from_bytes`/`to_bytes` kept as they were).
- No other files touched. `types.rs`, `error.rs` and `lib.rs` are unchanged.

## C items ported
- ICC signatures: 216 `cmsSig*` enum members from `include/lcms2.h` (lines 309-580), as associated consts on the newtypes.
  - TagTypeSig 38, TagSig 73, TechnologySig 26, ColorSpaceSig 43, ProfileClassSig 11, PlatformSig 6, StageSig 16, CurveSegSig 3.
  - Names: the `cmsSig` prefix and the category suffix are dropped, and the rest is SCREAMING_SNAKE. Example: `cmsSigAToB0Tag` becomes `TagSig::A_TO_B0`, `cmsSig1colorData` becomes `ColorSpaceSig::COLOR_1`, `cmsSigcicpTag` becomes `TagSig::CICP`, `cmsSigYCbCrData` becomes `ColorSpaceSig::YCBCR`. Each const has a `/// C: \`cmsSig...\`` line.
  - Generated from the header with a script, then checked.
- `cmsSigStatusA/E/I/T/M`, `cmsSigDN/DNP/DNN/DNNP` as `StatusSig` consts (new newtype).
- `cmsSigSceneColorimetryEstimates`, `...SceneAppearance...`, `...FocalPlane...`, `cmsSigReflection{Hardcopy,Print}...`, `cmsSigPerceptualReferenceMediumGamut` as `ImageStateSig` consts (new newtype).
- `INTENT_*` (14 values, top-level u32 consts).
- `cmsFLAGS_*` (20 flags, plus `CAN_CHANGE_FORMATTER` from lcms2_internal.h) as top-level `FLAGS_*` u32 consts. `cmsFLAGS_GRIDPOINTS(n)` is `flags_gridpoints(n)`, a const fn.
- `SAMPLER_INSPECT`.
- `cmsERROR_*` as `ERROR_*` u32 consts. `ErrorCode` in `error.rs` is unchanged, and a test checks each discriminant against its `ERROR_*` value.
- `cmsILLUMINANT_TYPE_*` as `ILLUMINANT_TYPE_*` u32 consts.
- `cmsReflective/Transparency/Glossy/Matte` as u64 consts. These were not in my unit list. Nothing else defined them, so I added them here.
- `cmsMAX_PATH` as `MAX_PATH` (usize). `MAX_TYPES_IN_LCMS_PLUGIN` (20, usize).
- `LCMS_VERSION` = 2200 (u32).
- `CMS_LERP_FLAGS_{16BITS,FLOAT,TRILINEAR}` and `CMS_PACK_FLAGS_{16BITS,FLOAT}` kept with their C names.

## Not done here (already owned or defined elsewhere)
- `MAX_CHANNELS`, `MAX_INPUT_DIMENSIONS`, `MAX_TABLE_TAG`, `MAX_STAGE_CHANNELS` are already in `types.rs` (core-structs). I did not duplicate them. `cmsMAXCHANNELS` is `MAX_CHANNELS`.
- `MAX_ENCODEABLE_*` belong to core-numeric.
- `cmsD50*`, perceptual black, `TYPE_*`, `PT_*` belong to their own units.
- `cmsAT_BEGIN/END`, `cmsPS_RESOURCE_*` are enums, not sig consts, so they are not here.

## Tests
- `cargo test -p lcms-core sig::` passes (4 tests): fourcc round trip, 30+ named consts vs fourcc literals, `ErrorCode` discriminants vs `ERROR_*`, flag/intent/limit/version values, and the `flags_gridpoints` mask.
- C cross-check (throwaway program, not committed): a C program compiled against `include/lcms2.h` and `lcms2_plugin.h` printed every value. All 216 sig consts match, the 15 status/image-state consts match, and the 53 plain-`#define` consts match (`cmsFLAGS_GRIDPOINTS(17)` = 0x110000, `LCMS_VERSION` = 2200).
- `lcms-diff`: its `build.rs` exists, but these are macros and enum values, not symbols. No FFI shim is needed, so no differential test was written. The C-captured values above are the golden set.
- `cargo build -p lcms-core --no-default-features` OK. `cargo clippy -p lcms-core --all-targets`: no warnings in sig.rs. `rustfmt` applied to sig.rs.
- wasm32 check: `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features` fails with E0463 (target not installed; rustup not available). Skipped per instructions. The file has no std use, so it should be fine on wasm.
- `cargo test -p lcms-core` as a whole: 50 pass, 2 fail (`cfmt::tests::f_and_e`, `cfmt::tests::g_basics`). Those belong to core-cfmt, not to this unit. Not caused by my change.

## FIDELITY / DIVERGENCE
None. All values are exact copies of the C source.

## STUBs
None.

## Notes for the orchestrator
- Naming choice: for the signature enums I dropped the category suffix. Other units should write `TagSig::A_TO_B0` and `ColorSpaceSig::RGB`. Plain `#define`s keep their C names (`FLAGS_*` drops the `cms` prefix, `CMS_LERP_FLAGS_*` keeps it).
- `StatusSig` and `ImageStateSig` are new newtypes added to the existing `sig_newtype!` list. This is an addition only; no existing signature changed.
- `types.rs` does `use crate::sig::*;` (glob). No names clash, so the build is clean. Watch for future name clashes if other modules define the same names.

## Open issues
- The wasm32 target is not installed here.
- The `cfmt` test failures above.

## Review
Independent check: generated a C program from every `/// C:` line plus value in sig.rs (295 consts) and compared against lcms2.h / lcms2_plugin.h at C compile time: zero mismatches (CAN_CHANGE_FORMATTER 0x02000000 verified by hand in lcms2_internal.h). Tests re-run: 4/4 pass. No problems found, no changes made.
