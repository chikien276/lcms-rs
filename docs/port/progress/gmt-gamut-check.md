# gmt-gamut-check
Files: lcms-rs/lcms-core/src/gmt/gamut.rs (GamutChain, sample = GamutSampler, create_gamut_check_pipeline = _cmsCreateGamutCheckPipeline), lcms-rs/lcms-diff/tests/gmt_gamut.rs (5 diff tests, bit-exact over the full CLUT grid via pipeline eval).
Results: 5/5 pass in release. Verified in a scratch copy because the live tree currently fails to build for other units: samp/detect.rs uses private lab_bytes/lab_from_bytes from samp/helpers.rs, and lcms-diff/c/shim_plugin_formatters.c uses _cmsTRANSFORM (no definition in scope).
Fixed here: duplicate srgb_bytes in gmt_gamut.rs.
Divergences: none (Transform borrowed instead of C handles; C's unchecked parallel arrays return None if too short). STUBs: none.

## Review
Reviewed gamut.rs line by line against src/cmsgmt.c (GamutSampler branch order and thresholds, quick_floor + u16 wrap, position check, Lab4 identity chain, matrix-shaper threshold, transform formats/flags, CLUT sampling). No defects found; no edits. Ran gmt_gamut diff tests in a scratch copy of the tree (live tree currently fails to build because of lcms-std transicc.rs type errors and shim_plugin_formatters.c from other units): 5/5 pass bit-exact. wasm32 no_std core build OK. No STUBs, no divergences needed.
