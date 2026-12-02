# lut-stage-clut

Files: lcms-core/src/lut/clut.rs, lcms-diff/tests/lut_clut.rs, lcms-diff/c/shim_lut.c (ref_EvaluateCLUT* wrappers), docs/port/DIVERGENCES.md.
Ported: EvaluateCLUTfloat, EvaluateCLUTfloatIn16 (pub fns `evaluate_clut_float[_in16](input, out, &Stage)`; the eval.rs dispatcher should call them),
cmsStageAllocCLut16bitGranular/16bit/Float/FloatGranular (Stage::alloc_clut_*), IdentitySampler, _cmsStageAllocIdentityCLut (Stage::alloc_identity_clut),
cmsStageSampleCLut16bit/Float (Stage::sample_clut_16bit/float), cmsSliceSpace16/Float (slice_space_16/float).
CLUTElemDup = Clone for Stage (lut-core-stages); CLutElemTypeFree = Drop.
Tests: 5 unit tests; 6 differential tests (alloc acceptance incl. overflow shapes, table, eval bits, sampling visit order/abort/INSPECT/clone independence, slice space, identity CLUT 0..=16 channels, 65536-point eval). All pass.
FIDELITY: none; float sample coordinate is (q as f64 / 65535.0) as f32 as in C.
DIVERGENCES: see docs/port/DIVERGENCES.md (lut-stage-clut).
STUBs: resolved STUB(lut-stage-clut); none created. Open: unrelated cgats build error (IncludeResolver) seen transiently from another unit.

## Review
Reviewed clut.rs line by line against cmslut.c (EvaluateCLUT*, CLUTElemDup/Free, 4 allocators, identity CLUT, 2 sampling sweeps, 2 slice-space fns): branches, visit order, quantize/float-coordinate casts, INSPECT handling, CubeSize usage and wrapping n all match C. No STUB(lut-stage-clut) left. Divergences are recorded and justified. no_std/unsafe: clean (alloc only, no unsafe). Re-ran: 6 diff tests pass, wasm32 no_std build OK, workspace builds. Transient compile errors from other units (ps2/emit.rs) were seen and cleared. No changes needed.
