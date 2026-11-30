# pack16-3ch-1ch report

Files:
- lcms-rs/lcms-core/src/pack/pack16_3ch_1ch.rs (new)
- lcms-rs/lcms-core/src/pack/mod.rs (added `pub mod pack16_3ch_1ch;`)
- lcms-rs/lcms-diff/c/shim_pack.c (appended 16 `REF_PACK` wrappers, marked pack16-3ch-1ch)
- lcms-rs/lcms-diff/tests/pack16_3ch_1ch.rs (new)
- port/DIVERGENCES.md (appended section pack16-3ch-1ch)

Placement: units.json gives module `lcms_core::pack::pack16_fixed`, but `pack16-4ch-6ch-lab` and `pack16-3ch-skip1` also claim that file. To avoid three concurrent writers, the functions live in their own file `pack/pack16_3ch_1ch.rs`. The orchestrator should reconcile units.json.

Ported (cmspack.c): Pack3Bytes, Pack3BytesOptimized, Pack3BytesSwap, Pack3BytesSwapOptimized, Pack3Words, Pack3WordsSwap, Pack3WordsBigEndian, Pack1Byte, Pack1ByteReversed, Pack1ByteSkip1, Pack1ByteSkip1SwapFirst, Pack1Word, Pack1WordReversed, Pack1WordBigEndian, Pack1WordSkip1, Pack1WordSkip1SwapFirst. Rust names are snake_case, e.g. `pack3_bytes`.

Fidelity:
- FROM_16_TO_8 via `fixed::from_16_to_8`; `REVERSE_FLAVOR_16` and `CHANGE_ENDIAN` via `pack::helpers`.
- Pack1ByteReversed reverses in the 16-bit domain before rescaling, as in C.
- *Optimized packers take `w & 0xFF` with no rescale.
- Words are written in native byte order (`to_ne_bytes`), like the C casts. Skipped padding bytes are never written.
- `stride` is ignored, as in C.

Tests:
- Unit tests (lcms-core): 6, all pass.
- Differential (lcms-diff/tests/pack16_3ch_1ch.rs): exhaustive over all 65536 w[0] values for the 8 one-channel packers, at pos 0 and 8, with a non-trivial background buffer. Plus 15 proptests of 100k cases each over random 16-channel values, random pre-filled 32-byte buffers, pos 0..=8, and random stride. Each case compares the return position and the whole buffer bit for bit.

DIVERGENCE(pack16-3ch-1ch): stores past the end of `buf` are dropped, and the returned position still advances. Same convention as pack16-4ch-6ch-lab.

STUBs: none created, none resolved. No `STUB(pack16-3ch-1ch)` markers existed in the tree, so no ignored tests needed un-ignoring.

Open issues: see the result section below.

## Review
All 16 packers checked line by line against cmspack.c: branches, channel order, skip offsets, REVERSE_FLAVOR_16 before rescale in Pack1ByteReversed, & 0xFF in Optimized variants, CHANGE_ENDIAN, native-endian word stores all match. DIVERGENCE (bounds-checked drop) is recorded. No STUB markers remain.
Run results: diff test `cargo test -p lcms-diff --test pack16_3ch_1ch` 17/17 pass (316s, slow because of 100k-case proptests); lcms-core unit tests pass; cargo build --workspace and wasm32 no_std build succeed. No fixes needed. Verdict: pass.
