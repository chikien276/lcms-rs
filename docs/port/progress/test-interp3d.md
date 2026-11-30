# test-interp3d

Files: lcms-rs/lcms-core/tests/interp3d.rs (new), lcms-rs/lcms-diff/tests/testbed_interp3d.rs (new), this report.

Ported (testcms2.c 1160-1536): Check3DinterpolationFloatTetrahedral/FloatTrilinear/Tetrahedral16/Trilinear16 (diagonal sweep, 65535 points),
ExaustiveCheck3DinterpolationFloatTetrahedral/FloatTrilinear, ExhaustiveCheck3DinterpolationTetrahedral16/Trilinear16 (255^3, #[ignore]).
Uses common harness (is_good_fixed15_16 / is_good_word, max_err reset), InterpParams::new_uniform + eval16/eval_f32.

Tests: lcms-core interp3d: 4 pass + 4 exhaustive pass with --include-ignored (0.3 s release).
lcms-diff testbed_interp3d: 6 pass (diagonal x4 kernels, stride-5 grid, full 255^3 grid ignored test also passes), bit-exact vs C via existing ref_eval16 / ref_eval_float shims.

No STUB(test-interp3d) existed; no DIVERGENCE; no new shims.
Open issue: other unit's cgats/types.rs briefly failed to compile (IncludeResolver) mid-run; resolved by itself, not ours.

## Review

Reviewed against testcms2.c 1160-1536. All 8 checks ported with identical tables, loops, flags and f32 arithmetic. Fixed: IsGoodFixed15_16/IsGoodWord argument order (C passes Out as "in", In as "out"; only affects failure messages). Diff tests bit-exact vs C shims; all pass (core 8 incl. ignored, diff 5 + 1 ignored). No STUBs, no DIVERGENCE.
