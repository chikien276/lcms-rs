# test-gray-simple-xforms

Files: lcms-core/tests/common/gray_simple_xforms.rs, lcms-core/tests/gray_simple_xforms.rs, lcms-diff/c/shim_gray_simple_xforms.c, lcms-diff/tests/testbed_gray_simple_xforms.rs, one mod line in tests/common/mod.rs.
Ported: CheckGray, CheckInputGray, CheckLabInputGray, CheckOutGray, CheckOutputGray, CheckLabOutputGray, CheckV4gamma, CheckFloatNULLxform, CheckRemoveTag, CheckPlanar8opt, CheckPlanarFloat2int, CheckProofingIntersection, CheckProofingXFORMFloat, CheckProofingXFORM16, CheckGamutCheck, CheckGamutCheckFloats.
Tests: core 18 pass, diff 9 pass. No STUBs, no DIVERGENCEs.
Notes: C CheckGamutCheckFloats cannot fail (Fail() result ignored); Rust returns Err. CheckV4gamma saves to memory rather than file. NULL-transform check passes placeholder profiles.

## Review
Reviewed all 16 functions have /// C: docs, no STUB markers, no unsafe in core tests (unsafe only FFI in the diff harness). Ran core and diff tests in release: all pass. Workspace and wasm32 no_std builds OK. No changes needed.
