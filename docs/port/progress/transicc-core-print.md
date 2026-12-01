# transicc-core-print

A previous attempt at this unit was rejected in review (nothing implemented). This report replaces it.

## Files touched
- `lcms-rs/lcms-std/src/cli/transicc.rs`: replaces the `STUB(utils-*)` one-liner. Contains `Options`, `Switches`, `Parsed`, `handle_switches`, `OpenError`, `Session`, `open_transforms`, `PixelInput`, `format_f4`, and the print methods on `Session`. Unit tests are in the same file.
- `lcms-rs/lcms-diff/c/shim_transicc_print.c`: new shim. It includes `utils/common/utils.h`, `vprf.c`, `xgetopt.c` and `transicc.c` in one TU. Every non-static symbol is renamed `tpr_*`, so it does not clash with `shim_utils_common.c`. `exit` is caught by a longjmp. Wrappers reset the transicc option globals, the adaptation state and the alarm codes before each run, as a fresh process would have them.
- `lcms-rs/lcms-diff/tests/transicc_print.rs`: new differential test file (7 tests).
- `port/DIVERGENCES.md`: appended section `## transicc-core-print`.
- `port/progress/transicc-core-print.md`: this report.

No other unit's files were edited. `cli/mod.rs` still carries its `STUB(utils-*)` module-doc marker. That belongs to the utils-std-support and transicc-bin units.

## Functions ported (C names)
- `HandleSwitches` (transicc) -> `handle_switches(cli, argv) -> Result<Parsed, FatalError>`. Covers the option table, `--help` (`Parsed::Help`), the `-v`/`-n` order via the shared `CliCtx`, and the operand rule (more than two operands forces float).
- `OpenTransforms` -> `open_transforms(ctx, cli, opts, out, err) -> Result<Session, OpenError>`. Covers device-link and normal paths, colorant tables and ranges (`ComponentNames`/`SetRange` from utils-common-core), `-v3` profile reports, formatter choice, precalc, BPC, gamut check (alarm codes on `ctx`), proofing, and the `-v2` XYZ/Lab PCS transforms. `-d` is applied with `Context::set_adaptation_state`.
- `PrintFloatResults` -> `Session::print_float_results`.
- `PrintEncodedResults` -> `Session::print_encoded_results`.
- `PrintPCSFloat` -> `Session::print_pcs_float`.
- `PrintPCSEncoded` -> `Session::print_pcs_encoded`.
- Helpers ported from the same file: `SWITCH_SPEC`, `SetRange` (via `Ranges`), and the named-color/device-link branching of `OpenTransforms`.

## Tests
- Unit (`cargo test --release -p lcms-std --lib cli::transicc`): 13 pass. Covers option parsing and its error texts, the verbosity order, operands, float and encoded printing (rounding, clamping, quantize), PCS lines, and `%.4f` spelling.
- Differential (`cargo test --release -p lcms-diff --test transicc_print`): 7 pass, in about 1 s.
  - `handle_switches_matches_c`: 32 argv vectors. Compares status, the exact fatal text, every parsed option, and the operands.
  - `open_transforms_and_printing_match_c`: 34 option sets (stock profiles, a named-color profile, a device link, proofing, gamut check, `-v2`/`-v3`, `-n`, failure and fatal cases). Compares the formats, spaces, PCS presence, ranges, colorant names, the `-v3` report text, and the printed output for fixed float, encoded and PCS inputs.
  - `float_print_matches_c`: proptest, 2000 cases for each of 6 option variants, including NaN, infinities, -0.0, ties and out-of-range values.
  - `encoded_print_matches_c_exhaustive`: all 65536 values, for 5 encoded layouts (8/16-bit, hex/decimal, `-n`).
  - `encoded_lab_print_matches_c`: proptest, 2000 cases, 3-channel Lab, 8-bit and 16-bit.
  - `named_color_input_matches_c`: named-color index path (`TYPE_NAMED_COLOR_INDEX`), using a generated named-color profile.
  - `fatal_text_matches_c_for_open`: the exact `[transicc fatal error]:` text for the link-profile error.
- Build: `cargo build --workspace` OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features` OK. The existing `utils_common_core` diff tests (14) and the `cli` lib tests still pass.

## FIDELITY and DIVERGENCE notes
- FIDELITY: `format_f4` prints NaN and infinity as glibc does (`-nan`, `-inf`). Darwin's printf prints `nan` for a negative NaN. The differential test drops the sign on the Rust side on macOS only. The reference platform in PLAN 8.1 is glibc.
- DIVERGENCE(transicc-core-print), all tagged in code and listed in `port/DIVERGENCES.md`:
  - Short `Value`/`Encoded` slices read as 0 (C reads past the array).
  - A channel name past the end of a colorant table is empty (C reads unset memory).
  - An unknown color space prints no channels (C's -1 loops).
  - `PrintPCSEncoded` with float transforms prints the first six 16-bit words of the double output (C is undefined). Only 16-bit sessions are compared, as in the real tool.
  - A colorant tag that is not a named-color list is treated as NULL (same decision as utils-common-core).
- Testing lesson, recorded for the harness: the C option globals survive between calls. The shim resets them before each `HandleSwitches`, and argv strings must stay alive because `cOutProf` and similar point into them.

## STUBs
- Created: none.
- Resolved: `lcms-std/src/cli/transicc.rs` (`STUB(utils-*)`).
- Un-ignored: none. No `#[ignore = "STUB(transicc-core-print)"]` existed.

## Open issues
- `transicc-bin` needs `open_transforms` for the main loop. It also needs `GetIndex`, `TakeFloatValues`, `Help`, and the `PixelInput` for the named index. `Session` exposes the fields for that.
- `transicc-core-cgats` (`TakeCGATSValues`, `PutCGATSValues`, `SetOutputDataFormat`) uses `Options::include_part` and the session's ranges and colorant names. It is not covered here.
- The reference C build for these tests is the local one. Its C library log lines (for example "File not found") are not compared, only the status.

## Review
Reviewed `HandleSwitches`, `OpenTransforms`, `PrintFloatResults`, `PrintEncodedResults`, `PrintPCSFloat`, `PrintPCSEncoded` line by line against utils/transicc/transicc.c. Branches, messages, rounding (`floor(v+.5)`, `/257.`), clamping, NULL-colorant range reset, flags and alarm codes all match. Divergences are tagged and recorded. No unsafe, no STUB markers remain. Reran: diff tests 7/7 pass, lib tests 13/13 pass. No changes needed.
