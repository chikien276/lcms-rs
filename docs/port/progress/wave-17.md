# Wave 17 integration gate

| Unit | Status |
|---|---|
| ps2-crd-api | pass (reviewer fixed run_with_buffer tail overwrite) |
| transicc-bin | pass |
| test-cmyk-black-preserving | pass |
| test-plugin-opt-intent-xform | pass |

- cargo build --workspace: OK. wasm32 no_std lcms-core build: OK. clippy: warnings only (no errors).
- cargo test --workspace --release: 227 result lines, 2261 passed, 0 failed, 16 ignored.
- STUB( markers: 22 lines, none in wave <= 17 bodies. Real stubs: wasm-api (wave 18), test-profile-walk-fuzz (wave 18). The rest are stale comments (module-root doc comments in pcs/iccio/gmt mod.rs, and test comments referencing bp-detect / gmt-gamut-check, which landed in wave 15); harmless but could be cleaned up.
- Fixes: added missing ps2-crd-api entry in docs/port/DIVERGENCES.md and tagged the marker in ps2/mod.rs.
- Registry completeness: no new registry rows this wave; PENDING lists are empty.
- Open: transicc-bin does not log "File not found" for a missing profile (io.rs opener belongs to std-file-io); ps2_crd_api diff test takes about 76 s in release.
- Blocking issues: none.
