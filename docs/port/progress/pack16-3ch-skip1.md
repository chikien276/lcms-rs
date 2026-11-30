# pack16-3ch-skip1 report

Files touched:
- lcms-rs/lcms-core/src/pack/pack16_3ch_skip1.rs (new, owned by this unit)
- lcms-rs/lcms-core/src/pack/mod.rs (added `pub mod pack16_3ch_skip1;`)
- lcms-rs/lcms-diff/c/shim_pack.c (appended 12 `REF_PACK(...)` wrappers in a labelled block)
- lcms-rs/lcms-diff/tests/pack16_3ch_skip1.rs (new)
- port/DIVERGENCES.md (appended section `pack16-3ch-skip1`)
- port/progress/pack16-3ch-skip1.md (this report)

Module placement: `port/units.json` lists `lcms_core::pack::pack16_fixed` for this unit. That file belongs to `pack16-4ch-6ch-lab`, so the code went into its own module `pack16_3ch_skip1`, registered in `pack/mod.rs`.

Functions ported (src/cmspack.c), all 12:
- Byte packers: `Pack3BytesAndSkip1`, `Pack3BytesAndSkip1Optimized`, `Pack3BytesAndSkip1SwapFirst`, `Pack3BytesAndSkip1SwapFirstOptimized`, `Pack3BytesAndSkip1Swap`, `Pack3BytesAndSkip1SwapOptimized`, `Pack3BytesAndSkip1SwapSwapFirst`, `Pack3BytesAndSkip1SwapSwapFirstOptimized` -> `pack3_bytes_and_skip1*` (Rust names are snake_case versions of these).
- Word packers: `Pack3WordsAndSkip1`, `Pack3WordsAndSkip1Swap`, `Pack3WordsAndSkip1SwapFirst`, `Pack3WordsAndSkip1SwapSwapFirst` -> `pack3_words_and_skip1*`.
- Structure: two const-generic helpers (`pack3_bytes_skip1::<OPT, SWAP, SKIP_FIRST>`, `pack3_words_skip1::<SWAP, SKIP_FIRST>`). Each public fn carries a `/// C:` doc line.

Padding is never written, as in C. Words are native-endian (`to_ne_bytes`). The `Optimized` variants use `w & 0xFF`.

Tests:
- Unit tests (lcms-core, `cargo test -p lcms-core --lib pack16_3ch_skip1`): 4 tests, all pass. They check hand-computed layouts, padding positions, the Optimized low-byte path and the word gaps.
- Differential tests (`cargo test -p lcms-diff --test pack16_3ch_skip1`): 24 tests, all pass, bit-exact on the return offset and on the whole buffer. Buffers are pre-filled with a pattern (or random bytes in proptest) so padding bytes are checked.
  - 12 exhaustive tests: each function over all 65536 values of channel 0 (channels 1 and 2 are bijections of it), two strides each.
  - 12 proptest tests: 100k cases each, over 16 channel slots with edge values, random pre-filled buffers, stride 0..=12.
- Runtime: the proptest set takes about 200 s in the debug test profile. The exhaustive set is fast.

Fidelity: integer and byte-only. No float arithmetic, no tolerance. `FROM_16_TO_8` comes from `crate::fixed`.

DIVERGENCE(pack16-3ch-skip1): out-of-range stores are dropped instead of written past the end of `buf` (C is UB there). The return position still advances. Recorded in port/DIVERGENCES.md. Differential tests always pass a full pixel.

STUBs: none existed for this unit (grep found no `STUB(pack16-3ch-skip1)` markers). None created or resolved.

Build checks:
- `cargo build --workspace`: finished.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: finished.

Open issues:
- The `units.json` module path (`pack::pack16_fixed`) does not match where the code lives. The orchestrator should amend the entry to `pack::pack16_3ch_skip1`.
- The Optimized variants are dead rows in the stock formatter table (cmspack-b section 4.9). They are ported for parity only. Their selection behaviour is for the `pack-registry`/`tables` unit to cover.
- The proptest set is slow in debug. Lower the case count in CI if it becomes a bottleneck.

## Review

Reviewed all 12 functions line by line against src/cmspack.c: layouts, skip positions, FROM_16_TO_8 vs `& 0xFF`, word native-endian stores and return offsets all match. Differential tests (24) re-run and pass bit-exact; wasm32 no_std build passes. DIVERGENCE entry is appropriate. No changes needed. Verdict: pass.
