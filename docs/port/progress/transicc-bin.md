# transicc-bin

Unit: the `transicc` command-line tool, `utils/transicc/transicc.c` functions `Help`, `GetLine`, `GetIndex`, `TakeFloatValues`, `OpenCGATSFiles` and `main`. Module `lcms_std::cli::transicc::run`, binary `lcms-std/src/bin/transicc.rs`.

## Files touched
- `lcms-rs/lcms-std/src/cli/transicc/run.rs` (new): the tool. `run(argv, stdin, stdin_is_tty, out, err) -> i32`, `write_help`, the stdin token reader (`Io::scan_token`, `Io::get_line`), `get_index`, `take_float_values`, `open_cgats_files`, `execute`, and 12 unit tests.
- `lcms-rs/lcms-std/src/bin/transicc.rs` (new): the binary. Reads argv, stdin (with its terminal flag) and the standard streams, and calls `run`.
- `lcms-rs/lcms-std/src/cli/transicc.rs`: one line, `pub mod run;`. Nothing else changed in that file.
- `lcms-rs/lcms-diff/c/shim_transicc_bin.c` (new): includes `vprf.c`, `xgetopt.c` and `transicc.c` in one TU, renames every non-static symbol with `tbin_`, runs the tool's own `main` (`tbin_run`), replaces `scanf`, `feof` and `isatty` for stdin, and captures stdout and stderr.
- `lcms-rs/lcms-diff/tests/transicc_bin.rs` (new): differential tests (34, including one proptest of 300 cases).
- `port/DIVERGENCES.md`: section `## transicc-bin` appended.
- `port/progress/transicc-bin.md`: this report.

No git command was run. No other unit's file was edited beyond the `pub mod run;` line.

## Functions ported (C names)
- `Help` -> `write_help`. It writes the help text, `PrintBuiltins` and `PrintRenderingIntents` (from utils-common-core) to stderr.
- `GetLine` -> `Io::get_line` with `Io::scan_token`, which reproduce `scanf("%4095s")`. Whitespace is skipped. At most 4095 bytes are taken, and the rest of a longer token stays in the input. The first letter `q` or `Q` quits. End of input quits. Both give status 0, and `Done.` is printed only on a terminal.
- `GetIndex` -> `get_index`. The prompt is `Color index (0..max)? `. The index is checked against `max`, the color's prefix, name and suffix go to stdout, and the index is returned as `u16`. With no named-color list it returns 0 without reading.
- `TakeFloatValues` -> `take_float_values`. It reads one token per channel, uses the colorant names or `Channel #n`, sets the range to 1 in the NULL-colorant branch, and divides by the input range. The named-color branch returns an index.
- `OpenCGATSFiles` -> `open_cgats_files`. It loads the input (`NUMBER_OF_SETS` gives the patch count), prepares the output table for two operands, and is fatal for more than two. A missing file logs `File '...' not found` through the sink, as `IsMyFile` does, before the fatal line.
- `main` -> `execute` and `run`. The banner is printed first, then `argc == 1` gives help. `HandleSwitches` and `OpenTransforms` are reused from transicc-core-print and transicc-core-cgats. The loop follows C: CGATS patches, or stdin until EOF. The transform runs in float or 16-bit mode, and the result goes to the CGATS output or is printed with the PCS line. The output table is saved at the end, and its result is ignored as in C. The process status is 0, or 1 for the fatal and open failures.

## Tests
- Unit, `cargo test --release -p lcms-std --lib cli::transicc`: 33 pass. 12 of them are in `run.rs`: the scanner (white space, EOF flag, the 4095-byte cap), help and banner, no arguments, unknown option, quit token, identity conversion, partial pixel, more-than-two operands, missing CGATS input, and the input-buffer layout.
- Differential, `cargo test --release -p lcms-diff --test transicc_bin`: 34 pass, in about 0.25 s.
  - Switches and help: no arguments, `--help`, unknown switch, bad `-v`/`-c`/`-m`.
  - Stdin float paths: identity, terse, `-v0`, `-v2` with PCS lines, bounded and quantized Lab to sRGB, Gray output, `-b`, `-d`/`-t`, `-c0..3`, proofing with `-g`, and `-l` with a profile that is not a device link (`Use -l flag` path).
  - Encoded paths: 8-bit and 16-bit, hex and decimal, with PCS lines.
  - Input edge cases: `q` and `Q` tokens, end of input mid-pixel, non-numeric tokens, a token of more than 4095 bytes.
  - Named colors: index from stdin, `-v2`, `-e -x`, out of range, `q`.
  - CGATS: RGB to Lab, quantize, Lab to RGB bounded, RGB to Gray, named-color input, no `SAMPLE_ID`, three operands, missing file. Each case compares the output table bytes written by C and by Rust.
  - Random stdin: proptest over 8 option sets, 300 cases.
- Build: `cargo build --workspace` OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features` OK. Neighbouring suites pass: `transicc_print` 7/7, `transicc_cgats` 8/8, `utils_std_support` 9/9, `lcms-std` cli lib tests 57/57.
- `rustfmt --check` is clean on the new files. Clippy reports nothing for them.
- The binary was run by hand: a pipe with `q`, a missing profile, and the help path.

## FIDELITY and DIVERGENCE notes
- DIVERGENCE(transicc-bin), tagged in `run.rs` and listed in `port/DIVERGENCES.md`:
  - A negative named-color index is a fatal `out of range` error. C reads uninitialised name text.
  - An unknown input color space reads no channels. C writes past the input array.
  - `-e` with a CGATS output writes zeros for the float values. C writes uninitialised memory.
- FIDELITY: the terminal prompts and `Done.` depend on `stdin_is_tty`, the same as `xisatty(stdin)`. The differential runs use a non-terminal stdin on both sides.
- FIDELITY: the output file name is cut to 255 bytes (`cmsMAX_PATH - 1`) with a byte slice and then converted lossily. C cuts the same count of bytes.
- Output ordering: log lines from the library and the tool's own stderr text go through one ordered buffer, written before each stderr write. Prompts are written at once, so an interactive session shows them in time.

## STUBs
- Created: none.
- Resolved: none. No `STUB(transicc-bin)` marker existed in the tree.
- Un-ignored: none. No `#[ignore = "STUB(transicc-bin)"]` existed.

## Open issues
- Missing profile file (`-i/nonexistent.icc`): C logs `[transicc]: File '...' not found` before exiting with status 1. The Rust tool exits with status 1 but prints no log line, because the profile opener in `io.rs` (std-file-io) returns the error without signalling it. That file and `open_transforms` (transicc-core-print) belong to other units, so they were not changed. The fix is for the opener to signal `File` errors through the context, as `cmsOpenProfileFromFile` does. No differential case covers this path, for that reason.
- The `-e` plus CGATS output case has no differential test, because the C value is uninitialised memory and the bytes cannot match.

## Review

Reviewed run.rs line by line against transicc.c (Help, GetLine, GetIndex, TakeFloatValues, OpenCGATSFiles, main). All six ported, control flow matches, no STUBs, no unsafe. Divergences are recorded. Re-ran: cargo build --workspace, lcms-diff transicc_bin 34/34, lcms-std cli::transicc 33/33, wasm build OK. No changes needed. Known open issue (missing profile log line) belongs to std-file-io.
