# test-cmyk-black-preserving
Files: lcms-rs/lcms-core/tests/common/cmyk_black_preserving.rs (+ `pub mod` in common/mod.rs), lcms-core/tests/cmyk_black_preserving.rs, lcms-diff/tests/testbed_cmyk_black_preserving.rs.
Ported: CheckCMYK (as table-driven Spec), CheckCMYKRoundtrip, CheckCMYKPerceptual, CheckKOnlyBlackPreserving, CheckKPlaneBlackPreserving (CheckCMYKRelCol is #if 0 in C, skipped).
Tests: 4 unit (all pass, release); 1 diff test runs the identical sweep loops (generic over a Sweep trait) on C and Rust for all four specs and compares every CMYK f32 output, every Lab f64 and the max bit-exactly.
Notes: test1.icc/test2.icc come from embedded fixtures. K-plane spec keeps the C quirk (first loop PERCEPTUAL, second K_PLANE). No DIVERGENCE. No STUBs existed for this unit.

## Review
Reviewed against testcms2.c 6611-6855: all four active checks match (intents, CMY prefixes, lab intents, metrics, limits, K-plane first-loop quirk preserved; CheckCMYKRelCol is #if 0). Re-ran core tests (4 pass) and diff test (bit-exact C vs Rust, passes) in release. No changes needed.
