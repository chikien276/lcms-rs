# opt-join-curves
Files: lcms-rs/lcms-core/src/opt/curves.rs (STUB replaced), lcms-rs/lcms-diff/c/shim_opt.c (appended ref_join_curves), lcms-rs/lcms-diff/tests/opt_curves.rs (new), port/DIVERGENCES.md (section appended).
Ported: OptimizeByJoiningCurves -> `optimize_by_joining_curves(ctx, lut, intent, in_fmt, out_fmt, flags) -> bool` (bit-exact: float ramp of 4096 pts, quick_saturate_word, Curves16Data 256/65536, identity+NOCACHE for linear).
Tests: lcms-diff opt_curves 4 tests pass (proptest 2000 cases vs C comparing result, flags, stage count, eval16 and float eval; exhaustive 16-bit input; float-format rejection). 3 core unit tests added in curves.rs; lcms-core lib tests could not be compiled at report time because of another unit's error (`crate::pcs::end_points_by_space` unresolved).
STUBs: resolved STUB(opt-join-curves); none created.
Open: needs a `&Context` parameter (not in the Optimizer trait args as C context ID); opt-matshaper/opt-registry should pass it.

## Review
Reviewed line by line against C OptimizeByJoiningCurves: all branches present (float reject, non-curve reject, 4096-pt float ramp, quick_saturate_word, linear->identity, 8/16-bit Curves16Data, NOCACHE). No STUB markers remain. Diff tests (4) and unit tests (3) pass in release; workspace and wasm32 no_std builds pass. No fixes needed. Note: extra &Context parameter must be supplied by opt-registry.
