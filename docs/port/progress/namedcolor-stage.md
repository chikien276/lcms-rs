# namedcolor-stage

Files: lcms-rs/lcms-core/src/named/stage.rs, lcms-rs/lcms-diff/tests/namedcolor_stage.rs

Ported: EvalNamedColorPCS (`eval_named_color_pcs`), EvalNamedColor (`eval_named_color`), _cmsStageAllocNamedColor
(`Stage::alloc_named_color`, stores a dup of the list in `StageData::NamedColor`), cmsGetNamedColorList
(`Transform::named_color_list`). DupNamedColorList = `Stage::clone` (already in lut/stage.rs), FreeNamedColorList = Drop.

Eval functions return `Result<()>`: out-of-range index zeroes outputs and returns `Err(Range)` (C's cmsSignalError).
Index and division follow C (f64 math, `quick_saturate_word`, f64/65535.0 then `as f32`).

Tests: 2 unit tests; 3 diff tests (all 65536 indices x pcs/colorant x cc 1,3,4,15 against C via a one-stage pipeline
and cmsPipelineEvalFloat, plus proptest). All pass. Bit-exact.

Notes/open issues:
- lut/eval.rs (lut-stage-eval-pcs) is still a stub; whoever wires the pipeline eval must dispatch NamedColor stages to
  `Stage::eval_named_color` and warn/log the Err.
- cmsGetNamedColorList is not diff-tested (needs a full transform); unit coverage only. It uses Transform.lut.stages.
- NaN input not diff-tested (C float->int is UB there). cc limited to 15 in diff tests (cmsPipelineAlloc rejects 16).
- No DIVERGENCE. No STUBs created. STUB(namedcolor-stage) resolved.

## Review
Reviewed against cmsnamed.c: all 6 functions covered (Dup = Stage::clone, Free = Drop), branches, f64 index/division, f32 narrowing match C. Diff tests (exhaustive 65536 indices, bit-exact) and unit tests pass; wasm32 no_std build OK. No changes needed. Open: pipeline eval dispatch (other unit).
