# opt-registry

## Files touched
- lcms-rs/lcms-core/src/opt/mod.rs (owned: registry, `optimize_pipeline`, forwarders, unit tests)
- lcms-rs/lcms-diff/c/shim_opt.c (appended section `opt-registry`; the single `#include "../../../src/cmsopt.c"` is unchanged)
- lcms-rs/lcms-diff/tests/opt_registry.rs (new differential tests)
- lcms-rs/lcms-diff/tests/opt_registry.proptest-regressions (proptest seed file, written by one failing case during bring-up, now passing)
- port/progress/opt-registry.md (this report)

No DIVERGENCE(opt-registry) entries: the port keeps the C order and results of every check.

## Functions ported (src/cmsopt.c)
- `_cmsOptimizePipeline` -> `opt::optimize_pipeline(ctx, lut, intent, in_fmt, out_fmt, flags) -> bool`. Same check order: FORCE_CLUT (pre-optimizer result ignored), empty pipeline gives identity, named color gives false before PreOptimize, PreOptimize, empty again gives identity, NOOPTIMIZE gives false, plugins newest first, built-ins in C order, then AnySuccess.
- `_cmsRegisterOptimizationPlugin` -> `opt::register_optimization(ctx, Option<Arc<dyn Optimizer>>)`. `Some` prepends (via `Context::register`). `None` (C's NULL Data) clears the optimizer list.
- `DupPluginOptimizationList`, `_cmsAllocOptimizationPluginChunk` -> `opt::dup_plugin_optimization_list(&Context)`. A named view of the Vec clone. `Context::clone`/`dup` already copy the list.
- `DefaultOptimization[]` -> `DEFAULT_OPTIMIZATIONS: [OptimizeFn; 4]` (joining curves, matrix-shaper, linearization, resampling).

## Built-in wiring
- `curves::optimize_by_joining_curves` (opt-join-curves, already in tree) is referenced directly.
- `builtin_matrix_shaper`, `builtin_computing_linearization`, `builtin_resampling` are forwarders in opt/mod.rs with `todo!("STUB(opt-matshaper|opt-linearize|opt-resample)")` and a `// STUB(...)` marker. Their owners replace the body with a call to `matshaper::optimize_matrix_shaper`, `linearize::optimize_by_computing_linearization` and `resample::optimize_by_resampling`. Those functions do not exist yet, so the forwarders are the only place to edit.
- No `STUB(opt-registry)` markers existed in the tree, so none were replaced or un-ignored.

## Tests
- lcms-core unit tests (`opt::tests`, 9 pass, 2 ignored): empty pipeline gives identity; identity stages collapse; named color rejected before PreOptimize (uses a 1-channel chain, because the stage takes one input); NOOPTIMIZE; plugin newest first with short-circuit; plugin false falls through to joining curves (gamma, sets NOCACHE); `register_optimization(None)` clears; `Context::dup` keeps the list; float plugin success ends the search.
  - ignored: `force_clut_runs_resampling` (STUB(opt-resample)), `non_optimizable_falls_to_any_success` (STUB(opt-matshaper)).
- lcms-diff `tests/opt_registry.rs` (6 pass, 2 ignored), all bit-exact against C:
  - `noopt_matches_c` (2000): chains of identity, clip and matrices (some within the 1e-5 threshold), NOOPTIMIZE set. Compares return, formats, flags, stage meta and matrix values, and eval16 on corner and random probes.
  - `emptied_by_pre_matches_c` (256 default): inverse diagonal pairs and identities. PreOptimize empties the chain, so both sides install the identity evaluator. Compares result and eval16.
  - `named_color_matches_c` (256 default): optional identity then a named-color stage, PCS on or off. Both sides return false with the identity still present.
  - `plugin_chain_matches_c` (256 default): one or two plug-ins (C via `cmsCreateContext` with a chain, Rust via `register_optimization`). Compares return, flags, stage list, and that only the newest plug-in ran.
  - `joined_gamma_matches_c` (256 default): gamma curve set with 8/16-bit formats. The first built-in succeeds (C and Rust), so the result is one curve-set stage with NOCACHE. Compares eval16 through the installed evaluator.
  - `dup_plugin_list_has_no_extra_entries`.
  - ignored: `force_clut_matches_c` (STUB(opt-resample)), `clip_chain_falls_through_all_builtins_matches_c` (STUB(opt-matshaper)).
- Neighbouring suites still pass: opt_pre (9), opt_eval (8), opt_registry (6 pass, 2 ignored).

## Verification
- `cargo build --workspace`: OK.
- `cargo test --release -p lcms-core --lib opt::`: 34 pass, 2 ignored.
- `cargo test --release -p lcms-diff --test opt_registry`: 6 pass, 2 ignored, about 3 s.
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- Mid-run, lcms-core lib tests failed to compile because of another unit's in-progress edit in `iccio/info.rs`. It cleared after a wait and is not caused by this unit.

## FIDELITY notes
- The optimizer set and order match C. Float and integer behaviour comes from the owner units, and the registry does no arithmetic of its own.

## STUBs
- Created (forwarders, in opt/mod.rs): STUB(opt-matshaper), STUB(opt-linearize), STUB(opt-resample).
- Resolved: none.

## Open issues
- `opt-resample`, `opt-linearize` and `opt-matshaper` must replace their forwarder bodies in opt/mod.rs. Their two ignored diff tests and one unit test should then be un-ignored.
- `Plugin` cannot carry C's NULL optimizer, so the C "OptimizePtr == NULL returns FALSE" path has no Rust counterpart. This is intentional.
- Per PLAN 4.7, the C-side plug-in test uses a shim context with two C plug-ins, not `cmsPluginTHR` with NULL. The NULL-clears behaviour is tested Rust-side only.

## Review
- Checked optimize_pipeline, register_optimization, dup list and default order against src/cmsopt.c: order and branches match. No STUB(opt-registry) markers remain. Re-ran opt_registry diff tests (6 pass, 2 ignored) and opt:: lib tests (34 pass); wasm32 build OK. No changes needed.
