# test-alpha-fixed

Ported testbed/alpha_test.c premul functions (8 fns) into lcms_core::alpha_ref (doc-hidden); tests in lcms-core/tests/alpha_fixed.rs (6) and lcms-diff/tests/alpha_fixed.rs (5, 1 ignored 2^32 sweep). No DIVERGENCE, no STUBs.

## Review
Line-by-line check against testbed/alpha_test.c: all 8 functions faithful (u32 wrapping arithmetic, clamps, libm::round, to_fixed_domain reuse). Diff tests are bit-exact against the C shim, exhaustive for 8-bit; lcms-core golden stdout test passes. Release tests pass, wasm32 no_std build ok. Report file was missing and was written by the reviewer. No code changes needed.
