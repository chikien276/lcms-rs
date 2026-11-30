# test-interp1d report

Files: lcms-rs/lcms-core/tests/interp1d.rs, lcms-rs/lcms-diff/tests/testbed_interp1d.rs.

Ported (C testcms2.c): BuildTable, Check1D, Check1DLERP{2,3,4,6,18}, Check1DLERP{2,3,6,18}Down, ExhaustiveCheck1DLERP, ExhaustiveCheck1DLERPDown (the last two `#[ignore]`, pass with --include-ignored in a few seconds).

Tests: core 10 pass + 2 ignored exhaustive (pass); diff 4 tests + link anchor, including all sizes 2..=4096 both directions (ignored, passes, ~2 s), bit-exact vs C Lerp16 over 65536 inputs.

Notes: table is built before InterpParams (D5, no owned table). C `_cmsComputeInterpParams` is not exported from the C archive, so the diff test uses `_cmsComputeInterpParamsEx`. No DIVERGENCE, no STUBs.

## Review

Reviewed against testbed/testcms2.c 1005-1153: all 13 functions ported faithfully (BuildTable arithmetic order, tolerances 0/1, loop ranges 10..=4096). Tests re-run in release incl. ignored: core 12 pass, diff 5 pass; wasm32 no_std build OK. No DIVERGENCE, no STUBs. No changes needed. Note: diff test reads Lerp16 at hardcoded struct offset 208 (LP64), same as existing intrp16 tests.
