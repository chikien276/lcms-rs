# opt-resample

Files: lcms-rs/lcms-core/src/opt/resample.rs (added optimize_by_resampling, restore_stages, build_resample_eval, 1 unit test); lcms-rs/lcms-core/src/opt/mod.rs (builtin_resampling now calls it; STUB(opt-resample) removed; force_clut_runs_resampling un-ignored); lcms-rs/lcms-diff/c/shim_opt.c (ref_OptimizeByResampling); lcms-rs/lcms-diff/tests/opt_resample_full.rs (new); port/DIVERGENCES.md.

Ported (src/cmsopt.c): OptimizeByResampling.

Tests: 1 core unit test + 5 diff tests (proptest 2500 cases over 1/3/4 channel pipelines, grid 2..5, optional pre/post curves, flags PRE/POST/NOWHITE/FORCE_CLUT/LOWRES, intents 0/1/3, 8/16-bit, Lab; plus float/unknown format rejection, Lab16 refusal, curve+white-fixup scenario, empty pipeline). Compares result, flags, stage count, CLUT table and eval16 outputs bit for bit. All pass in release.

DIVERGENCE: evaluator rebuilt after FixWhiteMisalignment (Arc tables); see DIVERGENCES.md. No FIDELITY exceptions.

STUBs resolved: STUB(opt-resample). Created: none.
Open issues: none. Transient shim_xform.c compile error from another unit appeared once and cleared.

## Review

Reviewed against src/cmsopt.c OptimizeByResampling: all branches match (float reject, colorspace check, empty LUT 2 points, Lab16 refusal, pre/post keep with linear check, sampling, error restore, evaluator selection, absolute-colorimetric NOWHITE, white fixup). Documented Arc DIVERGENCE is sound. No STUBs left. Diff tests (5) and build/wasm verified passing in release. No changes needed.
