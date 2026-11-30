# opt-prelin8
Files: lcms-rs/lcms-core/src/opt/prelin8.rs (STUB removed), lcms-rs/lcms-diff/c/shim_opt.c (appended ref_prelin8_batch), lcms-rs/lcms-diff/tests/opt_prelin8.rs (new), port/DIVERGENCES.md (appended).
Ported (src/cmsopt.c): PrelinOpt8alloc (Prelin8::alloc), Prelin8free (Drop), Prelin8dup (Clone), PrelinEval8 (Prelin8::eval16, also an OptimizedEval16 impl). Table accessor `tables()` for tests.
Fidelity: fixed-point ops use wrapping i32/u32 arithmetic with arithmetic shifts, tetrahedron test order identical to C. Tables are heap boxed slices.
Tests: opt_prelin8 diff: prelin8_matches_c (3000 proptest cases, compares X0/Y0/Z0/rx/ry/rz tables and outputs, curves/no curves, dup, 1-4 outputs, trilinear flag), exhaustive_8bit_ramps (all 256 values, grids 2..33). Both pass in release.
Builds: workspace OK; wasm32 no-default-features OK (after another unit's resample.rs transient error cleared).
DIVERGENCE: alloc returns Err for non-3-input CLUT / fewer than 3 curves (C is UB).
STUBs: none created; STUB(opt-prelin8) resolved. Open issues: none. The optimizer (opt-registry) must install via Pipeline::set_optimized(Box::new(prelin8)).

## Review
Reviewed line by line against cmsopt.c (Prelin8Data, PrelinOpt8alloc, Prelin8free/dup, PrelinEval8): casts, wrapping arithmetic, shifts, tetrahedron branch order, rounding all match. DIVERGENCE recorded. No STUBs left. Diff tests re-run in release: pass; wasm32 build OK. No changes needed.
