# opt-evaluators-basic

Files:
- lcms-rs/lcms-core/src/opt/eval.rs (implemented; STUB removed)
- lcms-rs/lcms-diff/c/shim_opt.c (shared with opt-simple: appended a section, nothing else touched)
- lcms-rs/lcms-diff/tests/opt_eval.rs (new)
- port/DIVERGENCES.md (appended section opt-evaluators-basic)

Ported (src/cmsopt.c): Eval16nop1D (the `None` curve slot of Prelin16), CLUTEval16 (OptEval::Clut), PrelinEval16,
PrelinOpt16alloc, PrelinOpt16free (Drop), Prelin16dup (Clone), CurvesAlloc, CurvesFree (Drop), CurvesDup (Clone),
FastEvaluateCurves8 / FastEvaluateCurves16 (Curves16Data::eval8 / eval16), FastIdentity16 (OptEval::Identity),
IsDegenerated (is_degenerated), AllCurvesAreLinear (all_curves_are_linear), OptEval enum.

API: `Lerp16Table { params: InterpParams, table: Arc<[u16]> }` (InterpParams owns no table, D5) with `from_curve`;
`Prelin16::alloc`, `Prelin16::eval16`; `Curves16Data::alloc`; `OptEval` implements `OptimizedEval16` and installs
through `Pipeline::set_optimized`. Opt-prelin8 and opt-matshaper can add their own `OptimizedEval16` impls.

Fidelity: all evaluators call the same `InterpParams::eval16` and `ToneCurve::eval16` as the C Lerp16 path, so
results are bit-exact. `box_clone` returns `Some` for every variant. C's cmsPipelineDup keeps Eval16Fn and Data even
when DupDataFn is NULL, so the duplicate evaluates the same way as the original.

Tests:
- lcms-diff/tests/opt_eval.rs: 9 tests, all passing in release (0.6 s):
  fast_identity16_matches_c (2000 cases), clut_eval16_matches_c (2000 cases, 1-3 in, 1-4 out, default and trilinear),
  prelin16_matches_c (2000 cases, dup, NULL or tabulated curves on each side), curves_eval_matches_c (2000 cases,
  8-bit and 16-bit, dup), is_degenerated_matches_c (2000), all_curves_are_linear_matches_c (2000),
  exhaustive_prelin16_one_channel (65536 inputs, both curve modes), exhaustive_curves8_and_16_single_curve (65536 inputs
  each), degenerated_and_linear_fixed_cases.
- lcms-core unit tests (opt::eval): 8 tests, all passing in release.
- cargo build --workspace: OK. cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features: OK.

DIVERGENCES (all tagged DIVERGENCE(opt-evaluators-basic)): Prelin16::alloc returns Err where C reads past its arrays;
the Curves eval clamps out-of-table indices; all_curves_are_linear returns false for a short curve set.

STUBs: none created. STUB(opt-evaluators-basic) markers in eval.rs and opt/mod.rs were the only ones; both are gone
(opt/mod.rs keeps its doc comment, which names the unit).

Open issues:
- lut-pipeline (not this unit): Pipeline::dup drops an optimized evaluator whose box_clone returns None. C keeps it (see
  DIVERGENCES.md, opt-evaluators-basic note). No current OptEval variant returns None, so nothing is affected today.
- shim_opt.c is shared with opt-simple. Keep one `#include "../../../src/cmsopt.c"` in that file.

## Review
Reviewed eval.rs line by line against cmsopt.c (Eval16nop1D, PrelinEval16, PrelinOpt16alloc/free, Prelin16dup, CLUTEval16, CurvesAlloc/Free/Dup, FastEvaluateCurves8/16, FastIdentity16, IsDegenerated, AllCurvesAreLinear). Logic, constants and branch order match; no unsafe, no_std OK, no STUB markers left; divergences are recorded. Minor non-issue: Curves16Data::alloc rejects 0 curves/elements (C would allow an empty set). Ran: workspace build OK, wasm32 build OK, core opt::eval tests 8/8, lcms-diff opt_eval 9/9 (release). No changes needed.
