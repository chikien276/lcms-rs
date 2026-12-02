# Wave 2 integration gate

Build: `cargo build --workspace` OK. Tests: 162 passed, 0 failed, 3 ignored. Clippy: OK (one warning in lcms-diff build.rs, unnecessary_map_or). wasm32 no_std: NOT verified (target-missing: `rustup target list` shows it installed, but the active toolchain fails with E0463 can't find crate `core` in libm).

| unit | status |
|---|---|
| core-pixel-format | pass |
| core-structs | pass |
| core-error-log | pass |
| intrp-16-1d-3d | pass (OOB-clamp divergence D-intrp-oob to record in DIVERGENCES.md) |
| intrp-float-1d-3d | pass (D6 to record) |
| lut-core-stages | pass (2 tests ignored until gamma-curve) |
| mlu-store | pass |
| cgats-numeric | pass |
| test-harness | pass |

Fixes made: none needed.

Open stubs (owner): core-context, gamma-curve, gamma-parametric, gamma-smooth, gamma-reverse-analysis, core-mtrx, cam02-kernel/cam02-api, cmssm-gbd, wtpnt, pcs-* (xyz-lab, lch-deltae, colorspace-tables), io1-* (lut-readers, info-whitepoint, matrix-shaper, profile-sequence), ps2-csa, ps2-gamma-clut, std-file-io, threaded-scheduler, utils-*, wasm-api.

Blocking issues: none. Pending: wasm32 toolchain check; docs/port/DIVERGENCES.md does not exist yet.
