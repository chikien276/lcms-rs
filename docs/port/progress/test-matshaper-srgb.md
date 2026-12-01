# test-matshaper-srgb

Source: testbed/testcms2.c 6397-6609. Spec: port/analysis/testcms2-b.md (row T10).

## Files
- lcms-rs/lcms-core/tests/common/matshaper_srgb.rs (new; `pub mod matshaper_srgb;` added to common/mod.rs)
- lcms-rs/lcms-core/tests/matshaper_srgb.rs (new, 5 tests)
- lcms-rs/lcms-diff/c/shim_matshaper_srgb.c (new; includes testcms2.c unmodified, symbols renamed lcms_ms_*)
- lcms-rs/lcms-diff/tests/testbed_matshaper_srgb.rs (new, 5 tests)

## Ported
CheckMatrixShaperXFORMFloat/16/8, CheckOneRGB_f, Chack_sRGB_Float, GetProfileRGBPrimaries, CheckRGBPrimaries.

## Results (release)
- lcms-core --test matshaper_srgb: 5 passed.
- lcms-diff --test testbed_matshaper_srgb: 5 passed. Verdict, failure text and MaxErr (bit for bit) match the real C
  checks; CheckOneRGB_f incl. deliberate failures (12 cases); primaries XYZ bit-exact vs C for 3 adaptation states x 3 intents.
- cargo build --workspace OK; wasm32 no-default-features build OK.

## Notes
No DIVERGENCEs, no STUBs created or resolved (none marked for this unit). The C adaptation state is process-global, so the
diff tests that touch it share a mutex. Rust uses `Context::set_adaptation_state` (per context).
Other units' in-progress files briefly broke the shared tests/common build during the run; unrelated to this unit.

## Review
Reviewed against testcms2.c 6397-6609; all 7 functions ported faithfully (non-short-circuit `&=` preserved, short-circuit IsGoodVal and primaries chain preserved). core tests 5/5 and diff tests 5/5 pass in release; wasm build OK. No changes needed.
