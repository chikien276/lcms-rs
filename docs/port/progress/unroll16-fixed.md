# unroll16-fixed report

## Files
- `lcms-rs/lcms-core/src/pack/unroll16.rs`: replaced the STUB marker with the 31 fixed-layout unrollers and 7 unit tests.
- `lcms-rs/lcms-diff/c/shim_pack.c`: appended `REF_UNROLL_FIXED(...)` wrappers, one `ref_<Name>` per C function. No existing lines changed.
- `lcms-rs/lcms-diff/tests/unroll16_fixed.rs`: new differential test file (4 tests).
- `port/DIVERGENCES.md`: appended an `unroll16-fixed` section (1 entry).
- `port/progress/unroll16-fixed.md`: this report.
- Not touched: `pack/mod.rs` (already declares `pub mod unroll16;`), the C sources, `units.json`, `PLAN.md`.

## C functions ported (src/cmspack.c, 31 total, matching units.json)
- 8-bit: `Unroll4Bytes`, `Unroll4BytesReverse`, `Unroll4BytesSwapFirst`, `Unroll4BytesSwap`, `Unroll4BytesSwapSwapFirst`,
  `Unroll3Bytes`, `Unroll3BytesSkip1Swap`, `Unroll3BytesSkip1SwapSwapFirst`, `Unroll3BytesSkip1SwapFirst`, `Unroll3BytesSwap`,
  `UnrollLabV2_8`, `UnrollALabV2_8`, `UnrollLabV2_16`, `Unroll2Bytes`, `Unroll1Byte`, `Unroll1ByteSkip1`, `Unroll1ByteSkip2`,
  `Unroll1ByteReversed`.
- 16-bit: `Unroll4Words`, `Unroll4WordsReverse`, `Unroll4WordsSwapFirst`, `Unroll4WordsSwap`, `Unroll4WordsSwapSwapFirst`,
  `Unroll3Words`, `Unroll3WordsSwap`, `Unroll3WordsSkip1Swap`, `Unroll3WordsSkip1SwapFirst`, `Unroll1Word`, `Unroll1WordReversed`,
  `Unroll1WordSkip3`, `Unroll2Words`.
- Rust names are snake_case without the prefix (`Unroll4BytesSwapFirst` becomes `unroll4_bytes_swap_first`, `UnrollLabV2_8` becomes
  `unroll_lab_v2_8`, `UnrollALabV2_8` becomes `unroll_alab_v2_8`). Every fn has a `/// C:` doc line.
- Each fn has the `Unroll16` signature from `lcms_core::format` (`fn(&TransformInfo, &mut [u16;16], &[u8], pos, stride) -> usize`).
  `info` and `stride` are unused, as in C. `pos` is a byte offset and the return value is the byte offset of the next pixel.
- Helpers used: `fixed::from_8_to_16`, `pack::helpers::{fom_lab_v2_to_lab_v4, reverse_flavor_8, reverse_flavor_16}`.
- 16-bit words are read with `u16::from_ne_bytes`, matching the C casts `*(cmsUInt16Number*)accum`.
- Only the channels C writes are touched. Other entries of `w` keep their values.

## Tests
- Unit tests (`cargo test -p lcms-core --lib pack::unroll16`): 7 pass. They check hand-computed values for each channel order,
  the Lab V2 expansion, gray replication, native-endian words with flavor reversal, position handling, and the out-of-range read fallback.
- Differential tests (`cargo test -p lcms-diff --test unroll16_fixed`): 4 pass in about 3 s.
  - `two_byte_functions_exhaustive`: exhaustive over 2^16 values (both byte orders) for `Unroll2Bytes`, `Unroll1Byte*`, `Unroll1Word*`, `Unroll1WordSkip3`.
  - `gray_byte_functions_exhaustive`: all 256 byte values at positions 0..2 for the gray byte unrollers.
  - `fixed_unrollers_match_c`: proptest, 10^5 cases, random pixels at random positions 0..=5, for all 31 functions.
  - `edge_values_match_c`: all 8^4 combinations of edge bytes (0, 1, 0x7f, 0x80, 0xfe, 0xff, 0x40, 0xc0) and their complements, at positions 0 and 3.
  - Each case compares the 16 working values bit for bit, including a non-zero sentinel that catches stray writes, and compares the returned position.
- Un-ignored tests: none. No `#[ignore = "STUB(unroll16-fixed)"]` tests existed in the tree.
- `cargo build --workspace`: OK.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `rustfmt --check` on both my Rust files: clean. `cargo clippy -p lcms-core`: no warnings in `pack/unroll16.rs`.
- Coverage note: the 3-byte, 4-byte and 6-byte functions use proptest rather than exhaustive search, because their domains exceed 2^16.

## FIDELITY / DIVERGENCE
- FIDELITY: none. All outputs are bit-exact against C on every input tested.
- DIVERGENCE(unroll16-fixed) D10 (documented in `port/DIVERGENCES.md`): a read past the end of `buf` returns 0 for the missing bytes.
  C reads out of bounds there (UB). Rust never panics. For full pixels the output is identical, and the diff tests always pass full pixels.

## STUBs
- Created: none.
- Resolved: `lcms-core/src/pack/unroll16.rs` (`STUB(unroll16-fixed)` removed).

## Open issues
- The concurrent `pack/unroll_float.rs` edit (another unit) briefly broke `lcms-core` with `E0603` on `crate::format::MAX_CHANNELS`. It resolved on its own. I did not touch that file.
- Clippy reports warnings in `pack/unroll16_generic.rs` (another unit's file). Not mine.
- Consumers (cmspack-b formatter tables) must pick these functions up by their Rust names above. No registry row was added, because this unit does not own the table.

## Review
- Compared all 31 Rust functions line by line against src/cmspack.c: channel indices, skips, advance counts, reverse/Lab V2 helpers all match. /// C: docs present, no STUB markers remain.
- Numeric fidelity: only from_8_to_16, reverse_flavor_*, fom_lab_v2_to_lab_v4 helpers used; native-endian words as in C. No_std/unsafe clean.
- DIVERGENCE(unroll16-fixed) (OOB reads give 0) is recorded in DIVERGENCES.md and acceptable.
- Re-ran: 11 lib tests and 4 diff tests pass; wasm32 no_std build OK. No changes needed. Verdict: pass.
