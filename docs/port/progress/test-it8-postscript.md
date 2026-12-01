# test-it8-postscript

Files: lcms-rs/lcms-core/tests/it8_postscript.rs, lcms-rs/lcms-diff/tests/testbed_it8_postscript.rs.

Ported: CheckCGATS, CheckCGATS2, CheckCGATS_Overflow, CheckBadCGATS, GenerateCSA, GenerateCRD, CheckPostScript (5 core tests).
Disk files replaced by byte vectors; aRGBlcms2/graylcms2 come from the in-memory builders (create_test_profiles_opt).

Diff tests (3, all pass): CheckCGATS built on both sides and saved bytes compared (incl. reload/resave and edge doubles bit-exact);
junk/overflow/bad IT8 and 3000 mutations of a valid file compare accept/reject and SaveToMem bytes; CSA/CRD for the 6 testbed
profiles (plus intents 0..3 and flags for 5 of them) byte-equal to C.

Notes: C testbed does not assert save/load/save idempotence (MATERIAL hex becomes decimal on reload, same in C), so not asserted.
No STUBs created or resolved. No DIVERGENCEs.

## Review

Checked against testbed/testcms2.c CheckCGATS and related: all seven functions ported, sequence and assertions match. Core tests (5) and diff tests (3) pass in release. No STUBs, no DIVERGENCE needed, no unsafe. No changes made.
