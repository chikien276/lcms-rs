# pcs-lch-deltae
Files: lcms-rs/lcms-core/src/pcs/delta.rs, lcms-rs/lcms-diff/tests/pcs_delta.rs
Ported: RADIANS, atan2deg, Sqr, cmsLab2LCh, cmsLCh2Lab, cmsDeltaE, cmsCIE94DeltaE, ComputeLBFD, cmsBFDdeltaE, cmsCMCdeltaE, cmsCIE2000DeltaE (lab_to_lch, lch_to_lab, delta_e, cie94_delta_e, bfd_delta_e, cmc_delta_e, cie2000_delta_e).
Tests: 3 unit, 9 diff (100k proptest cases each, bit-exact incl. NaN/inf, hue/branch edge cases, Sharma pairs); all pass.
FIDELITY: C evaluation order kept; `180/M_PI` kept as division in BFD/CMC. No DIVERGENCEs. No STUBs created; module stub header resolved.

## Review
Line-by-line compared all 11 functions with src/cmspcs.c: operation order, constants, branches match. Re-ran tests (9 diff, 3 unit pass), wasm32 no_std build OK, no STUB markers remain. No changes needed. Verdict: pass.
