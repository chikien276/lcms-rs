# infra-workspace report

## Files
- lcms-rs/{Cargo.toml, rust-toolchain.toml, rustfmt.toml, clippy.toml, .gitignore, .github/workflows/ci.yml}
- lcms-rs/lcms-core (no_std+alloc, forbid(unsafe), features: std (default, empty), strict-cgats; dep libm)
  - Full module tree from PLAN 2.1 (every unit's module file exists as a `//! STUB(unit)` file). fast_float and threaded are NOT created (GPL exclusion).
  - Real shells (types/traits, bodies `todo!("STUB(owner)")`): error, alloc_util (implemented try_vec + test), sig (8 newtypes, no consts yet), types (CieXyz.., DateTime, IccHeader, IccData, Screening, UcrBg, Mhc2, ...), format (PixelFormat, TransformInfo, Unroll/Pack types, Formatter, FormatterFactory, Stride), io (IoHandler, MemIo, NullIo, Clock, FixedClock), context (Context/ContextInner/Plugin; new/user_data/alarm/adaptation/log implemented, register* are STUB(core-context)), intrp (InterpParams, Interpolator, factory), gamma (ToneCurve, CurveSegment, ParametricCurves; reverse.rs/smooth.rs hold their impls), lut (Stage, StageData, ClutData, Pipeline, StageImpl, OptimizedEval16, StageLoc, Sampler aliases; pipeline.rs/reverse.rs impls), named (Mlu, NamedColorList, Seq, Dict structs), tagtypes (TagValue, HandlerCx, TagTypeHandler, TagDescriptor), profile (Profile, TagSlot, HeaderHandler; tagrw.rs/save.rs impls), xform (Transform, Kernel, TransformKernel, TransformFactory, Scheduler, WorkSlice; create.rs/run.rs impls), intents (IntentLinker), opt (Optimizer).
- lcms-std, lcms-wasm, lcms-diff, fuzz (excluded from workspace, own Cargo.toml) skeletons.

## C functions ported
None (skeleton). Implemented real code: Error/ErrorCode/cms_err!, try_vec, Context::{new,with_user_data,user_data,set_log_sink,set_alarm_codes,alarm_codes,set_adaptation_state,warn}, FixedClock, InterpParams::eval16/eval_f32 dispatch, ToneCurve::{table16,table16_mut}, Pipeline::{stages,stages_mut,set_optimized}.

## Tests
12 unit tests in lcms-core, all pass (`cargo test --workspace`): error codes, cms_err!, try_vec caps, Context defaults/COW, Send/Sync asserts (Profile is Send only), PixelFormat layout, stub panic message. `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --check` clean.
No differential tests (lcms-diff has no build.rs yet; belongs to diff-harness).

## Checks
- `cargo build` OK (native, also `-p lcms-core --no-default-features`).
- wasm32-unknown-unknown: target NOT installed (only host in sysroot, no rustup); build skipped. CI job added.

## DIVERGENCE/FIDELITY
None.

## Notes / deviations from PLAN section 3 (for orchestrator to amend)
1. `ParametricCurves::types` etc. copied verbatim. `Transform::new_proofing(...)` args were elided in the plan; I used (ctx, input, in_fmt, output, out_fmt, proofing, intent, proofing_intent, flags) per cmsCreateProofingTransformTHR.
2. Formatter: added the 4 Dyn variants (Dyn16In, DynFloatIn, Dyn16Out, DynFloatOut) via type aliases.
3. `cms_err!` is `#[macro_export]` (usable as `cms_err!` crate-wide and via `lcms_core::cms_err!`), built on `$crate::__private::format!`.
4. `Arc<[u16]>` lacks stable make_mut, so `table16_mut` copies when shared.
5. `TagDescriptor` is Clone with `supported_types: Cow<'static,[TagTypeSig]>`; `IntentEntry`, `SchedulerEntry`, `HeaderEntry` live in `context`. `ContextInner` has a manual Clone (atomics).
6. `Seq`/`Dict`/`Mlu`/`NamedColorList` are in `named`; Dict uses String/Option<String>/Option<Mlu> fields (owner pseq-dict may amend).
7. lib.rs has `#![allow(dead_code, unused_variables, unused_imports)]` for stub phase; remove once stubs are gone.
8. Workspace lints allow large_enum_variant, too_many_arguments, etc. (numeric ports keep C shape).
9. lib.rs `pub mod` tree places ToneCurve in `gamma`, Stage/Pipeline in `lut`, matching units.json module names (not the `curve`/`stage`/`pipeline` names in the unit header).

## STUBs created
All `todo!("STUB(...)")` bodies and `//! STUB(...)` module files; grep `STUB(`. Owners: io-handlers (MemIo/NullIo), core-context (register*), intrp-params-factory, gamma-curve/-reverse-analysis/-smooth, lut-pipeline, lut-reverse-eval, io0-profile-struct, io0-tag-rw, io0-save, xform-create, xform-runners, plus module-file stubs for every other unit.

## Open issues
- fuzz/ crate has only a placeholder target `profile_all`.
- lcms-diff has no build.rs (diff-harness).
- wasm target check unverified locally.

## Review
Reviewer pass: re-ran `cargo build --workspace`, `cargo build -p lcms-core --no-default-features`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --check`, `cargo test -p lcms-core` (12 pass). All clean. ErrorCode values match cmsERROR_*; Context defaults (alarm 0x7F00x3, adaptation 1.0) match C; `forbid(unsafe_code)`; no GPL modules. No fixes needed. Not verified: wasm32 target (not installed). Blanket allow(dead_code,...) in lib.rs must be removed after stubs fill.
