# test-profile-creation

Files: lcms-rs/lcms-core/tests/profile_creation.rs (3 tests), lcms-rs/lcms-diff/c/shim_profile_creation.c, lcms-rs/lcms-diff/tests/testbed_profile_creation.rs (4 diff tests).
Ported (testcms2.c): CheckProfileCreation (header checks, Pass 1 / save / reopen / Pass 2 over XYZ, curves, MLU, signature tags; alltags.icc is a Vec<u8>), CheckVersionHeaderWriting, CheckMultilocalizedProfile (crayons.icc via fixture()).
The full per-tag coverage of CheckProfileCreation already lives in tags_simple.rs / tags_complex.rs ("all tags in one profile"); those files are owned by other units and were not touched, so the driver here does not re-run every group.
Diff: shim includes testbed/testcms2.c unmodified (main renamed, cmsSaveProfileToFile intercepted) and runs the real C three checks (all pass). Rust opens C's own alltags.icc: same tag directory, raw bytes equal, every tag cooks; Rust re-save equals C re-save byte for byte (date normalised); C reopens it. Encoded version word equal for all 10000 versions 0.00..99.99 and saved bytes equal for the four test versions; crayons descriptions equal in C and Rust.
No STUBs, no DIVERGENCEs. wasm32 build passes.
Notes: C cmsReadRawTag on an already cooked tag re-serializes it, so MHC2 comes out 36 bytes (Type_MHC2_Write leaves the stream at tables_pos+16; Rust reproduces this). Raw comparisons therefore happen before cooked reads. C dictionary read order differs from file order, so re-saved files are compared C vs Rust, not against the original.
Open: byte-identical Rust-written full alltags.icc vs C was not done (would need the full tag set replayed with tag order interleaved; the group tables in the other test files are private).

## Review
Reviewed profile_creation.rs, shim_profile_creation.c and testbed_profile_creation.rs against testcms2.c lines 5479-5720. Header checks, version loop (float promoted to double, 0.005 tolerance) and crayons checks match C. Shim includes the C testbed unmodified, so the real C drivers run. Re-ran: 3 Rust tests and 4 diff tests pass in release; wasm32 no_std build passes. No STUBs or DIVERGENCEs. No changes needed.
Remaining gap: the Rust driver covers only a subset of the per-tag groups (XYZ, curves, copyright MLU, technology signature). The full groups are in tags_simple.rs / tags_complex.rs, and the C-written full alltags.icc is cross-read by Rust in the diff test.
