# Wave 4 integration gate

Build: cargo build --workspace OK; wasm32 no_std build of lcms-core OK; clippy: warnings only (21 in lcms-core lib, style lints), no errors.
Tests (PT_CASES=32, non-ignored): all passing, 0 failures. lcms-core lib 293 passed / 3 ignored; lcms-core integration 36 passed; lcms-diff all test binaries pass (ignored: io_codec 1, pack_from16_float 1, unroll_float 2).
Note: the full workspace test run exceeds 10 minutes in debug due to proptest-based pack16 diff tests, so it was run in chunks.

## Per-unit status
All 24 units: pass (unroll16-generic and pack-half were fixed in review). No integration fixes were needed in this gate.

## STUBs
121 STUB( markers total. None with an owner unit in wave <= 4 other than module-root wildcard markers (pcs-*, pack-*, gmt-*, io1-*, utils-*, types-scalars-1/2), which are doc comments on module roots / not-yet-ported modules owned by later units.

## DIVERGENCES
Every DIVERGENCE(<unit>) marker in the Rust sources has a matching entry in docs/port/DIVERGENCES.md. intents-registry has a DIVERGENCES entry but no inline marker (context.rs, owned by core-context).

## Open issues
- units.json module path for pack16-3ch-1ch / 3ch-skip1 (pack16_fixed) differs from the real files.
- Pipeline eval must dispatch NamedColor stages; handle_extra_channels not yet wired into xform; pack/unroll formatter registry wiring belongs to pack-registry/pack-tables.
- Debug-profile diff tests are slow (pack16-*, unroll-float-to16).
## Blocking issues
None.
