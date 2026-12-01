# ps2-csa

Files: lcms-rs/lcms-core/src/ps2/csa.rs (replaces the stub), lcms-rs/lcms-diff/c/shim_ps2.c (appended ref_GenerateCSA, ref_ExtractGray2Y, ref_make_profile), lcms-rs/lcms-diff/tests/ps2_csa.rs.

Ported (C names): ExtractGray2Y (extract_gray2y), WriteInputLUT (write_input_lut), GetPtrToMatrix (get_ptr_to_matrix, Option), WriteInputMatrixShaper (write_input_matrix_shaper), WriteNamedColorCSA (write_named_color_csa), GenerateCSA (generate_csa(w, profile, intent, flags) -> Result<()>; C's return value is UsedSpace, which the caller reads from its IO handler; Err where C returns 0).

Tests: 2 unit tests; 10 differential tests (1 ignored for time, more random CLUT seeds): sRGB x 4 intents x 4 flag sets, random-gamma RGB matrix-shapers, gray gamma and tabulated (table path), Lab4, XYZ, sRGB->Lab device link, BCHS abstract, RGB and CMYK lut16 CLUT profiles (DEF/DEFG), named colours (escapes, comma, high bytes, empty), 2-channel and Lab-PCS RGB error cases, ExtractGray2Y tables. All compare bytes, used space and success at block sizes 1/7/100/full-1/full/full+1. All pass in release (about 25 s).

Fidelity/divergence: none. Transform-based steps use the profile's own context where C uses the global NULL context.
STUBs: resolved STUB(ps2-csa) in ps2/csa.rs; none created.
Open: ps2-crd-api must add the module root/public wrappers; it can call generate_csa and read used space from the IO handler. ps2/mod.rs unchanged.

## Review
Reviewed csa.rs line by line against cmsps2.c (ExtractGray2Y, WriteInputLUT, GetPtrToMatrix, WriteInputMatrixShaper, WriteNamedColorCSA, GenerateCSA): all branches present, stage order (shaper=idx0, matrix=idx1), MAX_ENCODEABLE_XYZ scaling, %.3f formatting, FORCE_CLUT optimize and ignored result all match. No STUB markers remain. No unsafe, no_std OK (wasm32 build passes). Diff tests: 10 pass, 1 ignored (slow); unit tests 2 pass. Minor non-output deviations: errors propagate with `?` where C would continue with NULL objects. No fixes needed.
