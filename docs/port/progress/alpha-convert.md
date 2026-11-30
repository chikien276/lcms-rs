# alpha-convert report

## Files
- `lcms-rs/lcms-core/src/alpha/convert.rs` (replaces `STUB(alpha-convert)`): converters, `formatter_pos`, the 6x6 table, `get_formatter_alpha`, unit tests.
- `lcms-rs/lcms-core/src/alpha/mod.rs`: module root. Adds the nine quantizer declarations with `todo!("STUB(alpha-quantize-extra)")` bodies (`from_flt_to_8`, `from_flt_to_16`, `from_flt_to_16se`, `from_hlf_to_8/16/16se`, `from_dbl_to_8/16/16se`), because the table references them. Owner: alpha-quantize-extra.
- `lcms-rs/lcms-diff/c/shim_alpha.c` (new): replaces `src/cmsalpha.c` in the build. Exports `ref_formatter_pos` and `ref_alpha_convert` (looks up `_cmsGetFormatterAlpha` with a NULL context and runs the result). alpha-quantize-extra adds its exports here.
- `lcms-rs/lcms-diff/tests/alpha_convert.rs` (new): differential tests.
- `port/DIVERGENCES.md`: appended the `alpha-convert` section.

## Functions ported (C names)
- `copy8`, `copy16`, `copy32`, `copy64` -> `copy8`, `copy16`, `copy32`, `copy64` (`copy_n::<N>` helper, `first_chunk` based).
- `from8to16`, `from8to16SE`, `from8toFLT`, `from8toDBL`, `from8toHLF` -> `from8_to_16`, `from8_to_16se`, `from8_to_flt`, `from8_to_dbl`, `from8_to_hlf`.
- `from16to8`, `from16SEto8`, `from16to16`, `from16toFLT`, `from16SEtoFLT`, `from16toDBL`, `from16SEtoDBL`, `from16toHLF`, `from16SEtoHLF` -> `from16_to_8`, `from16se_to_8`, `from16_to_16`, `from16_to_flt`, `from16se_to_flt`, `from16_to_dbl`, `from16se_to_dbl`, `from16_to_hlf`, `from16se_to_hlf`.
- `fromFLTtoDBL`, `fromFLTtoHLF`, `fromHLFtoFLT`, `fromHLFtoDBL`, `fromDBLtoFLT`, `fromDBLtoHLF` -> `from_flt_to_dbl`, `from_flt_to_hlf`, `from_hlf_to_flt`, `from_hlf_to_dbl`, `from_dbl_to_flt`, `from_dbl_to_hlf`.
- `FormatterPos` -> `formatter_pos(PixelFormat) -> Option<usize>` (`None` is C's -1).
- `_cmsGetFormatterAlpha` -> `get_formatter_alpha(&Context, in, out) -> Result<FormatterAlphaFn, Error>`. Unknown width signals `UnknownExtension` through `signal_error` and returns `Err`.
- `FormattersAlpha[6][6]` -> `static FORMATTERS_ALPHA: [[FormatterAlphaFn; 6]; 6]` (fn pointers, the same layout as C).
- `cmsFormatterAlphaFn` -> `pub type FormatterAlphaFn = fn(dst: &mut [u8], src: &[u8])`.
- Not in this unit: the quantizers (alpha-quantize-extra), `_cmsQuickSaturateByte`, `trueBytesSize`, `ComputeIncrements*`, `_cmsHandleExtraChannels`.

## Fidelity
- Native byte order (`from_ne_bytes`/`to_ne_bytes`), as the C `void*` casts give. `CHANGE_ENDIAN` is `swap_bytes`.
- f32 and f64 division and widening are written with the C promotions: `(n as f32) / 255.0f32`, `(n as f64) / 65535.0`, `n as f32` for DBL to FLT.
- `_cmsFloat2Half` / `_cmsHalf2Float` come from `lcms_core::half` (truncating, bit-exact). `FROM_8_TO_16` and `FROM_16_TO_8` come from `lcms_core::fixed`.
- No FIDELITY tolerances. Every comparison is bit exact.

## Tests
- Unit (lcms-core, `cargo test -p lcms-core alpha`): 8 passed. Covers the format position table, rejection of unknown widths, copy width, short-slice no-op, hand-computed 8/16/float/half values, and table dispatch.
- Differential (lcms-diff, `cargo test -p lcms-diff --test alpha_convert`): 10 passed, 1.1 s in debug.
  - `formatter_pos` vs C: all bytes x float x endian combinations, and 100k random u32 words.
  - Table lookup success vs C: every width combination (8 x 2 x 2 for input and output).
  - Exhaustive: all 256 8-bit values (6 pairs), all 65536 16-bit values (16 and 16SE rows), all 65536 half bit patterns (HLF row). Each is run through every non-quantizer pair.
  - Float and double sources: an edge list (zeros, infinities, NaNs including signalling, subnormals, rounding boundaries) and 100k proptest cases of arbitrary bit patterns each.
  - Every check compares the full 8-byte destination (pre-filled 0xAA), so writes past the output width are caught.
- Quantizer pairs (9 table entries) are skipped in the differential tests. They are owned by alpha-quantize-extra.
- No test was ignored, and there was no `#[ignore = "STUB(alpha-convert)"]` to un-ignore (none existed in the tree).

## Checks
- `cargo build --workspace`: OK.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `rustfmt --check` on the three files: clean.
- `cargo clippy -p lcms-core -p lcms-diff --all-targets`: no findings in the alpha files.

## FIDELITY / DIVERGENCE
- DIVERGENCE(alpha-convert) 1: a slice shorter than the sample width is a no-op. C reads or writes past the buffer there. Recorded in `port/DIVERGENCES.md`.
- No other divergence. Full-width inputs match C bit for bit.

## STUBs
- Created: `alpha::{from_flt_to_8, from_flt_to_16, from_flt_to_16se, from_hlf_to_8, from_hlf_to_16, from_hlf_to_16se, from_dbl_to_8, from_dbl_to_16, from_dbl_to_16se}` in `alpha/mod.rs`, owner alpha-quantize-extra. They panic if called before that unit lands. The table builds fine.
- Resolved: `STUB(alpha-convert)` in `alpha/convert.rs`.

## Open issues
- The `alpha/mod.rs` doc still says `STUB(alpha-quantize-extra)` on the module root. alpha-quantize-extra should replace those stubs and that comment.
- `lcms_core::alpha::convert` is the only module in `alpha` that exists so far. `_cmsHandleExtraChannels` needs `get_formatter_alpha` and the quantizers.

## Review
- Reviewer read convert.rs line by line against src/cmsalpha.c: all 26 listed functions, the 6x6 table and FormatterPos/_cmsGetFormatterAlpha match (integer promotions, f32 vs f64 division, CHANGE_ENDIAN, half branch enabled). Doc lines present, no STUB(alpha-convert) left.
- Quantizer stubs in alpha/mod.rs are correctly owned by alpha-quantize-extra. Divergence entry present in DIVERGENCES.md.
- Re-ran unit tests, 10 differential tests and the wasm32 no_std build: all pass. No fixes needed.
