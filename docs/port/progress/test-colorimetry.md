# test-colorimetry report

Files: lcms-rs/lcms-core/tests/colorimetry.rs, lcms-rs/lcms-diff/tests/testbed_colorimetry.rs.

Ported (C): CheckLab2LCh, CheckLab2XYZ, CheckLab2xyY, CheckLabV2encoding, CheckLabV4encoding, CheckTemp2CHRM.

Tests: 6 core tests (all pass), 4 diff tests (all pass, bit-exact on every intermediate value, full 65536 encoding domain, all 21000 temperatures).

Notes: NaN dist (L=0,a=b=0 via xyY) never updates Max, as in C. Encoding loop keeps C bound j < 65535 in core test; the diff test covers j = 65535 too.
No DIVERGENCES, no STUBs created or resolved (none marked test-colorimetry). Diff test emits improper_ctypes warnings (CieXyY lacks repr(C)), same pattern as existing pcs_lab test.

## Review

Reviewed against testbed/testcms2.c 2245-2423: loops, bounds (j < 65535), NULL white point, NaN handling and the 1e-12 / 100 K thresholds all match. Diff tests are bit-exact and cover the full domain. Both test files pass in release. No fixes needed. Verdict: pass.
