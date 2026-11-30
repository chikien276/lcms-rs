# Wave 3 integration gate

| unit | status |
|---|---|
| core-mtrx, core-context, io-handlers, pcs-colorspace-tables, pcs-xyz-lab, cam02-kernel, intrp-nd, mlu-get, namedcolor-list, pseq-dict, alpha-convert, pack-helpers, cgats-types-tables, test-fixedpoint, test-registry-fixtures | all pass (cam02-kernel fixed in review) |

- Build: cargo build --workspace OK. wasm32 no_std lcms-core build OK. Clippy: 0 errors (warnings only).
- Tests (non-ignored, workspace): 392 passed, 0 failed, 7 ignored (lower bound; the summed count excludes nothing run).
- STUB( markers: 153 lines. None owned by a unit in wave <= 3 (one hit is a doc comment in lcms-core/src/lib.rs).
- DIVERGENCE markers: all units (alpha-convert, intrp-16-1d-3d, intrp-float-1d-3d, intrp-nd, lut-core-stages, mlu-codec, mlu-get, mlu-store, namedcolor-list) have DIVERGENCES.md headings.
- Fix made: lcms-core/src/cam02.rs clippy approx_constant denied on C's truncated PI literal; added #[allow].
- Blocking issues: none.
- Follow-ups: cam02-api to wire Init/Forward/Reverse; intrp-params-factory to wire nd::lerp16_for/lerp_f32_for; alpha-quantize-extra quantizers; PLAN section 3 amend NamedColor Vec<u8> fields; #[repr(C)] on CieXyZ/CieLab/CieXyY; un-ignore intents-registry tests.
