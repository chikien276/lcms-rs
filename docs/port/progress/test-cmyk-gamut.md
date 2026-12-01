# test-cmyk-gamut
Files: lcms-rs/lcms-core/tests/common/cmyk_gamut.rs (+ `pub mod` line in common/mod.rs), lcms-core/tests/cmyk_gamut.rs, lcms-diff/tests/testbed_cmyk_gamut.rs.
Ported: CheckBlackPoint, CheckOneTAC, CheckTAC, CheckGBD (all pass, release).
Tests: 3 unit (black_point, tac, gbd), 3 diff (black point on 5 profile/intent cases, TAC for 5 ink limits, GBD add/compute/check probe grid) bit-exact vs C.
Notes: TAC uses a memory round trip instead of a file. CheckBlackPoint is a smoke test in C; Rust also asserts finite Lab. lcms2cmyk.icc is regenerated via create_fake_cmyk(300,false). No DIVERGENCE. No STUBs created or resolved (none marked test-cmyk-gamut).

## Review
Reviewed line by line against testcms2.c (CheckBlackPoint, CheckOneTAC, CheckTAC, CheckGBD): faithful, loops and constants match. Unit and diff tests run in release and pass. No changes needed.
