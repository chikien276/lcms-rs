# samples-tools

Ported the v2 samples: `utils/samples/roundtrip.c`, `vericc.c`, `wtpt.c`, `mktiff8.c`. `icctrans.c`, `itufax.c`, `mkcmy.c`
and `mkgrayer.c` are out of scope (PLAN 6.3, 6.6). Logic lives in `lcms_std::samples`. The four binaries in
`lcms-std/examples/` are thin mains over it, so lcms-diff tests can drive the same code.

## Files touched
- `lcms-rs/lcms-std/src/samples.rs` (new): all sample logic, with unit tests.
- `lcms-rs/lcms-std/src/lib.rs`: `pub mod samples;` line.
- `lcms-rs/lcms-std/examples/{roundtrip,vericc,wtpt,mktiff8}.rs` (new).
- `lcms-rs/lcms-diff/c/shim_samples.c` (new): includes `roundtrip.c` and `mktiff8.c` unmodified (main renamed) and
  exports wrappers that run the same bodies on memory profiles.
- `lcms-rs/lcms-diff/tests/samples_tools.rs` (new).
- `port/DIVERGENCES.md`: section `samples-tools` appended.

## Functions ported (C names)
VecDist; roundtrip main (sweep, statistics, `%g` report); vericc PrintUsage and main (argument parsing, version set,
temp file rewrite); wtpt HandleSwitches, Help, ShowWhitePoint, main; mktiff8 DecodeAbTIFF, CreateStep, CreateLinear,
SetTextTags, main.

## Tests
- Unit (`cargo test --release -p lcms-std --lib samples`): 8 passed. Hand-computed distances and statistics, the
  `--r` parsing, the wtpt lines, the tiff8 link shape, and a vericc in-place rewrite on a temp file.
- Differential (`cargo test --release -p lcms-diff --test samples_tools`): 10 passed, 1 ignored.
  - VecDist vs C: 20k proptest cases, bit-exact.
  - roundtrip statistics vs C loop: 3 red planes (196,608 transforms), bit-exact on avg, max, std.
  - Exhaustive full 256^3 sweep (`#[ignore]`, nightly): passes bit-exact, 8.7 s in release.
  - mktiff8 profile bytes vs C: byte-identical.
  - vericc: versions 0..10 (proptest) plus common versions. Accept/reject parity, and byte-identical output when accepted.
  - `--r` argument value vs libc atof: 5k proptest cases, bit-exact.
  - wtpt Lab, LCh and Ssens vs C: 20k cases, bit-exact. Printed text vs C snprintf lines: 20k cases.
  - `%g` report format vs C: 5k cases.
- Smoke run of the four binaries: usage and error exits match C; output text is as expected.
- `cargo build --workspace` and the wasm32 no_std build of lcms-core pass.

## FIDELITY / DIVERGENCE
- DIVERGENCE(samples-tools): wtpt with no MediaWhitePointTag. C dereferences NULL. Rust returns an error and exits 1.
- The C samples write files (`lcmstiff8.icm`, `$$tmp.icc`). The Rust code keeps those file names and steps. The
  byte-level tests compare `save_to_vec` output, not file contents.
- vericc: C ignores save, remove and rename failures after the open. Rust does the same.
- Printf output uses `lcms_core::cfmt` (`%3.1f`, `%3.3f`, `%f`, `%g`), which is checked against C snprintf.

## STUBs
None created or resolved. `grep STUB(samples-tools)` found no markers and no ignored tests to un-ignore.

## Open issues
- The examples are native-only (std). Nothing in lcms-core changed.
- The CLAUDE.md instruction to read AGENTS.md first could not be followed: the repo has no AGENTS.md (PLAN notes the same).
- PLAN section 3 (type and trait design) was not read in full; the existing APIs were used as found.
- A concurrent unit's `cli/linkicc.rs` briefly broke the lcms-std build (`Mlu` import path). It cleared on retry and is not mine.

## Review
Reviewed samples.rs and the four examples line by line against roundtrip.c, vericc.c, wtpt.c and mktiff8.c. All
functions present with `/// C:` lines; operation order, constants and casts match C (VecDist sum order, Std formula,
`floor(a*257+0.5)` cast, step table, Ssens). The wtpt NULL-tag DIVERGENCE is recorded. No unsafe, no STUBs. Workspace
build OK; lib tests (8) and lcms-diff samples_tools (10 pass, 1 ignored) re-run and pass. No changes needed.
