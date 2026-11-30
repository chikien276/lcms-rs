# Wave 10 integration gate

| Unit | Status |
|---|---|
| types-lut-atob-btoa | pass (read_mutated proptest slow, see unit report) |
| io1-matrix-shaper | pass |
| opt-resample | pass |
| opt-linearize | pass |
| opt-matshaper | pass |
| xform-create-helpers | pass |
| virt-common-simple | pass |
| virt-oklab | pass |
| std-file-io | pass (cube_bytes_match_c now enabled) |
| test-tags-complex | pass |

Tests (cargo test --workspace --release): 1768 passed, 0 failed, 16 ignored.
Build, wasm32 no_std build: OK. Clippy: warnings only (no errors).
STUB markers: 36 lines; none owned by units in wave <= 10 (remaining owners are waves 11-18; one is a doc string "unit-id").

Fixes: removed stale STUB(types-lut-atob-btoa) mentions/ignore; enabled cube_bytes_match_c and made the Rust side
tolerate save failure (C also fails saving a float CLUT as mAB). Registry: SUPPORTED_TAG_TYPES complete (36 rows, no pending).
DIVERGENCE markers all have DIVERGENCES.md entries.
Blocking: none. Note: lcms-diff/c/shim_xform.c needs -Wno-incompatible-function-pointer-types on host clang.
