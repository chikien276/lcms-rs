# Wave 6 integration gate

## Unit status
| Unit | Status |
|---|---|
| gamma-reverse-analysis | pass |
| lut-stage-eval-pcs | pass (stage dispatch left to lut-pipeline) |
| pack-registry | pass |
| cgats-container-api | pass |
| types-scalars-1 | pass |
| types-scalars-2 | fixed (saturating_mul in check_count) |
| types-text-desc | pass |
| types-mlu | pass |
| types-curves | pass |
| types-named-color | pass |
| types-ps-misc | pass |
| types-mpe-curves | pass |
| types-mpe-matrix-clut | fixed (read_clut grid array size) |
| types-cicp-mhc2 | pass |
| types-tag-registry | pass |
| types-type-registry | pass |
| io0-header-rw | pass |
| test-parametric-oracles | fixed (f32 sigmoidal) |

## Results
- cargo build --workspace: OK. cargo clippy --workspace: no errors (warnings only, mostly manifest unused deps).
- wasm32 no_std build of lcms-core: OK.
- cargo test --workspace --release: 1147 passed, 0 failed, 15 ignored.
- STUB( markers: ~75 lines; none owned by a unit in wave <= 6. Fixed the stale `STUB(pack-*)` header in pack/mod.rs (pack units all done).
- DIVERGENCE( markers for wave-6 units all have headings in docs/port/DIVERGENCES.md (types-mpe-curves has none in code).

## Fixes at gate
- pack/mod.rs stale STUB header replaced with a doc comment.

## Blocking issues
None. Follow-ups: types-tag-registry local CORBIS_BROKEN_XYZ_TYPE / MONACO_BROKEN_CURVE_TYPE values not verified against C; type registry SUPPORTED_TAG_TYPES rows still empty until handlers are registered.
