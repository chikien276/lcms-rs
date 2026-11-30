# intrp-params-factory

Files:
- lcms-rs/lcms-core/src/intrp/mod.rs (owned; STUB body replaced)
- lcms-rs/lcms-diff/tests/intrp_params.rs (new differential tests)
- lcms-rs/lcms-diff/c/shim_intrp.c (appended shim exports only: ref_params_info, ref_eval16, ref_eval16_retrilinear)
- port/DIVERGENCES.md (appended section `## intrp-params-factory`)
- port/progress/intrp-params-factory.md (this file)

Ported (C names):
- `_cmsComputeInterpParamsEx` -> `InterpParams::new(ctx, n_samples, n_in, n_out, flags)`
- `_cmsComputeInterpParams` -> `InterpParams::new_uniform(ctx, n, n_in, n_out, flags)`
- `_cmsSetInterpolationRoutine` -> `InterpParams::set_interpolation_routine(&mut self, ctx)` (also used by `new`, via private `select_interpolator`)
- `DefaultInterpolatorsFactory` -> `default_interpolators_factory(n_in, n_out, flags) -> Option<Interpolator>` (n_in 1..3 and 4..15 via `nd::lerp16_for` / `nd::lerp_f32_for`; the >=4 inputs and >=128 outputs check is kept)
- `_cmsRegisterInterpPlugin` -> `register_interp_plugin(&mut Context, Option<Arc<dyn InterpolatorFactory>>)` (`None` clears)
- `_cmsFreeInterpParams` -> no function (plain Drop; `InterpParams` owns no memory)
- `_cmsAllocInterpPluginChunk`, `_cmsInterpPluginChunk` -> dropped (the factory is a `Context` field, copied by clone/dup)

Behaviour notes:
- Range check `n_in > 15` returns `Err(Range)`, as C does. Errors are logged through `signal_error`, like `cmsSignalError`.
- `opta[0] = n_out` is set even for zero inputs, as in C. `opta[i] = opta[i-1].wrapping_mul(nSamples[n_in-i])` matches C's u32 wrap.
- The user factory is consulted first and is not subject to the built-in >=4 inputs x >=128 outputs check, as in C. A user factory returning `None` falls back to the built-in table.
- `set_interpolation_routine` leaves `self` unchanged on error. This cannot happen in the `cmsio1.c` re-run, since adding TRILINEAR never removes a kernel.
- Table is not stored in `InterpParams` (PLAN D5). Eval functions take the table slice.

Tests:
- Unit tests (lcms-core, `cargo test -p lcms-core --lib intrp`): 15 passed, including the other units' intrp tests. They cover dispatch for each n_in / float / trilinear case, field layout (Domain, opta for non-uniform nodes), rejection cases, uniform equals explicit, a user factory (override, fallback, clear), `Context::register(Plugin::Interpolation)`, and the trilinear re-run.
- Differential (lcms-diff, `cargo test -p lcms-diff --test intrp_params`): 3 passed.
  - `params_and_factory_match_c`: n_in 0..=16 x n_out {1,2,3,4,127,128,200} x flags {0, FLOAT, TRILINEAR, FLOAT|TRILINEAR}. Accept/reject parity, nInputs/nOutputs/dwFlags, nSamples, Domain, opta, interpolator kind, and kernel outputs bit-exact against C (16-bit and float) where the table is at most 2^20 entries. Float inputs include 0, negatives, NaN, +-inf, 1e-10, 1.0, grid values and values below 0.99 (kf32 D6 avoided).
  - `uniform_matches_c`: `_cmsComputeInterpParams` splat for n in {1,2,3,5}, n_in 1..=6, n_out {1,3}.
  - `routine_rerun_after_trilinear_matches_c`: 3-input, n_out {1,3}, re-selection after OR-ing TRILINEAR, 200 random 16-bit inputs each, bit-exact vs C `_cmsSetInterpolationRoutine` re-run.
- Mutation check: swapping the 3-input trilinear and tetrahedral kernels in mod.rs made `routine_rerun_after_trilinear_matches_c` fail. The change was reverted.
- Debug build (overflow checks on): all pass.
- `cargo build --workspace`: OK. `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.

FIDELITY / DIVERGENCE:
- DIVERGENCE(intrp-params-factory) 1: nSamples[i] == 0 returns `Err(Range)`. C wraps Domain to 0xFFFFFFFF and reads out of bounds (UB).
- DIVERGENCE(intrp-params-factory) 2: `n_samples.len() < n_in` returns `Err(Range)`. C reads past the caller's array (UB).
- No FIDELITY tolerances. All comparisons are bit-exact.

STUBs:
- Created: none.
- Resolved: `STUB(intrp-params-factory)` in intrp/mod.rs (`InterpParams::new`). No `#[ignore = "STUB(intrp-params-factory)"]` tests existed in the tree, so none were un-ignored.

Open issues:
- `lcms-core/src/pack/unroll_float.rs` imported `MAX_CHANNELS` from `format` (private re-export). It broke `cargo test -p lcms-core` for some minutes during this run and then compiled. Not my unit; it appears fixed in the current tree.
- Callers of `InterpParams::new` (lut/clut, gamma tone curves, opt) are not yet wired. The lut-core or gamma units should call `new` / `new_uniform` / `set_interpolation_routine`. Nothing in this unit depends on them.

## Review
Reviewed intrp/mod.rs line by line against cmsintrp.c (_cmsComputeInterpParamsEx, _cmsComputeInterpParams, _cmsSetInterpolationRoutine, _cmsRegisterInterpPlugin, DefaultInterpolatorsFactory cases 1..15 and default, n_in>=4 && n_out>=128 check). All branches match; opta wrapping and Domain match C; no_std ok, no unsafe; no remaining STUB markers; both DIVERGENCEs are recorded and tagged. Re-ran tests: lcms-diff intrp_params 3/3, lcms-core intrp 15/15, wasm32 no_std build OK. No changes needed. Verdict: pass.
