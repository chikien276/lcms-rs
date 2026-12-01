# test-float-xform-curves

C: `testbed/testcms2.c` 7607-7961, 8685-8812.

## Files
- `lcms-rs/lcms-core/tests/common/float_xform.rs` (builders: identity_matrix_profile, create_rgb_gamma, straight_line, rec709, curve builders; registered in common/mod.rs)
- `lcms-rs/lcms-core/tests/float_xform_curves.rs`
- `lcms-rs/lcms-diff/tests/testbed_float_xform_curves.rs` (public C API only, no shim needed)

## Ported
IdentityMatrixProfile, CheckFloatXYZ, ChecksRGB2LabFLT, Rec709, CheckParametricRec709, StraightLine, TestCurve, CheckFloatSamples, CheckFloatSegments, Check_OkLab, Check_OkLab2, createRgbGamma, CheckGammaSpaceDetection.

## Tests
- core: 8 pass. diff: 8 pass, bit-exact vs C (transforms on ramps/randoms, curves on testbed grid + dense ramp + NaN/extremes, gamma detection incl. accumulating 0.1 loop).

## Notes
- Check_OkLab is smoke in C; the port asserts round trip (1e-4) only for the in-gamut points (D50, last). Primaries clip in C as well (diff test confirms bit-equality).
- TestCurve returns at the first failing point (C continues, returns 0 at end); same pass/fail outcome.
- No DIVERGENCE. No STUB(test-float-xform-curves) markers existed.
- Open: `cargo build --workspace` currently fails in lcms-std (other units' in-progress cli files, 4 E0308), not related.

## Review
Reviewed all 13 functions line by line against testcms2.c 7607-7961 and 8685-8812: branches, float/double promotion (StraightLine, segment x computation, loop accumulation of 0.1), flags, intents and formats match. No STUB markers. No unsafe, no divergences needed. Core tests (8) and diff tests (8, bit-exact vs C) pass in release; lcms-core wasm32 no_std build passes. No changes required.
