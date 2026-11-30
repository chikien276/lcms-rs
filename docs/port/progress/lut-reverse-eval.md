# lut-reverse-eval
Files: lcms-rs/lcms-core/src/lut/reverse.rs; lcms-rs/lcms-diff/tests/lut_reverse.rs.
Ported: IncDelta, EuclideanDistance, cmsPipelineEvalReverseFloat (Pipeline::eval_reverse_f32).
Fidelity: threshold 1.0-0.001f in f64; f32 accumulation + sqrtf; Jacobian f32 div widened to f64; Mat3::solve; x -= (f32)delta. Hint copied before Result written. FALSE on singular Jacobian.
Tests: 4 diff tests (random 3->3/4->3 with/without hint, singular, bad channels, identity), all bit-exact, pass in release.
STUB resolved: STUB(lut-reverse-eval). No divergences. wasm32 no_std build OK.

## Review
Reviewed reverse.rs line by line against cmslut.c (IncDelta, EuclideanDistance, cmsPipelineEvalReverseFloat): all branches, f32/f64 intermediates, clipping, hint copy and Mat3::solve usage match. No STUB markers remain. 4 diff tests pass in release; wasm32 no_std build OK. No changes needed.
