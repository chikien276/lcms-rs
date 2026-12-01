# Wave 14 integration gate

All 12 units pass review: gmt-chain-ktone, gmt-math-detect, bp-helpers, virt-sampled-clut, virt-transform2devicelink, utils-common-core, test-profile-builders, test-formatters-float-half, test-error-paths, test-xform-helpers, bench-speed, test-plugin-context.

- Build: `cargo build --workspace` ok. Clippy: no errors (warnings only). wasm32 no_std core build ok.
- `cargo test --workspace --release`: 1934 passed, 0 failed, 23 ignored.
- STUB markers: 44 total. None owned by a wave <= 14 unit. 26 are bp-detect (wave 15), the others are waves 15-18 or wildcard doc markers.
- DIVERGENCE markers: all have DIVERGENCES.md entries.
- Registry: no new rows owed by wave-14 units. Remaining ignored tests wait on bp-detect (wave 15).
- Fixes made: none needed.
- Blocking issues: none.
