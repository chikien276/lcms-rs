# io1-info-whitepoint

Files: lcms-core/src/iccio/info.rs, lcms-core/src/intents/pcs.rs (media_white_point, chad), lcms-diff/c/shim_io1_info.c, lcms-diff/tests/io1_info_whitepoint.rs, docs/port/DIVERGENCES.md.
Ported: tables, Inp/OutpAdj, gray matrices, _cmsReadMediaWhitePoint, _cmsReadCHAD, ReadICCMatrixRGB2XYZ, cmsIsMatrixShaper, cmsIsCLUT, cmsIsIntentSupported, GetInfo, cmsGetProfileInfo/ASCII/UTF8.
Tests: 9 unit + 7 differential (release), all pass. No STUB(io1-info-whitepoint) remains.
Open issues: mlu-get empty-pool getter mismatch (get_wide_best returns Some(empty) where C returns NULL); shim_io1_info.c replaces src/cmsio1.c so later io1 units must append to it; is_clut returns Result; CHAD partial write on FALSE not replicated.

## Review
Line-by-line comparison against src/cmsio1.c: all functions and branches match (read order of tag before version check, is_clut recursion, direction error path, intent > 3 check, dscm precedence). Constants verbatim. Tests re-run: pass; workspace and wasm32 builds OK. No changes required.
