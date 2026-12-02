# Wave 7 integration gate

| Unit | Status |
|---|---|
| gamma-smooth | pass |
| lut-pipeline | pass (eval_reverse_f32 still STUB(lut-reverse-eval)) |
| cgats-dataset | pass (cook_pointers STUB(cgats-parser)) |
| types-profile-sequence | pass |
| types-vcgt | pass |
| types-dict-elems | pass |
| io0-tag-dir | pass (write_raw_tag/link_tag STUB(io0-tag-rw)) |
| ps2-gamma-clut | pass |
| test-gamma-basic | pass |
| test-gamma-join | pass |
| test-formatters16 | pass |

## Results
- cargo build --workspace: ok. wasm32 no_std build of lcms-core: ok.
- cargo test --workspace --release: 1293 passed, 0 failed, 15 ignored.
- cargo clippy --workspace: warnings only (style lints), no errors.
- STUB( markers: 73 (one is a doc mention of `STUB(unit-id)`). All owners are wave >= 8; none owned by waves <= 7.
- DIVERGENCE markers for this wave (gamma-smooth, cgats-dataset, types-dict-elems, io0-tag-dir, ps2-gamma-clut) all have entries in docs/port/DIVERGENCES.md.

## Fixes
- lcms-diff/tests/types_registry.rs: VCGT is now registered, so PENDING_SIGS_2 emptied and expected row count changed from 36-7 to 36-6.

## Blocking issues
None.
