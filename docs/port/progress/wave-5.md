# Wave 5 integration gate

| unit | status |
|---|---|
| gamma-curve | pass |
| lut-stage-clut | pass |
| pack-tables | pass |
| cgats-keylist | pass (DIVERGENCE comment added in review) |
| cgats-lexer | pass |
| types-core | pass |
| io0-version | pass |
| ps2-writer-static | pass |
| test-interp1d | pass |
| test-interp3d | pass |
| test-colorimetry | pass |
| test-alpha-fixed | pass |

## Results
- cargo build --workspace: OK. wasm32 no_std lcms-core build: OK. clippy: no errors (warnings only).
- cargo test --workspace --release --no-fail-fast: 859 passed, 0 failed, 14 ignored.
- STUB( markers: 105 lines; none owned by units in wave <= 5 remain.
- Every DIVERGENCE(<id>) marker has an entry in docs/port/DIVERGENCES.md.

## Fixes
- lcms-core/src/lib.rs: shell test stubs_panic_with_owner referenced the now-implemented gamma-curve; retargeted to STUB(gamma-smooth) via ToneCurve::smooth.
- lcms-core/src/lut/stage.rs: removed #[ignore = "STUB(gamma-curve)"] from two tone-curve stage tests; they pass.

## Blocking issues
None.
