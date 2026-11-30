# xform-create

Files: lcms-rs/lcms-core/src/xform/create.rs (bodies), lcms-rs/lcms-core/tests/profile_io.rs (two tests un-ignored), lcms-rs/lcms-diff/tests/xform_create.rs (new).

Ported (C): cmsCreateExtendedTransform (`Transform::new_extended`), cmsCreateMultiprofileTransform(THR) (`new_multiprofile`), cmsCreateTransform(THR) (`new`), cmsCreateProofingTransform(THR) (`new_proofing`). Step order and flag mutation follow C exactly (NULLTRANSFORM early return, GAMUTCHECK clear/range check, NOCACHE for float, colour space checks, linear-RGB NOOPTIMIZE, link, channel check, alloc, white points, gamut pipeline, colorants, sequence, cache seed).

Tests: 7 diff tests vs C (two-profile matrix 25 format pairs x 11 flag sets, multiprofile chains of 1-5 profiles, extended with per-profile arrays, proofing fallback and softproof chain, error paths). Compared success, formats, pipeline stage count, output bytes. All pass (release, ~3 s). profile_io check_forged_mpe / check_induced_corruption un-ignored and pass. Workspace and wasm32 builds OK.

Divergences: none. Short bpc/intents/adapt slices return Err(Range) (C reads out of bounds).

STUBs created: STUB(gmt-math-detect) private `detect_rgb_profile_gamma` returning -1 (so the linear-RGB NOOPTIMIZE rule never fires yet); STUB(gmt-gamut-check) private `create_gamut_check_pipeline` = todo!() (only reached with GAMUTCHECK + gamut profile). STUBs resolved: STUB(xform-create).

Open: when gmt-math-detect lands, replace the private stub with gmt::detect; same for gamut. Gamut-check and BPC diff coverage pending gmt-gamut-check / bp-detect.

## Review
Reviewed create.rs line by line against cmsxform.c (cmsCreateExtendedTransform, Multiprofile, CreateTransform, Proofing). Step order, flag mutations, error codes/messages, colorant handling, sequence and cache seeding match C. No STUB(xform-create) markers remain; two downstream STUBs are properly named. No fidelity/unsafe/no_std issues. Diff tests (7) and profile_io pass in release; workspace and wasm32 builds OK. No changes needed. Remaining: linear-RGB NOOPTIMIZE and gamut-check untested until gmt-math-detect / gmt-gamut-check land.
