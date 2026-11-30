# pack-from-float-generic report

Files: lcms-rs/lcms-core/src/pack/from_float.rs (replaced STUB), lcms-rs/lcms-diff/c/shim_pack.c (appended ref_Pack*FromFloat), lcms-rs/lcms-diff/tests/pack_from_float_generic.rs (new), port/DIVERGENCES.md (entry).

Ported: PackBytesFromFloat, PackWordsFromFloat, PackFloatsFromFloat, PackDoublesFromFloat (one shared generic body; f64 arithmetic, per-variant stride divisor, rotate quirk for SwapFirst with Extra == 0).

Tests: 2 unit tests; 9 diff tests (8 proptests x 100k cases: bytes/words/floats/doubles x chunky/planar, random flags, ink/non-ink, stride, tie/ulp-neighbour/huge/inf values; plus exhaustive k/65535 +-1ulp sweep for words and bytes). Bit-exact on return offset and whole buffer.

Notes: NaN not in corpus (PLAN/spec 4.3). Planar tests keep buffer large enough that C does not overflow. Only DIVERGENCE: nChan==0 guard.
STUBs resolved: STUB(pack-from-float-generic). Open: lcms-core lib tests transiently fail to compile in from_float_pcs.rs (another unit's test code).

## Review
Line-by-line vs cmspack.c 2958-3150: all 4 functions faithful (f64 arithmetic, Reverse, DoSwap index, ExtraFirst start, per-variant Stride divisor, wrapping u32 planar index, SwapFirst/Extra==0 memmove quirk using last computed value, return offsets). Helpers (is_ink, pixel_size with bytes==0 -> 8) match C. No STUBs remain; wasm32 no_std build OK; 2 unit + 9 diff tests pass (bit-exact). Only DIVERGENCE (nChan==0 guard) is recorded. No changes needed.
