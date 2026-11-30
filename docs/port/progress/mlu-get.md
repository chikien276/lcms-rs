# mlu-get
Files: lcms-rs/lcms-core/src/named/mlu_get.rs, lcms-rs/lcms-diff/tests/mlu_get.rs, port/DIVERGENCES.md (appended).
Ported: _cmsMLUgetWide (`Mlu::get_wide_best`, pub(crate)), cmsMLUgetASCII (`get_ascii`), cmsMLUgetUTF8 (`get_utf8`), cmsMLUgetWide (`get_wide`, plus `get_wide_bytes` with explicit byte BufferSize for non-multiple-of-4 clipping), cmsMLUgetTranslation (`get_translation`).
Tests: 4 unit tests; 2 differential tests (random MLUs, all lang/country combos, every buffer size, sentinel buffers compared in full, wide with all byte sizes) all pass.
Divergences: see port/DIVERGENCES.md (mlu-get). No STUBs created; the STUB header was replaced. No #[ignore] markers for mlu-get existed.
wasm32 build checked with the command above.

## Review
Reviewed line by line against cmsnamed.c: all 5 functions ported with correct branch/clipping logic; no STUB(mlu-get) left; no_std/unsafe clean. Diff tests (2) and unit tests (5) pass; wasm32 build OK. Divergences are recorded and benign. No changes needed. Verdict: pass.
