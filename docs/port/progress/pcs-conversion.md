# pcs-conversion

Files: lcms-rs/lcms-core/src/intents/pcs.rs, lcms-rs/lcms-diff/tests/pcs_conversion.rs, lcms-rs/lcms-diff/c/shim_cnvrt.c (appended wrappers), port/DIVERGENCES.md.

Ported: ComputeBlackPointCompensation, CHAD2Temp, Temp2CHAD, ComputeAbsoluteIntent, IsEmptyLayer, ComputeConversion, AddConversion.

API: `compute_black_point_compensation`, `chad2temp`, `temp2chad -> Option`, `compute_absolute_intent -> Option<Mat3>`, `is_empty_layer`, `compute_conversion<P: ConversionProfile>(i, &[&P], intent, bpc, state) -> Option<(Mat3, Vec3)>`, `add_conversion(&mut Pipeline, in, out, &m, &off) -> Result<()>`.
Profile-side reads go through trait `ConversionProfile`, implemented for `Profile` with todo!() bodies.

Tests: 8 diff tests (bit-exact; 20000 proptest cases each for bpc, chad2temp, temp2chad, absolute intent, empty layer; all 5x5 PCS pairs x 4 matrices for add_conversion with stage types and matrix data; compute_conversion over 10 real C profiles x intents x bpc x states) + 3 unit tests. All pass in release; wasm32 no_std build OK.

DIVERGENCE: Temp2CHAD on failed WhitePointFromTemp (C reads uninitialised data) returns failure.
Fidelity: dead store in ComputeAbsoluteIntent (adaptation 0) dropped; result identical; CHAD2Temp quirks (0.0 / -1.0) kept.

STUBs created: STUB(io1-info-whitepoint) (media_white_point, chad on Profile), STUB(bp-detect) (black point detectors on Profile) in `impl ConversionProfile for Profile`. STUBs resolved: STUB(pcs-conversion) module marker.
Open: BPC offset path not exercised via real C profiles (generated matrix-shaper profiles have zero detected black points); covered by `bpc` diff test and a mock unit test. icc-link should call `compute_conversion` once the two STUBs above are filled.

## Review
Reviewed pcs.rs line by line against cmscnvrt.c 165-487: all 7 functions ported with C: docs, association order, branches and error returns match; dead store dropped legitimately; Temp2CHAD divergence recorded. No STUB(pcs-conversion) remains; no unsafe; no_std OK. Release diff tests (8) pass, wasm32 build OK, workspace builds. No changes needed.
