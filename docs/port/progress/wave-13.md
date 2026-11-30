# Wave 13 integration gate

| unit | status |
|---|---|
| xform-create | pass (review pass, 7 diff tests) |

Tests (cargo test --workspace --release): 1816 passed, 0 failed, 15 ignored.
Build, clippy (warnings only, no errors) and wasm32 no_std build: OK.
STUB markers: 32 grep lines (module-root/doc markers included); all owners are wave >= 14 (gmt-math-detect, gmt-gamut-check, bp-detect, k-only/k-plane, etc.), none owned by a wave <= 13 unit.
DIVERGENCE: no new markers this wave. Registry: no rows newly eligible.
Fixes made: none. Blocking issues: none.
