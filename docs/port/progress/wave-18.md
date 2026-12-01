# Wave 18 integration gate

| Unit | Status |
|---|---|
| wasm-api | pass (native tests in lcms-wasm/src/tests.rs; node smoke tests/js_smoke.mjs ok; wasm-bindgen-test-runner has 0 wasm tests) |
| psicc-bin | pass |
| test-it8-postscript | pass |
| test-profile-walk-fuzz | pass |

## Results
- cargo build --workspace: ok
- cargo test --workspace --release: 2303 passed, 0 failed, 16 ignored (235 "test result" lines); includes lcms-std tests with default features (system-libm)
- cargo clippy --workspace: no errors (warnings only)
- cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features: ok
- lcms-wasm wasm32 test run: 0 tests (tests are native + node smoke script)
- STUB( mentions in .rs: comments/docs only; 0 real todo!("STUB(...)") bodies remain
- DIVERGENCE markers added this wave: psicc-bin (2) has a DIVERGENCES.md entry; wasm-api and walk units add none.

## Fixes made
None.

## Blocking issues
None. Open: fuzz targets not run under libFuzzer; ink-limit/BCHSW virtual profiles not exposed in wasm API.
