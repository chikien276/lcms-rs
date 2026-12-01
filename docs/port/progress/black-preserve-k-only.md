# black-preserve-k-only

Files: lcms-rs/lcms-core/src/intents/kpreserve.rs (GrayOnlyParams -> closure, BlackPreservingGrayOnlySampler -> gray_only_sample, BlackPreservingKOnlyIntents -> black_preserving_k_only_intents + KOnlyLinker); wired in intents/link.rs (BuiltinLink::KOnly).
Tests: lcms-diff/tests/intents_konly.rs (3 tests, pass, release): vs C through _cmsLinkProfiles intents 10..12, stage structure + eval16 on grid/pure-K ray/random points, 0..3 trailing CMYK devicelinks, non-CMYK fallbacks, count errors.
FIDELITY/DIVERGENCE: none. Error paths map C NULL to Err.
STUBs: none for this unit. Open: BPC-enabled K-only chains not diff-tested (bp-detect dependency).

## Review
Line-by-line check of kpreserve.rs against cmscnvrt.c (sampler, devicelink trim loop, fallback, CLUT build/sample, trailing devicelinks): faithful. Tests (3 diff tests) pass in release; wasm32 no_std build OK. No STUBs, no divergences, no unsafe. No changes made.
