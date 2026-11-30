# wtpnt report
Files: lcms-rs/lcms-core/src/wtpnt.rs, lcms-rs/lcms-diff/tests/wtpnt.rs.
Ported (C names): cmsD50_XYZ, cmsD50_xyY (wrappers over types consts), cmsWhitePointFromTemp, isotempdata, cmsTempFromWhitePoint, ComputeChromaticAdaptation, _cmsAdaptationMatrix, _cmsAdaptMatrixToD50, _cmsBuildRGB2XYZtransferMatrix, cmsAdaptToIlluminant.
API: white_point_from_temp -> Result<CieXyY>; temp_from_white_point/adaptation_matrix/build_rgb2xyz_transfer_matrix/adapt_to_illuminant -> Option.
Tests: 4 unit tests; 7 diff tests (exhaustive integer temps 0..30000, 100k proptest each for temp, Robertson, adaptation incl. custom cone, RGB2XYZ, adapt_to_illuminant); all bit-exact, passing.
Notes: on C FALSE the C out-param may be partially written (e.g. RGB2XYZ before D50 adaptation); Rust returns None and nothing. No DIVERGENCE entries. STUBs: none created; STUB(wtpnt) header removed.

## Review
Reviewed wtpnt.rs against cmswtpnt.c line by line: all 10 functions ported with C doc lines, branches, constants, association order and tolerance check match; no STUB(wtpnt) remains; no unsafe, no_std OK (math via lcms_core::math). Diff tests (7) and unit tests (4) re-run and pass; wasm32 build OK. No changes needed. Verdict: pass.
