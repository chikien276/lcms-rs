# Wave 9 integration gate

Build: `cargo build --workspace` OK. wasm32 no_std build of lcms-core OK. Clippy: warnings only, no errors.
Tests (`cargo test --workspace --release`, non-ignored): 1637 passed, 0 failed, 20 ignored.

| Unit | Status |
|---|---|
| cgats-cube, types-lut8-lut16, types-lut-v4-parts, io0-save, io1-info-whitepoint, io1-profile-sequence | pass |
| opt-prelin8, opt-resample-support, opt-join-curves, opt-registry, xform-runners | pass |
| virt-rgb-srgb, test-reverse-interp, test-pipeline-chains, test-mlu-namedcolor, test-tags-simple, test-profile-io | pass |

STUB count: 54 markers (comment and todo lines). All owners are in waves 10-18 (xform-create 13, types-lut-atob-btoa 10, opt-matshaper/linearize/resample 10, etc.). None is owned by a wave <= 9 unit.
DIVERGENCE markers: every DIVERGENCE(<unit>) in the code has an entry in docs/port/DIVERGENCES.md.
Registries: SUPPORTED_TAG_TYPES rows 18/19 (LUTA2B/LUTB2A) await types-lut-atob-btoa (wave 10), the rest are registered. SUPPORTED_TAGS (66), MPE types, intents (10), parametric curves (10) are complete. Optimizer forwarders for matshaper/linearize/resample await wave 10 owners (4 ignored tests).

Fixes made in the gate: none needed.
Blocking issues: none.
