# test-lut-blocks

Files: lcms-rs/lcms-core/tests/lut_blocks.rs (11 tests), lcms-rs/lcms-diff/tests/lut_blocks.rs (5 diff tests).
Ported (testcms2.c 3155-3411): CheckLUTcreation, AddIdentityMatrix, AddIdentityCLUTfloat, AddIdentityCLUT16, Add3GammaCurves,
CheckFloatLUT, Check16LUT, CheckStagesLUT, CheckFullLUT, Check1StageLUT, Check2StageLUT, Check2Stage16LUT, Check3StageLUT, Check3Stage16LUT.
Check4StageLUT belongs to test-pipeline-chains. No STUBs, no DIVERGENCEs.

## Review
Compared line by line with the C: tables, loop bounds (0..65535), f32 division, double-precision rounding via lcms_core::math::floor,
short-circuit order in CheckFullLUT all match. Diff tests are exhaustive over the u16/float diagonal, bit-exact vs C, plus 5000-case proptest.
Ran with --release: 11/11 and 5/5 pass. No changes needed.
