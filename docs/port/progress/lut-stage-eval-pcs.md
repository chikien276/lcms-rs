# lut-stage-eval-pcs

Files: lcms-rs/lcms-core/src/lut/eval.rs (new content), lcms-rs/lcms-diff/c/shim_lut.c (+ref_EvalStage), lcms-rs/lcms-diff/tests/lut_eval_pcs.rs.

Ported (C names): EvaluateCurves, EvaluateMatrix, EvaluateLab2XYZ, EvaluateXYZ2Lab (free fns `evaluate_*(in, out, &Stage)`), _cmsStageAllocLab2XYZ, _cmsStageAllocXYZ2Lab, _cmsStageAllocLabV2ToV4curves, _cmsStageAllocLabV2ToV4, _cmsStageAllocLabV4ToV2, _cmsStageNormalize{From,To}{Lab,Xyz}Float, _cmsStageAllocLabPrelin (`Stage::alloc_*` / `Stage::normalize_*`).

Tests: 5 unit tests; 11 differential tests (bit-exact, all constructors on 2744 edge inputs + 4097 sweep, 20000-case proptests for Lab/XYZ, random matrices, random curve sets). All pass in release. Wasm build ok.

Notes: no DIVERGENCE, no FIDELITY tolerance. Lab prelin curve leak in C fixed by Drop. Stage dispatch on StageData is left to lut-pipeline (it should call these evaluate_* functions). No STUB markers existed for this unit besides the eval.rs header, now replaced.

## Review
Reviewer checked all 14 functions line by line against src/cmslut.c: branches, f64 promotion, association order, constants (65535/65280, 32768/65535, offsets), table16 formula, `implements` signatures all match. No STUB markers remain; no DIVERGENCE needed (curve leak in LabPrelin is fixed by Drop, benign). no_std ok (wasm32 build passes), no unsafe. Re-ran 11 diff tests + 5 unit tests in release: all pass. No changes required.
