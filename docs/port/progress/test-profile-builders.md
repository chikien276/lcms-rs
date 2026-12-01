# test-profile-builders

Files: lcms-rs/lcms-core/tests/common/profiles.rs (builders; `pub mod profiles;` added to common/mod.rs), lcms-core/tests/test_profile_builders.rs (7 tests, 2 ignored), lcms-std/tests/test_profile_files.rs (file variants, 2 tests), lcms-diff/c/shim_profile_creation.c (appended shim_pb_* wrappers; the shim already compiles testcms2.c), lcms-diff/tests/testbed_profile_builders.rs (5 tests, 2 ignored).

Ported (testcms2.c 361-730): Create_AboveRGB, Create_Gray22, Create_Gray30, Create_GrayLab, Create_CMYK_DeviceLink, Clip, ForwardSampler, ReverseSampler (FakeCMYKParams becomes captured Transforms), CreateFakeCMYK, OneVirtual (save to Vec, reopen from memory), CreateTestProfiles (returns the 14 (name, bytes) pairs; `_opt` variant can skip the CMYK entry), RemoveTestProfiles (name list; file removal in lcms-std test), DumpToneCurve (IT8 text via cgats; file written in lcms-std test).

Diff results: AboveRGB, Gray22/30/Lab, CMYK devicelink saved bytes equal to C; Clip bit-equal (incl. NaN, +-inf, -0.0); real C CreateTestProfiles/RemoveTestProfiles run in a scratch dir and 13 of 14 files equal the Rust bytes (date zeroed).

STUBs: none created. Blocked on STUB(bp-detect) (wave 15, cmsDetectBlackPoint, hit by perceptual transforms in CreateFakeCMYK): `fake_cmyk_matches_c`, `create_test_profiles_match_c` (diff), `fake_cmyk_has_linked_tags`, `create_test_profiles_all_valid` (core) are `#[ignore = "STUB(bp-detect)"]`. Un-ignore after bp-detect lands. Fake CMYK / lcms2cmyk.icc is therefore not yet verified against C.
No DIVERGENCEs. Note: removed a stray tracked lcms-core/tests/lut_blocks.rs-E accidentally, then restored it byte for byte from HEAD.

## Review
Reviewed profiles.rs line by line against testcms2.c 361-730: all 13 functions present, branches match (Clip, ForwardSampler k selection, ReverseSampler k==0/1 cases, identity-curve stage order, tag links). No STUB(test-profile-builders) markers. Ran core (5 pass, 2 panic only at STUB(bp-detect) as expected), lcms-std file tests (2 pass), lcms-diff (3 pass, 2 ignored on bp-detect). No fixes needed. Fake CMYK remains unverified against C until bp-detect lands; un-ignore the four tests then.
