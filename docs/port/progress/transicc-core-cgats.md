# transicc-core-cgats

Unit: the CGATS (IT8) part of `utils/transicc/transicc.c`: `GetIT8Val`, `TakeCGATSValues`, `SetCGATSfld`,
`PutCGATSValues`, `SetOutputDataFormat`. Module `lcms_std::cli::transicc::cgats`. Depends on transicc-core-print (done).

## Files touched
- `lcms-rs/lcms-std/src/cli/transicc/cgats.rs` (new): the five ported functions, `CgatsOpts`, `CgatsState`, unit tests (8).
- `lcms-rs/lcms-std/src/cli/transicc.rs`: one line added, `pub mod cgats;`. Nothing else in that file changed.
- `lcms-rs/lcms-diff/c/shim_transicc_cgats.c` (new): includes `utils/common/vprf.c`, `xgetopt.c` and `transicc.c` in one TU. Every non-static symbol is renamed `tcg_*`, so it does not clash with the `tpr_` or `ref_` shims.
- `lcms-rs/lcms-diff/tests/transicc_cgats.rs` (new): differential tests (8).
- `port/DIVERGENCES.md`: section `## transicc-core-cgats` appended.
- `port/progress/transicc-core-cgats.md`: this report.

No other unit's files were edited. No git command was run.

## Functions ported (C names)
- `GetIT8Val(Name, Max)` -> `get_it8_val(it8, patch, name, max) -> Result<f64, FatalError>`.
- `TakeCGATSValues(nPatch, Float)` -> `take_cgats_values(opts, it8, &mut state, n_patch, &mut [f64; 16])`. Named-color mode included.
- `SetCGATSfld(Col, Val)` -> `set_cgats_fld(opts, it8, &state, col, val)`.
- `PutCGATSValues(Float)` -> `put_cgats_values(opts, it8, &state, &[f64; 16])`.
- `SetOutputDataFormat()` -> `set_output_data_format(opts, it8, max_patches)`. `nMaxPatches` and `IncludePart` are arguments.

Supporting types:
- `CgatsOpts<'a>`: the session values the C code reads from globals (`input_space`, `output_space`, `input_named_color`, `named_list` (= `cmsGetNamedColorList(hTrans)`), `quantize`, `include_part`). `CgatsOpts::of_session(&Session)` builds it from the transicc-core-print session.
- `CgatsState`: `patch` (C `CGATSPatch`, set by take, used by put) and `out_filename` (C `CGATSoutFilename`, used in the write-failure text).

## Interface notes for transicc-bin
- The main loop holds `It8` for input and output. The output file name and `max_patches` (C `nMaxPatches`) come from `OpenCGATSFiles`, which is transicc-bin's.
- Take then put must run on the same `CgatsState`, because put writes the patch that take read.
- Named-color input: `take_cgats_values` stores the index as an `f64`. Feed the transform those doubles, not a `u16` index (see FIDELITY below).
- Fatal errors are `Err(FatalError)`. The binary prints them as `[transicc fatal error]: <msg>` and exits with status 1.

## Tests
- Unit, `cargo test --release -p lcms-std --lib cli::transicc`: 21 pass (13 from transicc-core-print, 8 new). Covers the scaling of each space, nCLR naming, the untouched entries of an unknown input, the missing SAMPLE_ID, quantize, the overflow fatal, and the header for known and unknown output spaces.
- Differential, `cargo test --release -p lcms-diff --test transicc_cgats`: 8 pass, about 1 s.
  - `get_it8_val_matches_c`: 11 field names x 3 scales (atof forms: hex float, inf, nan, exponents, signs, garbage), plus a missing field and a missing patch. Bit-exact values, exact fatal text.
  - `take_and_put_match_c_for_every_space_pair`: all 24 input x 24 output spaces (23 known plus the unknown signature 0), x quantize x `-!` include, 3 patches, full output table bytes. The input table has every nCLR/default field name.
  - `take_and_put_match_c_for_random_values`: proptest, 256 cases, random seeds, spaces, quantize, include, row count.
  - `take_reads_clr_and_default_fields`: sanity check that the nCLR and default takes really read values.
  - `put_rounding_and_scaling_match_c`: explicit floats at the rounding ties and negative values, all known spaces, quantize on and off.
  - `put_past_max_patches_is_fatal_like_c`: the second patch past NUMBER_OF_SETS gives `couldn't set 'LAB_L' on output cgats 'out.cgats'`.
  - `put_with_clr_output_uses_the_input_channel_count_like_c`: the latent bug, see below.
  - `named_color_take_and_put_match_c`: the real `HandleSwitches` and `OpenTransforms` on both sides with a named-color profile. Case-insensitive lookup, a missing name, and the output table.
- The existing `transicc_print` differential suite still passes (7/7).
- Comparison points: values by bit pattern. Fatal text is the last `[transicc fatal error]:` line, since the library may log first. Output bytes are the memory save, see below.

## Build
- `cargo build --workspace`: OK in the real tree.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `cargo test --release` for the scoped suites above: OK in the real tree.
- Clippy on `lcms-std`: no messages for `cli/transicc`. No compiler warnings in the new files.

## FIDELITY and DIVERGENCE notes
- DIVERGENCE(transicc-core-cgats), tagged in `cgats.rs` (`input_channels_for_take`): for an unknown input space, C's `TakeCGATSValues` converts the -1 count to an unsigned loop count and writes past `Float[16]` (undefined). Rust reads no channels and leaves the array as it is. The put path and `SetOutputDataFormat` keep C's signed loops exactly, including `NUMBER_OF_FIELDS 0`.
- Replicated quirk (not a divergence): `PutCGATSValues` writes the nCLR and default fields using the channel count of `InputColorSpace`. When the output has a different count, C writes field names the output header does not declare, and the write is fatal (`couldn't set '3CLR_1'...`). Tested by `put_with_clr_output_uses_the_input_channel_count_like_c`.
- Replicated quirk (not a divergence): in named-color mode `Float[0] = index` stores a double. On little-endian, the low two bytes that the transform reads as the `u16` index are zero for every index below 2^37. So the transform reads index 0. The port keeps the double. This was not run end to end here, only reasoned from the unroll, so it should be checked when transicc-bin is built.
- FIDELITY (test harness only): the C shim drops the NUL terminator that `cmsIT8SaveToMem` counts in its length. The Rust side compares with `It8::save_to_mem` (the memory save). It does not use `save_to_vec` (the file-save path), because `cmsIT8SaveToFile` refuses a table with no DATA, but the memory save writes it.
- Text of failed writes uses `CgatsState.out_filename`. It is set by the caller, as C's `CGATSoutFilename` is.

## STUBs
- Created: none.
- Resolved: none. There was no `STUB(transicc-core-cgats)` marker in the tree.
- Un-ignored: none. No `#[ignore = "STUB(transicc-core-cgats)"]` existed.

## Open issues
- Decide whether to keep the two replicated quirks (named-color double index, nCLR and default channel count on put). Both are kept here so the port stays bit-exact. Fixing either would change the output of `transicc`.
- `transicc-bin` (main loop, `GetIndex`, `TakeFloatValues`, `OpenCGATSFiles`) is not part of this unit. It must call `take_cgats_values` and `put_cgats_values` on one `CgatsState` and must pass the named-color value as doubles.
- During the work the real tree's `lcms-std` build was blocked for a time by another unit's `cli/linkicc.rs` (`struct Mlu is private`). It now builds. My checks ran first in a scratch copy outside the tree, where that one import was patched. None of my files depend on that patch.

## Review
Reviewed cgats.rs line by line against transicc.c (GetIT8Val, TakeCGATSValues, SetCGATSfld, PutCGATSValues, SetOutputDataFormat). All branches present, constants and scaling verbatim, input-channel-count quirk and the unknown-space DIVERGENCE are recorded. No unsafe, no STUBs. Unit tests (21) and the differential suite (8) pass in release. No changes needed.
