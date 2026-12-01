# gmt-chain-ktone

Files: lcms-rs/lcms-core/src/gmt/ktone.rs, lcms-rs/lcms-diff/tests/gmt_ktone.rs, port/DIVERGENCES.md (append).

Ported: `_cmsChain2Lab` -> `chain2lab`, `ComputeKToLstar` -> `compute_k_to_lstar` (private), `_cmsBuildKToneCurve` -> `build_k_tone_curve` (returns Option).

Tests: 7 differential tests in lcms-diff/tests/gmt_ktone.rs (K tone curve table bit-exact vs C over profile pairs, intents, point counts, flags, chains and negatives; chain2lab outputs bit-exact over formats/intents/adaptation/flags; 254/255 profile limit). All pass (release).

DIVERGENCE: nProfiles == 0 returns None (C UB).
Not covered: BPC=true (depends on bp-detect stub), v4 perceptual/saturation (forces BPC).
STUBs: none created/resolved (the ktone.rs header listed other units' STUB markers; removed, other units own detect.rs/gamut.rs).

## Review

Reviewed ktone.rs line by line against cmsgmt.c: all three functions ported with branch parity (254 limit, Lab append with BPC off/adapt 1.0/relative colorimetric, K sampling in f64 then cast to f32, 1 - L/100, CMYK/output-class checks, join, monotonic check). No STUB(gmt-chain-ktone) markers remain. No unsafe, no_std OK, wasm32 build OK. DIVERGENCE (nProfiles == 0) recorded. 7 diff tests re-run in release, all pass. No changes needed. Gap: BPC=true paths untested.
