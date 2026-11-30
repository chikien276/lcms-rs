# gamma-reverse-analysis
Files: lcms-rs/lcms-core/src/gamma/reverse.rs, lcms-rs/lcms-diff/tests/gamma_reverse.rs, port/DIVERGENCES.md (append).
Ported: cmsIsToneCurveLinear, cmsIsToneCurveMonotonic, cmsIsToneCurveDescending, cmsEstimateGamma, GetInterval, cmsReverseToneCurveEx, cmsReverseToneCurve, cmsJoinToneCurve (as is_linear, is_monotonic, is_descending, estimate_gamma, reverse_ex, reverse, join).
Tests: 2 unit tests; 6 differential tests (all analytic types, crafted/random/monotonic tables, joins, linear-threshold edges, n in {0,1,2,3,...,4096}), bit-exact vs C. All pass (release).
Fidelity: stale loop-carried a/b kept; f64/f32 order as in C; n==1 gives NaN y as in C; n==0 or >32760 -> Err (C NULL).
Divergence: is_descending on empty table -> false.
STUBs resolved: 3 (reverse, reverse_ex, join). Created: none.

## Review
Reviewed line by line against cmsgamma.c: all 8 functions faithful (f64/f32 order, stale a/b, unsigned n-1 wraparound, GetInterval both scan directions). No STUB markers remain. Diff tests (6) and unit tests pass in release; wasm32 build OK. No changes needed. Verdict: pass.
