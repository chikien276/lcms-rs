# types-lut-v4-parts

Files: lcms-rs/lcms-core/src/tagtypes/lutv4.rs (replaces STUB), lcms-rs/lcms-diff/c/shim_cmstypes.c (appended section), lcms-rs/lcms-diff/tests/types_lut_v4_parts.rs, port/DIVERGENCES.md (appended).

Ported (C names): ReadCLUT -> read_clut, ReadEmbeddedCurve -> read_embedded_curve, ReadSetOfCurves -> read_set_of_curves, WriteSetOfCurves -> write_set_of_curves, WriteCLUT -> write_clut. The C `self` handler is replaced by `&Context`.

Tests: 10 diff tests (6 proptests, 3000 cases each, plus 4 fixed-case tests), all pass in release. They are bit-exact on acceptance, stream position, decoded tables, and rewritten bytes (including truncated input, unknown precision, grid point 1, float CLUT, unknown write type, inverted/float/3-segment curves).

FIDELITY: none. DIVERGENCE: non-curve/non-CLUT stage payload returns Err (see DIVERGENCES.md). STUBs resolved: types-lut-v4-parts (lutv4.rs). Created: none.

Open issues: none. The LutAtoB/LutBtoA unit calls these with `(ctx, io, ...)` signatures; `write_clut` takes `ctx` first and `write_set_of_curves` takes `ctx, io, ty, stage`.

## Review
Reviewed lutv4.rs line by line against cmstypes.c (ReadCLUT, ReadEmbeddedCurve, ReadSetOfCurves, WriteSetOfCurves, WriteCLUT): all branches, ordering, error codes and the Sampled/parametric-type<0 curve-type selection match. Added the missing `// DIVERGENCE(types-lut-v4-parts)` code comments (entry already in DIVERGENCES.md). No STUB markers remain. Tests rerun in release: pass; wasm32 no_std build ok.
