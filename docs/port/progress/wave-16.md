# Wave 16 integration gate

| unit | status |
|---|---|
| black-preserve-k-plane | pass |
| ps2-csa | pass |
| linkicc-bin | pass (review fixed a doc comment) |
| transicc-core-cgats | pass after gate fix (see below) |
| samples-tools | pass |
| test-gray-simple-xforms | pass |
| test-cmyk-gamut | pass |

## Results
- cargo build --workspace: ok. clippy: warnings only. wasm32 no_std build of lcms-core: ok.
- cargo test --workspace --release: 2189 passed, 0 failed, 16 ignored.
- STUB( markers: 23, all comments/docs (no todo! bodies remain). Those naming bp-detect (wave 15) and the pcs/io1/gmt module-root docs are stale text, not code; ps2-crd-api (17) and wasm-api (18) are legitimately pending.
- Every DIVERGENCE( marker has an entry in docs/port/DIVERGENCES.md. Registry tables complete, PENDING lists empty.

## Fixes
- lcms-diff/tests/transicc_cgats.rs: macOS libc prints `%.4g` exact ties with a trailing zero (18105 -> `1.810e+04`, glibc `1.81e+04`), so the proptest diffed on a libc quirk. Both sides are now normalized (norm_g). No library change.

## Blocking issues
None.
