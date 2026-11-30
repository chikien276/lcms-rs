# gamma-parametric

Files: lcms-rs/lcms-core/src/gamma/parametric.rs, lcms-rs/lcms-diff/c/shim_gamma.c (REPLACES src/cmsgamma.c in the diff build; other gamma units append ref_ exports there), lcms-rs/lcms-diff/tests/gamma_parametric.rs.

Ported (C names): DefaultEvalParametricFn, sigmoid_base, inverted_sigmoid_base, sigmoid_factory, inverse_sigmoid_factory, IsInSet, GetParametricCurveByType (`get_parametric_curve_by_type(ctx, ty) -> Option<(ParamEval, usize)>`), DefaultCurves (`DefaultCurves` impl of `ParametricCurves`, `DEFAULT_CURVE_TYPES`), MINUS_INF/PLUS_INF consts.
Already in core-context (not redone): _cmsRegisterParametricCurvesPlugin (Context::register, newest first, cap 20, NULL data = unregister_plugins), DupPluginCurvesList / _cmsAllocCurvesPluginChunk (Context Clone).

Tests: 3 core unit tests-equivalents (2 fns), 4 diff tests: edge grid of 23 types x 256 param sets x 16 R values, 20000 random cases, sigmoid helpers, lookup over types -120..120. All bit-exact against C. Only NaN sign/payload is not compared (log of negative yields NaN of either sign; value is NaN in both).

DIVERGENCE: none. STUBs created/resolved: none (no STUB(gamma-parametric) existed).
Open: `cargo build --workspace` currently fails in cam02.rs (CieXyz/CieJCh missing), not owned by this unit. The shim file name shim_gamma.c may be shared with gamma-curve units; append, do not duplicate the include.

## Review
Reviewed parametric.rs line by line against src/cmsgamma.c (all 20 type branches, sigmoid helpers, IsInSet, GetParametricCurveByType, DefaultCurves tables, PLUS_INF/MINUS_INF as f32 consts): no discrepancies in branch structure, association order, constants, or libm usage (via lcms_core::math). abs() uses wrapping_abs (fine). no_std clean, no unsafe, no STUBs. Re-ran diff tests (4/4 pass, bit-exact) and unit tests (2/2 pass); wasm32 no_std build succeeds. No changes needed.
