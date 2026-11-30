# pack-half

Files: lcms-rs/lcms-core/src/pack/half.rs (STUB replaced), lcms-rs/lcms-diff/c/shim_pack.c (appended ref_* wrappers), lcms-rs/lcms-diff/tests/pack_half.rs.

Ported: UnrollHalfTo16, UnrollHalfToFloat, PackHalfFrom16, PackHalfFromFloat (Rust: unroll_half_to16, unroll_half_to_float, pack_half_from16, pack_half_from_float).

Tests: 1 unit test; diff tests: exhaustive 65536 half -> unroll (16 and float), exhaustive 65536 u16 -> pack16, f32 stride sweep plus edge values -> packf (all flag combos, ink/non-ink), proptest 100k for unrolls and packs with random formats/strides/buffers.

Fidelity: bit-exact; f32 intermediates kept, `(v as f64) * (maximum as f64)` with 655.35f32; Reverse quirk `maximum - v` replicated.
DIVERGENCE(pack-half): nChan==0 with Extra==0 && SwapFirst is a no-op (C UB). Not listed in DIVERGENCES.md as minor.
STUBs: none created; STUB(pack-half) resolved.
Open: registry wiring of these formatters belongs to pack-registry.

## Review
Line-by-line check vs cmspack.c (4 functions): branches, f32/f64 intermediates, Reverse quirk, u32 planar index, return positions all match. No STUB(pack-half) left. Added explicit `// DIVERGENCE(pack-half)` comments at the 3 nChan==0 guards (entry already in DIVERGENCES.md). Diff tests (release) 5/5 pass, lib tests pass, wasm32 no_std build OK. Verdict: pass (minor comment fix).
