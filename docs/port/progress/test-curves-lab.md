# test-curves-lab

Source: testbed/testcms2.c 6076-6395. Spec: port/analysis/testcms2-b.md (T9).

## Files
- lcms-rs/lcms-core/tests/common/curves_lab.rs (new; `pub mod curves_lab;` added to common/mod.rs)
- lcms-rs/lcms-core/tests/curves_lab.rs (new, 4 tests)
- lcms-rs/lcms-diff/c/shim_curves_lab.c (new; includes testcms2.c unmodified, symbols renamed lcms_cl_*)
- lcms-rs/lcms-diff/tests/testbed_curves_lab.rs (new, 5 tests)

## Ported
CheckCurvesOnlyTransforms, CheckOneLab, CheckSeveralLab, OneTrivialLab, CheckFloatLabTransforms,
CheckEncodedLabTransforms, CheckStoredIdentities. `MaxDE` is an explicit `&mut f64`.
CheckStoredIdentities saves to memory and reopens with Profile::open_mem instead of abstractv2/4.icc.

## Tests
- core: `cargo test --release -p lcms-core --test curves_lab`: 4 passed.
- diff: `cargo test --release -p lcms-diff --test testbed_curves_lab`: 5 passed (run 3 times). Real C checks and Rust checks
  agree on verdict; final MaxDE after CheckSeveralLab is bit-identical for all four Lab2/Lab4 pairs.
- The C tests share globals (MaxDE, ReasonToFailBuffer), so the diff tests serialise on a mutex.
- cargo build --workspace OK; wasm32 no-default-features build OK.

## Notes
No DIVERGENCE, no STUBs created or resolved (no STUB(test-curves-lab) marker existed). Perceptual gray devicelink
transforms work now that bp-detect has landed. C CheckEncodedLabTransforms returns 0 without Fail text; Rust Err strings
name the failing step.

## Review
Line-by-line check against testcms2.c 6076-6395: all 7 functions ported faithfully (loops, thresholds, intents, profile pairings,
MaxDE semantics). Core (4) and diff (5) tests re-run in release: all pass. No STUBs, no DIVERGENCE needed (file replaced by in-memory
save/reopen is a testing-notes substitution). No problems found; no edits made.
