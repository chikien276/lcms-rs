# ps2-gamma-clut

Files: lcms-rs/lcms-core/src/ps2/clut.rs (replaces the stub), lcms-rs/lcms-diff/c/shim_ps2.c (appended ref_pipeline_build, ref_pipeline_free, ref_WriteCLUT, ref_EmitCIEBasedDEF), lcms-rs/lcms-diff/tests/ps2_gamma_clut.rs, port/DIVERGENCES.md (appended).

Ported (C names): Emit1Gamma (emit_1_gamma), GammaTableEquals, EmitNGamma (emit_n_gamma, takes &[ToneCurve]; C's NULL-curve early return has no equivalent), OutputValueSampler (PsSampler::sample), WriteCLUT (write_clut, takes &Stage, sweeps a clone with SAMPLER_INSPECT), EmitCIEBasedDEF (emit_cie_based_def over &Pipeline, emit_cie_based_def_stages over &[Stage]; returns Result, Err where C returns 0 or would dereference NULL).

Tests: 3 unit tests; 13 differential tests (bit-exact bytes, used space, truncation at block sizes 1/7/100/full-1/full/full+1): gamma values, linear, None, table path, random tables (3000 cases), sampled power curves (3000), EmitNGamma 3 curves with dup, WriteCLUT small grids / 33 grid wrap / FixWhite over RGB, CMYK, Gray, Lab, CMY, XYZ (unsupported, sampler aborts), 0 / random (300), EmitCIEBasedDEF variants x 5 intents plus error cases. All pass in release (about 15 s).

Fidelity: none (all exact). Divergence: see DIVERGENCES.md (end-point copy clamped to out.len()).

STUBs: none created, ps2/clut.rs STUB resolved. Note: emit_cie_based_def_stages is used by tests instead of Pipeline because Pipeline::new / insert_stage are still STUB(lut-pipeline).
Open: ps2-csa should call emit_cie_based_def and pass emit_1_gamma / emit_n_gamma closures to emit_cie_based_a / _abc. Diff test files must reference lcms_diff (a `use`) so the C library links.

## Review
Reviewed clut.rs line by line against cmsps2.c (Emit1Gamma, GammaTableEquals, EmitNGamma, OutputValueSampler, WriteCLUT, EmitCIEBasedDEF): all branches present, constants and PostScript strings verbatim, %g via fmt_g, no stubs left. Documented divergence is benign. Diff tests (13) and unit tests pass in release; wasm32 no_std build OK. No changes made. Verdict: pass.
