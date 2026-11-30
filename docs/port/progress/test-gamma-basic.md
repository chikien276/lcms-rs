# test-gamma-basic report

Files: lcms-rs/lcms-core/tests/gamma_basic.rs, lcms-rs/lcms-diff/tests/testbed_gamma_basic.rs.

Ported (testcms2.c 2428-2635): CheckGammaEstimation, CheckGammaCreation16, CheckGammaCreationFlt, CheckGammaFloat (+18/22/30), CheckGammaFloatTable (+18/22/30Table), CheckGammaWordTable (+18/22/30TableWord). Loop bounds (i < 0xffff vs <= 0xffff) kept as in C. MaxErr goes to Harness::max_err (C only prints it).

Tests: core 11 pass. Diff 1 pass: Rust vs C bit-exact cmsEvalToneCurveFloat over the check domains, eval16 exhaustive (65536), cmsEstimateGamma, and MaxErr equal bit-for-bit, for gamma 1.0/1.8/2.2/3.0 and float/word tables (1025 entries; tables generated in Rust with libm powf/pow and fed to both sides).

No DIVERGENCE, no STUBs created or resolved. Open: none.

## Review

Reviewed against testcms2.c 2428-2635: all 15 functions ported faithfully (loop bounds, f32/f64 promotions, powf/pow via lcms_core::math). Core 11 tests and the diff test pass in release; wasm32 build OK. No changes needed.
