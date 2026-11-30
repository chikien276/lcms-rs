# test-profile-io report
Files: lcms-rs/lcms-core/tests/profile_io.rs (7 pass, 2 ignored), lcms-rs/lcms-diff/tests/test_profile_io.rs (7 diff tests, all pass, release).
Ported (C testbed names): CheckReadRAW, CheckMeta, CheckLinking, CheckMD5, CheckEmptyMLUC, CheckForgedMPE, CheckInducedCorruption.
Diff coverage: raw bytes of every tag of all fixtures + sRGB vs C; meta save/reload byte parity; MD5 IDs of all fixtures + sRGB (twice, idempotent) vs C; linking sequence (dup/unlink/insert/rewrite, cmsTagLinkedTo, saved bytes) vs C; empty-MLU bytes vs C (date and ID zeroed) and Rust ID = MD5 of image; bad_mpe per-tag Ok/Err parity and C transform refusal; induced raw corruption parity.
Notes: CheckLinking uses a hand-built CMYK curves/CLUT/curves lut16 devicelink (v2.1) because cmsCreateInkLimitingDeviceLink (STUB virt-transform2devicelink) and the lutAtoB (mAB) handler (STUB types-lut-atob-btoa, not registered) are missing. CheckInducedCorruption raw-read-after-failed-read follows the documented DIVERGENCE(io0-tag-rw); no new divergences.
Blocked: check_forged_mpe and check_induced_corruption transform halves are #[ignore = "blocked: STUB(xform-create)"] (Transform::new is todo!()); their profile-level halves run.
STUBs created/resolved: none in tree for this unit.

## Review
Reviewed against testbed/testcms2.c (CheckReadRAW, CheckMD5, CheckLinking, CheckEmptyMLUC, CheckForgedMPE, CheckInducedCorruption, CheckMeta). Tests run in release: 7 pass + 2 ignored (core), 7 pass (diff). Fixed: the #[ignore]d check_forged_mpe used wrong pixel formats (Lab code 1, fixed 3 channels, wrong dst); now PT_Lab/PT_ANY with channels_of(cs) and TYPE_BGR_8 as in C. Known gaps (accepted, blocked by STUBs): Transform::new, mAB handler, ink-limiting devicelink; check_induced_corruption's Lab target uses an RGB placeholder since no Lab4 profile builder is used (ignored test anyway). No divergences added.
