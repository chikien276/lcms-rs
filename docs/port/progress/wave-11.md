# Wave 11 integration gate

| unit | status |
|---|---|
| io1-lut-readers | pass |
| test-interp-nd | pass |
| test-profile-creation | pass |

- cargo build --workspace: ok; clippy: warnings only (no errors); wasm32 no_std build: ok.
- cargo test --workspace --release: 1800 passed, 0 failed, 16 ignored.
- STUB count: 32 markers; none owned by units in wave <= 11 (owners are waves 12-18; the `STUB(unit-id)` marker is a doc placeholder; `threaded-scheduler` is excluded GPL).
- DIVERGENCE markers: all have entries in docs/port/DIVERGENCES.md.
- Registries: SUPPORTED_TAG_TYPES has no pending rows; no missing rows found.
- Fixes made: none needed.
- Blocking issues: none.
