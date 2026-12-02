# Wave 8 integration gate

| Unit | Status |
|---|---|
| lut-reverse-eval | pass |
| cgats-writer | pass |
| cgats-parser | pass |
| types-lut-common | pass |
| types-mpe-dispatch | pass |
| types-dictionary | pass |
| io0-tag-rw | pass |
| opt-simple | pass |
| opt-evaluators-basic | pass |
| xform-ctx-state | pass |
| pcs-conversion | pass |
| test-lut-blocks | pass |

## Results
- cargo build --workspace: ok
- cargo test --workspace --release: 1445 passed, 0 failed, 14 ignored
- cargo clippy --workspace: warnings only (style lints), no errors
- wasm32 no_std build of lcms-core: ok
- STUB( markers: see count in final report; all owners are wave >= 9 (or pending generic module-root markers pcs-*/io1-*/gmt-*/utils-*); none owned by waves <= 8
- DIVERGENCE markers: every unit id in source has an entry in docs/port/DIVERGENCES.md

## Fixes made
None needed.

## Blocking issues
None. Carry-overs: pcs-conversion ConversionProfile for Profile still todo!() pending io1-info-whitepoint / bp-detect.
