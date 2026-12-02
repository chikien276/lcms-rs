# lut-core-stages

Files: lcms-core/src/lut/stage.rs, lcms-diff/tests/lut_stage.rs, docs/port/DIVERGENCES.md.
Ported: _cmsStageAllocPlaceholder, EvaluateIdentity, cmsStageAllocIdentity, cmsStageAllocToneCurves,
_cmsStageAllocIdentityCurves, cmsStageAllocMatrix, _cmsStageClipNegatives, Clipper, CubeSize,
cmsPipelineCheckAndRetreiveStages, _cmsStageGetPtrToCurveSet, getters, cmsStageDup (Clone), Free (Drop).
Tests: 16 pass + 2 ignored (STUB(gamma-curve)) in lcms-core; 4 differential tests pass.
Divergences: see docs/port/DIVERGENCES.md (channel cap 128, short slices Err, cube_size OOB b -> 0).
Open: Pipeline::check_and_retrieve should delegate to check_and_retrieve_stages; wasm32 target not installed.

## Review
Reviewed line by line against src/cmslut.c. Matrix overflow checks, CubeSize, Clipper (ternary, NaN/-0 passthrough),
identity, dup semantics all match C. No numeric/unsafe/no_std issues. Tests run: all pass. No fixes needed.
