# bp-helpers

Files: lcms-rs/lcms-core/src/samp/helpers.rs (new), samp/mod.rs (stub header kept for bp-detect), lcms-rs/lcms-diff/c/shim_samp.c (replaces src/cmssamp.c, exports ref_* wrappers), lcms-rs/lcms-diff/tests/bp_helpers.rs.

Ported (C names): isInkColorspace, CreateRoundtripXForm, BlackPointAsDarkerColorant, BlackPointUsingPerceptualBlack, RootOfLeastSquaresFitQuadraticCurve, cmsmin/cmsmax.
API: bool-returning C functions return `(bool, CieXyz)` (zero point on failure, as in C). `dwFlags` of darker-colorant dropped (unused in C).

Tests (7, all pass, release): min/max NaN and -0 semantics, ink colorspace sweep (20k random + all ink sigs), quadratic fit (random 2700 cases + degenerate: singular, NaN/Inf, n<4, clamps), darker colorant / perceptual black / round-trip transform over 11 profile kinds x intents {0,1,2,3,4,99}; bit-exact vs C.

Fidelity: operand order of min/max kept, `xn*xn*xn*xn` left-assoc, no FMA, libm sqrt. No DIVERGENCES.

STUBs: created none, resolved none (no STUB(bp-helpers) markers existed besides the file headers).
Open issue: transform creation for v4 profiles with perceptual/saturation intent forces BPC and hits STUB(bp-detect) (intents/pcs.rs); those combos are skipped in the round-trip and perceptual-black tests (helper `needs_bp_detect`) and should be enabled once bp-detect lands.

## Review

Reviewed helpers.rs line by line against src/cmssamp.c: all six functions faithful (branch order, clamps, min/max operand order, left-assoc sums, 1e-10 thresholds, dead re-check noted). Tests (7) re-run in release: pass; wasm32 no_std build OK; no unsafe; no STUB markers remain. No changes needed. Open: v4 perceptual/saturation combos skipped pending bp-detect.
