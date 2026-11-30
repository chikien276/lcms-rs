# Wave 0 integration gate

| Unit | Status |
|---|---|
| infra-workspace | pass (review pass) |

- cargo build --workspace: OK
- cargo test --workspace: 12 passed, 0 failed, 0 ignored (all in lcms-core error tests)
- cargo clippy --workspace: 0 warnings/errors
- wasm32 no_std build: target-missing (wasm32-unknown-unknown not installed; rustup not available; E0463)

## Fixes made
None needed.

## Open stubs
All module-level and todo!() stubs remain (owner ids): core-numeric, core-mtrx, core-md5, core-half, core-cfmt, core-context, cmssm-gbd, wtpnt, cam02-kernel/api, gamma-curve, gamma-parametric, gamma-reverse-analysis, gamma-smooth, io-handlers, io1-*, ps2-crd-api, pcs-*, std-file-io, threaded-scheduler, utils-*, wasm-api, diff-harness.

## Blocking issues
None. Notes: lib.rs blanket allow(dead_code, unused_*) to remove once stubs are filled; lcms-diff has no build.rs yet; wasm32 check unverified.
