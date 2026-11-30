# cmssm-gbd
Files: lcms-rs/lcms-core/src/gbd.rs, lcms-rs/lcms-diff/c/shim_gbd.c (replaces cmssm.c, exposes statics + sector dump), lcms-rs/lcms-diff/tests/gbd.rs, port/DIVERGENCES.md (appended).
Ported: _cmsAtan2, ToSpherical, ToCartesian, QuantizeToSector, LineOf2Points, GetPointOfLine, ClosestLineToLine, GetPoint, FindNearSectors, InterpolateMissingSector, cmsGBDAlloc/Free, cmsGDBAddPoint/CheckPoint/Compute. VRML dump (#if 0) not ported.
Tests: 3 unit tests; 9 diff tests (atan2 grid, quantize boundaries, spherical/cartesian proptest, closest-line proptest incl. parallel, full 256-sector dump bit-compare + probe-grid check_point for empty/sparse/sRGB-surface/edge/wrap/random GBDs, with and without Compute). All pass, bit-exact (C libm routed to libm crate).
Divergence: API only (flags dropped; NaN input). STUBs: resolved STUB(cmssm-gbd) in gbd.rs. Open issues: none. Note: transient build errors from other units (unroll_float MAX_CHANNELS import) seen and went away.

## Review
Reviewed gbd.rs line by line against src/cmssm.c: all branches, constants, expression order and casts match; no STUB markers remain; no_std clean (wasm32 build ok); no unsafe. Diff tests (9) and unit tests pass. No changes needed. Verdict: pass.
