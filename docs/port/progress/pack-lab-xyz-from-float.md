# pack-lab-xyz-from-float report

Files: lcms-rs/lcms-core/src/pack/from_float_pcs.rs (replaced STUB), lcms-rs/lcms-diff/c/shim_pack.c (appended REF_PACK_FF rows), lcms-rs/lcms-diff/tests/pack_lab_xyz_from_float.rs (new).

Ported (cmspack.c): PackLabFloatFromFloat, PackLabDoubleFromFloat, PackEncodedBytesLabV2FromFloat, PackEncodedWordsLabV2FromFloat, PackXYZFloatFromFloat, PackXYZDoubleFromFloat (pack_*_from_float names).

Tests: 3 unit tests; 7 diff tests (6 proptests x 100k cases over extra 0..3, planar/chunky, random stride and pre-filled buffer, plus an encoded-packer sweep around every k/65535). Return offset and whole buffer bit-exact. All pass.

Fidelity: f32*f64 promotion kept; V4 encoder + `>>8` kept for the Bytes packer; planar stride divided by PixelSize, index in u32. No DIVERGENCE. STUBs: resolved STUB(pack-lab-xyz-from-float); none created. Open issues: none.

## Review
Line-by-line vs cmspack.c: all 6 functions present with C doc lines, branches (planar/chunky, extra) match, f32*f64 promotion, V4 encoder + >>8 quirk, stride/PixelSize, u32 index wrap all faithful. No STUB markers remain. No DIVERGENCE needed. Diff tests (7, 100k cases each) pass. No changes made.
