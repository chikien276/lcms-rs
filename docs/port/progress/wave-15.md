# Wave 15 integration gate

| unit | status |
|---|---|
| gmt-gamut-check | pass |
| bp-detect | pass |
| black-preserve-k-only | pass |
| utils-std-support | pass |
| transicc-core-print | pass |
| test-curves-lab | pass |
| test-matshaper-srgb | pass |
| test-exact-golden-xforms | pass |
| test-float-xform-curves | pass |
| test-plugin-interp-curves | pass |
| test-plugin-formatters-pack | pass |
| test-plugin-tags-mpe | pass |
| test-plugin-header | pass |

- Build: `cargo build --workspace` ok; wasm32 no_std build of lcms-core ok; clippy has warnings only (no errors).
- Tests (`cargo test --workspace --release`): 2091 passed, 0 failed, 14 ignored (after fix below; 2088/17 before).
- Fix: removed 3 stale `#[ignore = "STUB(bp-detect)"]` attributes (lcms-core tests test_profile_builders.rs, formatters_float_half.rs); they pass now.
- STUB markers: 29 raw matches. All are owned by wave >= 16 (black-preserve-k-plane, ps2-csa, ps2-crd-api, wasm-api, test-profile-walk-fuzz) or are comments/doc text. Remaining STUB(bp-detect)/STUB(gmt-gamut-check) mentions are stale comments in tests/benches only (no code stubs remain).
- DIVERGENCE markers: all have entries in docs/port/DIVERGENCES.md.
- Registries: types_registry PENDING lists are empty; no missing rows found.
- Blocking issues: none.
