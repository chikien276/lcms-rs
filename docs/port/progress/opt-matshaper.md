# opt-matshaper

Files: lcms-core/src/opt/matshaper.rs (new body), lcms-core/src/opt/mod.rs (STUB removed, DEFAULT_OPTIMIZATIONS points at matshaper::optimize_matrix_shaper, ignore removed), lcms-diff/c/shim_opt.c (ref_matshaper appended), lcms-diff/tests/opt_matshaper.rs (new), lcms-diff/tests/opt_registry.rs (un-ignored clip_chain test), docs/port/DIVERGENCES.md.

Ported: FreeMatShaper/DupMatShaper (Drop/Clone with Arc tables), MatShaperEval16, FillFirstShaper, FillSecondShaper, SetMatShaper, OptimizeMatrixShaper.

Tests: 6 unit tests; 4 diff tests (1500-case proptest over curves/matrices/offsets/formats incl. premul/float/16-bit, identity->join curves, offsets, exhaustive 256^3 for 8 and 16-bit output) bit-exact vs C. opt_registry un-ignored test passes.

Notes: return values of SetMatShaper and OptimizeByJoiningCurves ignored as in C. Divergences listed in DIVERGENCES.md. No STUBs created. Other-unit note: shim_xform.c failed to compile transiently during the run.

## Review
Reviewed matshaper.rs line by line against cmsopt.c (MatShaperEval16, FillFirstShaper, FillSecondShaper, SetMatShaper, OptimizeMatrixShaper, Free/Dup via Drop/Clone). Branches, constants, float32 intermediates, wrapping arithmetic, flags, premul and identity handling all match. No STUB markers remain; DIVERGENCES entries are accurate. Workspace build, release unit tests (6), diff tests (4, incl. exhaustive 256^3), opt_registry and wasm32 no_std build all pass. No changes needed.
