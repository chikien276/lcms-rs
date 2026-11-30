# core-structs report

## Files
- `lcms-rs/lcms-core/src/types.rs` (filled in; it started as the infra-workspace shell that already had the colour structs, DateTime, ProfileId, IccHeader, IccData, Screening, UcrBg, Mhc2 and the limits). No other files touched.

## C items covered
- Colour structs (already present, unchanged): `CieXyz` (cmsCIEXYZ), `CieXyY` (cmsCIExyY), `CieLab` (cmsCIELab), `CieLCh` (cmsCIELCh), `CieJCh` (cmsJCh), `CieXyzTriple` (cmsCIEXYZTRIPLE), `CieXyYTriple` (cmsCIExyYTRIPLE).
- `DateTime` (struct tm replacement; cmsDateTimeNumber fields) and new alias `DateTimeNumber = DateTime` (cmsDateTimeNumber).
- `ProfileId([u8;16])` (cmsProfileID, ID8 view), already present.
- `IccHeader` (cmsICCHeader), already present. Not a repr(C) mirror, per api-headers.md.
- `TagEntry` (cmsTagEntry): new. Fields `sig: TagSig`, `offset: u32`, `size: u32`.
- `IccData` (cmsICCData), already present.
- `MeasurementConditions` (cmsICCMeasurementConditions), `ViewingConditions` (cmsICCViewingConditions), `VideoSignalType` (cmsVideoSignalType), `Mhc2` (cmsMHC2Type), `Screening`/`ScreeningChannel` (cmsScreening/cmsScreeningChannel), `UcrBg` (cmsUcrBg): already present.
- `Vec3(pub [f64;3])` (cmsVEC3) and `Mat3(pub [Vec3;3])` (cmsMAT3), row-major: new. Operations are NOT here; they belong to `core-mtrx`.
- `VX`/`VY`/`VZ` (0/1/2): new, usize consts.
- `Stride` (cmsStride): defined in `format.rs` by core-pixel-format. Re-exported from `types` (`pub use crate::format::Stride`), not duplicated.
- `PSeqDesc` (cmsPSEQDESC) and `Seq` (cmsSEQ): defined in `named/mod.rs` (`ProfileSeqDesc`, `Seq`). Re-exported from `types` as `PSeqDesc` and `Seq`.
- `DictEntry` (cmsDICTentry): defined in `named/mod.rs`. Re-exported from `types`.
- `D50X`/`D50Y`/`D50Z` (cmsD50X/Y/Z): new f64 consts, C values verbatim.
- `D50_XYZ` (C `cmsD50_XYZ()` value): new const. The function `cmsD50_XYZ` itself stays with `wtpnt`.
- `D50_XYY` (C `cmsD50_xyY()` value): new const, `const` block computing `isum = 1.0/(X+Y+Z)`, `x = X*isum`, `y = Y*isum`, `Y = Y`, the same operation order as `cmsXYZ2xyY`. The function stays with `wtpnt`.
- `PERCEPTUAL_BLACK_X/Y/Z` (cmsPERCEPTUAL_BLACK_X/Y/Z): new f64 consts.

## Naming
- Plain `#define`s keep their C name without the `cms` prefix: `D50X`, `PERCEPTUAL_BLACK_X`, `VX`. The unit listing had written `cmsD50X`; this follows the sig-consts convention.

## Tests (`cargo test -p lcms-core types::`: 5 pass)
- `limits`: existing (MAX_CHANNELS=16, MAX_INPUT_DIMENSIONS=15, MAX_TABLE_TAG=100).
- `d50_matches_c_bits`: D50X/Y/Z, D50_XYZ and D50_XYY `to_bits()` equal golden bits captured from C.
- `perceptual_black_matches_c_bits`: the three perceptual-black consts equal golden bits from C.
- `vec_mat_layout`: sizes 24 and 72 bytes (matches C sizeof), row-major indexing, VX/VY/VZ.
- `tag_entry_and_reexports`: TagEntry fields, DateTimeNumber alias, the re-exported Stride (16 bytes, matches C cmsStride sizeof), Seq, DictEntry, PSeqDesc.

Golden capture: a throwaway C program (not committed; in the scratchpad `structs_capture/capture.c`) compiled with `src/*.c` and `include/`, printing `to_bits()` of `cmsD50_XYZ()`, `cmsD50_xyY()`, and the `cmsPERCEPTUAL_BLACK_*` macros. It also printed `sizeof` for cmsStride (16), cmsVEC3 (24), cmsMAT3 (72) and cmsTagEntry (12).
- `lcms-diff` has no FFI symbol for these consts (no function call needed, only values), so no differential test was added there. The C-captured golden values are the reference.

## Checks
- `cargo test -p lcms-core`: 73 passed, 0 failed, 1 ignored.
- `cargo build -p lcms-core --no-default-features`: OK.
- `cargo clippy -p lcms-core --all-targets`: no warnings in types.rs.
- rustfmt check on types.rs: clean.
- wasm32-unknown-unknown: target NOT installed in this environment (rustup not available). Skipped as instructed. types.rs uses only `core` and `alloc::vec::Vec`, so it should build on wasm32.

## FIDELITY / DIVERGENCE
- None. All numeric values are verbatim C; D50_XYY is bit-checked against C.
- `DateTime` is the struct tm / cmsDateTimeNumber replacement as the infra shell defined it, unchanged.

## STUBs
- None created.

## Open issues / notes for the orchestrator
1. `cmsD50_XYZ()` / `cmsD50_xyY()` functions belong to unit `wtpnt` (its function list includes them). `D50_XYZ`/`D50_XYY` here are only the constant values.
2. `Vec3`/`Mat3` have no operations or `IDENTITY` const. These belong to `core-mtrx` (`_cmsVEC3*`, `_cmsMAT3*`).
3. `Stride`, `Seq`, `PSeqDesc` and `DictEntry` are defined in `format.rs` and `named/mod.rs` and only re-exported here. If their owners rename or move them, update the re-exports in `types.rs`.
4. `types::ViewingConditions` is the ICC viewing-conditions tag struct (cmsICCViewingConditions). The CAM02 struct cmsViewingConditions (lcms2.h:1214) is a different type and must not reuse this name; cam02 needs its own name.
5. `IccHeader.illuminant` is `CieXyz` (f64) rather than the on-disk S15Fixed16 `cmsEncodedXYZNumber`. This is the infra shell's design, kept as is; io0 header code must convert.

## Review
- Verdict: pass. Struct fields checked against include/lcms2.h (MeasurementConditions, ViewingConditions, VideoSignalType, Mhc2, Screening, UcrBg, TagEntry, DateTimeNumber). Constants D50X/Y/Z and perceptual black re-verified independently (bit patterns via Python) as well as D50_XYY.
- `cargo test -p lcms-core types::`: 5 passed (an earlier transient error.rs compile failure from another unit resolved itself).
- Notes: Screening uses Vec instead of [_;16]+nChannels (design choice, acceptable); wasm32 target check skipped (not installed). No changes made.
