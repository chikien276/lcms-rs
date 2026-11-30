# opt-resample-support

Files: lcms-rs/lcms-core/src/opt/resample.rs (STUB(opt-resample) placeholder replaced); lcms-rs/lcms-diff/c/shim_opt.c (appended section: ref_XFormSampler16_batch, ref_FixWhiteMisalignment, ref_PatchLUT, ref_WhitesAreEqual, ref_SlopeLimiting); lcms-rs/lcms-diff/tests/opt_resample.rs (new); port/DIVERGENCES.md (appended).

Ported (src/cmsopt.c): XFormSampler16 (xform_sampler16), PatchLUT (patch_lut), WhitesAreEqual (whites_are_equal), FixWhiteMisalignment (fix_white_misalignment, takes &Context for the curve reversal), SlopeLimiting (slope_limiting), PRELINEARIZATION_POINTS const.

Fidelity: input `(f64 / 65535.0) as f32`, output `f32 as f64 * 65535.0` then quick_saturate_word; PatchLUT uses f64 exact-node test; SlopeLimiting keeps mixed int/f64 arithmetic; stage pattern order 3,2(pre,clut),2(clut,post),1; PatchLUT failure ignored.

Tests: lcms-core unit 2; lcms-diff opt_resample 8 tests (xform sampler 3000 cases, fix_white 3000, patch_lut 3000, whites_are_equal 3000 + exhaustive 6x65536, slope_limiting 3000 + all lengths 2..3000 asc/desc, fixed scum-dot case). All pass in release, bit-exact.

Verification: cargo build --workspace OK; wasm32 no-default-features build OK. (Transient failures in other units' files cgats/cube.rs and virt/rgb.rs appeared mid-run and cleared.)

STUBs: none created; the stub placeholder in resample.rs is replaced (marker was STUB(opt-resample), no STUB(opt-resample-support) existed; opt-resample unit will add the optimizers to the same file).

Open issues: the opt-resample unit must patch the CLUT stage before building any evaluator that shares its table Arc (PLAN D5), or FixWhite on an already-optimized pipeline will un-share the table and the evaluator will not see the patch.

## Review

Reviewed resample.rs line by line against cmsopt.c (XFormSampler16, PatchLUT, WhitesAreEqual, FixWhiteMisalignment, SlopeLimiting). Numeric fidelity (f64 division then f32 cast, f32 to f64 product, int promotion in abs, mixed int/f64 slope math) matches C. DIVERGENCE is recorded. Diff tests (8) pass in release, wasm32 build OK. No STUB(opt-resample-support) markers remain. No changes needed.
