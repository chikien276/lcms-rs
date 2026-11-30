# ps2-writer-static

## Files touched
- `lcms-rs/lcms-core/src/ps2/emit.rs` (replaces the module stub; no STUB markers were left in it)
- `lcms-rs/lcms-diff/c/shim_ps2.c` (new). Replaces `src/cmsps2.c` in the C reference build and exports the static
  emitters and IO/profile helpers. Later ps2 units add their `ref_*` exports here.
- `lcms-rs/lcms-diff/tests/ps2_writer_static.rs` (new)
- `port/DIVERGENCES.md` (appended section `ps2-writer-static`)
- `port/progress/ps2-writer-static.md` (this report)

## Functions ported (C names)
- `Word2Byte` -> `word2byte`
- `WriteByte` -> `PsWriter::write_byte` (column state is a field of `PsWriter`)
- `RemoveCR` -> `remove_cr` (returns `Vec<u8>`, no static buffer)
- `EmitPSEscaped` -> `emit_ps_escaped`
- `EmitHeader` -> `emit_header`, `ctime_text`, `header_ascii` (the MLU ASCII read with the 255-byte cap)
- `EmitIntent` -> `emit_intent`
- `BuildColorantList` -> `build_colorant_list`
- `_cmsIOPrintf` (cmsplugin.c) -> `PsWriter::printf` (2047-byte drop, `,` -> `.`)
- `EmitWhiteBlackD50` -> `emit_white_black_d50`
- `EmitRangeCheck` -> `emit_range_check`
- `EmitLab2XYZ` -> `emit_lab2xyz`
- `EmitPQRStage` -> `emit_pqr_stage`
- `EmitXYZ2Lab` -> `emit_xyz2lab`
- `EmitCIEBasedA` -> `emit_cie_based_a`
- `EmitCIEBasedABC` -> `emit_cie_based_abc`
- Also added: `PsWriter::{new, column, reset_column}`, `MAXPSCOLS`, `PRINTF_LIMIT`

## Shape changes against the unit spec (for the csa and crd-api coders)
1. `EmitCIEBasedA` and `EmitCIEBasedABC` take the decode text as a closure, `FnOnce(&mut PsWriter)`. C calls
   `Emit1Gamma` and `EmitNGamma`, which belong to `ps2-gamma-clut`. `Emit1Gamma` calls `emit_range_check` from this
   module, so calling back would make a cycle. The caller passes `|w| emit_1_gamma(w, curve)`, or the three-curve
   equivalent for ABC. No STUB was placed in `ps2/clut.rs`.
2. `emit_pqr_stage(w, do_bpc, absolute_white: Option<&CieXyz>)`. The caller passes `Some(media white)` only for the
   absolute intent. That value must be read as `_cmsReadMediaWhitePoint` does, including the V2 display-class rule
   that returns D50.
3. `emit_header(w, title, desc_ascii, copyright_ascii, created: &DateTime)`. The caller reads the profile tags with
   `header_ascii(Option<&Mlu>)` and converts the time to the local time that C's `ctime` would show. There is no clock.
4. `PsWriter` wraps `&mut dyn IoHandler`, so the NULL and memory truncation rules come from the io handler.

## Tests
- Unit tests in `emit.rs` (14): hand-computed `Word2Byte`, column wrap at 31 bytes, escaping rules, `RemoveCR`
  truncation, `ctime` format, colorant list, intent names, header and PQR text. Result: 14 passed.
- Differential tests in `lcms-diff/tests/ps2_writer_static.rs` (19), all bit-exact against C, through memory blocks of
  sizes 1, 7, 100, full-1, full and full+1 (truncation):
  - `Word2Byte` exhaustive over 0..=65535.
  - `WriteByte` against C, with column state (512 cases).
  - `EmitPSEscaped`: all 255 non-NUL byte values, plus random strings (512 cases).
  - `RemoveCR`: random bytes up to 3000, and text with newlines, CR and commas.
  - `ctime` against C for epochs 0..2100 (256 cases), using a TZ=UTC shim.
  - `EmitHeader` with C profile texts (MLU, 330-byte inputs, CR/LF, commas) and the fixed clock (256 cases), plus an
    empty and a 600-byte case.
  - `EmitWhiteBlackD50` (random finite f64, including -0.0), `EmitIntent` (0..14 and random u32), `BuildColorantList`,
    `EmitRangeCheck`, `EmitLab2XYZ`, `EmitXYZ2Lab`.
  - `EmitPQRStage` for Bradford, BPC, and absolute (placeholder profile with a media white point tag).
  - `EmitCIEBasedA` and `EmitCIEBasedABC` (random matrices, gamma 0.5 to 2.2, equal and unequal curves). The decode
    text is the output of C `Emit1Gamma` and `EmitNGamma`.
  - NULL handler byte counts for a sequence of emitters.
- Timings: unit tests 0.00 s, differential tests about 0.2 s in release. None is `#[ignore]`.
- Build: `cargo build --workspace` OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features` OK.

## FIDELITY / DIVERGENCE notes
- DIVERGENCE(ps2-writer-static): `build_colorant_list` stops at `out.len()`. C reads past the array when `nColorant`
  exceeds it (UB). The C callers never do this.
- Not a divergence: the C global `_cmsPSActualColumn` is per writer here. C resets it at each major block start in the
  sampler (`ps2-gamma-clut` must call `reset_column` at the same points), and `WriteByte` is never reached before that
  reset. The output is therefore the same.
- Numbers use `cfmt` (`%f`, `%.3f`, `%.6f`, `%g`), which matches the host libc in the tests. Random test inputs make
  exact `%g` ties unlikely; macOS libc keeps a trailing zero on those (see the core-cfmt report).

## STUBs
- None created. None resolved. No `#[ignore = "STUB(ps2-writer-static)"]` tests existed in the tree.

## Open issues
- `ps2-gamma-clut` must provide `emit_1_gamma` / `emit_n_gamma` (or the same closure pattern) and call
  `PsWriter::reset_column` at each major block start in the sampler.
- `ps2-crd-api` must call `header_ascii`, read the media white point itself, and convert the time before calling
  `emit_header`.
- `lcms-diff/c/shim_ps2.c` replaces `src/cmsps2.c` in the reference build. Later ps2 units that need the public
  `cmsGetPostScript*` functions can call them from this shim, since the TU includes the whole file.

## Review
Reviewed emit.rs line by line against src/cmsps2.c (Word2Byte, WriteByte, RemoveCR, EmitPSEscaped, EmitHeader, EmitWhiteBlackD50, EmitRangeCheck, EmitIntent, EmitLab2XYZ, EmitPQRStage, EmitXYZ2Lab, EmitCIEBasedA/ABC, BuildColorantList). All literals and branches match; _cmsIOPrintf semantics (comma, 2047 drop) correct; transposed matrix order correct; %f/%g use cfmt. Build (workspace, wasm32 no_std), 19 diff tests and unit tests pass. No STUB markers remain. The closure shape changes are reasonable. No fixes needed.
