# gmt-math-detect

Files: lcms-rs/lcms-core/src/gmt/detect.rs, lcms-rs/lcms-core/src/xform/create.rs (stub replaced by import),
lcms-rs/lcms-diff/tests/gmt_detect.rs, port/DIVERGENCES.md.

Ported: cmsDesaturateLab (desaturate_lab), cmsDetectRGBProfileGamma (detect_rgb_profile_gamma),
cmsDetectTAC (detect_tac), EstimateTAC (estimate_tac), cmsTACestimator (TacEstimator).

Tests: unit test desaturate_basics; diff tests desaturate_edges, desaturate_random (20k cases), rgb_gamma_detect
(bit-exact, 13 profiles x 4 thresholds) pass. tac_detect is written but #[ignore = "STUB(bp-detect)"]: the Lab4
round-trip profile is V4 so perceptual intent forces BPC and hits todo!() in intents/pcs.rs detect_black_point.
Un-ignore once bp-detect lands.

STUB resolved: STUB(gmt-math-detect) in xform/create.rs (linear-RGB NOOPTIMIZE rule now live).
DIVERGENCE: MaxInput out-of-range entries (see DIVERGENCES.md).

## Review
Line-by-line check of detect.rs against cmsgmt.c: desaturate_lab, detect_rgb_profile_gamma, estimate_tac, detect_tac and TacEstimator match (branches, f32 accumulation, constants, grid 6/74/74, flags, early returns). No STUB(gmt-math-detect) markers remain. No unsafe, no_std OK (wasm32 build passes). Recorded DIVERGENCE is benign. Diff tests re-run in release: 3 pass, tac_detect ignored pending STUB(bp-detect) (cmsDetectBlackPoint, unavoidable because Lab4 is V4 and perceptual intent forces BPC). No changes made.
