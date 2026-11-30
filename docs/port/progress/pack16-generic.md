# pack16-generic report

Files: lcms-rs/lcms-core/src/pack/pack16_generic.rs (replaced STUB), lcms-rs/lcms-diff/c/shim_pack.c (appended ref_Pack* wrappers), lcms-rs/lcms-diff/tests/pack16_generic.rs (new).

Ported (cmspack.c): PackChunkyBytes -> pack_chunky_bytes, PackChunkyWords -> pack_chunky_words, PackPlanarBytes -> pack_planar_bytes, PackPlanarWords -> pack_planar_words.

Tests: 3 unit tests; 5 diff tests (4 proptests x 100k cases over nchan 1..8, extra 0..3, all flag bits, random pre-filled buffer and stride; plus an exhaustive flag matrix). Compare return offset and the whole buffer bit-exact. All pass.

Fidelity: premul alpha read back from output buffer, SwapFirst via copy_within, PackPlanarWords alpha read without endian swap, endian-swapped value premultiplied: all preserved. Words stored in native byte order. nChan==0 with SwapFirst is guarded (C would underflow memmove length). No DIVERGENCE entries.

STUBs: resolved STUB(pack16-generic); none created. Open issues: lcms-core transiently failed to build due to another unit's unroll_float.rs (private MAX_CHANNELS import); resolved itself.

## Review

Reviewed line by line against cmspack.c PackChunkyBytes/Words, PackPlanarBytes/Words: branches, premul alpha readback, SwapFirst memmove, return offsets all match. No STUBs left. Diff tests (5) and wasm32 no_std build pass. No changes needed. Verdict: pass.
