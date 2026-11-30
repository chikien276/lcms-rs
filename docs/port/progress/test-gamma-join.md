# test-gamma-join report

Files: lcms-rs/lcms-core/tests/gamma_join.rs, lcms-rs/lcms-diff/tests/testbed_gamma_join.rs, shim addition `ref_BuildFakedDescending` in lcms-rs/lcms-diff/c/shim_gamma.c.

Ported (testcms2.c 2641-2875): CheckJointCurves, CheckJointCurvesDescending, CheckFToneCurvePoint, CheckReverseDegenerated, Build_sRGBGamma, CombineGammaFloat, CombineGamma16, CheckJointFloatCurves_sRGB, CheckJoint16Curves_sRGB, CheckJointCurvesSShaped.

Tests: core 6 pass (release); diff 6 pass (release): reverse/join/combine tables and is_linear verdicts bit-exact vs C, eval16 exhaustive on the degenerated reverse, `_cmsQuantizeVal` vs `quantize_val`, C-side faked descending curve built in a shim.

FIDELITY: `f * 65535.0` done as f64 multiply of the f32; `Build_sRGBGamma` params identical.
Descending test: the C poke of Table16/Segments[0].Type is reproduced in Rust by building a tabulated curve from the flipped table (same reverse path; no parametric segment). Not a behavioural divergence, no DIVERGENCE entry.
STUBs: none existed or were created. Open issues: none. Note: a transient cfmt/ps2 compile error from another unit appeared during the work and cleared.

## Review

Reviewed against testcms2.c 2641-2875. All 10 functions present with C: docs; no STUBs; no DIVERGENCE needed (descending-curve table poke is equivalent and is also checked against a C-side faked curve in the shim). Float intermediates (f32 divide, f64 multiply, floor) match C. Core (6) and diff (6) tests re-run in release: all pass. No changes needed. Verdict: pass.
