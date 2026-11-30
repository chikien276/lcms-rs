# lut-pipeline

Files: lcms-rs/lcms-core/src/lut/pipeline.rs (implemented), lcms-rs/lcms-diff/tests/lut_pipeline.rs (new).

Ported (cmslut.c): BlessLUT, _LUTeval16, _LUTevalFloat, cmsPipelineAlloc, cmsGetPipelineContextID (dropped, D11), InputChannels/OutputChannels, cmsPipelineFree (Drop), Eval16, EvalFloat, Dup, InsertStage, UnlinkStage, Cat, SetSaveAs8bitsFlag, GetPtrToFirst/LastStage, StageCount, _cmsPipelineSetOptimizationParameters (set_optimized), CheckAndRetreiveStages (delegates to stage.rs).
New API: Pipeline::{dup, input_channels, output_channels, stage_count, first_stage, last_stage, set_save_as_8bits, save_as_8bits}.

Fidelity: insert_stage keeps the stage and updates channel counts when the chain is inconsistent, returning Err (C semantics, gamut-check relies on it). Cat leaves partial state on failure. Dup drops an optimized eval whose box_clone is None. eval_f32 always uses the stage evaluator. Named-color range error inside eval is dropped (C only signals).
Stage dispatch is a private match on StageData in pipeline.rs.

Tests: 5 unit tests; 6 diff tests (lut_pipeline.rs: 3000-case proptests for build/insert/eval16/evalf bit-exact incl. inconsistent chains, unlink/dup/cat/flag, alloc limits, exhaustive 65536 empty pipeline). All pass in release; wasm32 no_std build OK.
No DIVERGENCES. STUBs resolved: all 7 in pipeline.rs. Open: eval_reverse_f32 still STUB(lut-reverse-eval) (other unit).

## Review
Reviewed pipeline.rs line by line against cmslut.c (BlessLUT, eval16/float ping-pong, alloc limits, Insert/Unlink/Cat/Dup semantics incl. partial state on failure). No defects found; no STUB(lut-pipeline) markers remain. Diff tests (6) and unit tests (5) pass in release; workspace and wasm32 no_std builds OK. Verdict: pass.
