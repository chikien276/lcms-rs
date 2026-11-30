# io1-matrix-shaper

Files: lcms-core/src/iccio/matsh.rs (new body), lcms-diff/c/shim_io1_info.c (4 ref_Build* wrappers appended), lcms-diff/tests/io1_matrix_shaper.rs.

Ported (C names): BuildGrayInputMatrixPipeline, BuildRGBInputMatrixShaper, BuildGrayOutputPipeline, BuildRGBOutputMatrixShaper
-> build_gray_input_matrix_pipeline, build_rgb_input_matrix_shaper, build_gray_output_pipeline, build_rgb_output_matrix_shaper (pub, `fn(&Profile) -> Option<Pipeline>`).

Tests: proptest 3000 cases (gray/RGB, XYZ/Lab PCS, random gamma/tabulated/parametric curves, missing TRCs, singular matrices) plus 3 unit tests; compares NULL-ness, stage types/channels, matrix bits, curve tables, eval16 and eval_f32 (300 points each) bit-exact. All pass.

Fidelity/divergence: none. STUBs: none resolved by marker beyond the module stub line; none created.
Open: cargo build of lcms-core was briefly broken by another unit's virt/oklab.rs imports; resolved by the time of final build.

## Review

Reviewed matsh.rs line by line against cmsio1.c (four builders): branches, stage order, InpAdj/OutpAdj scaling, inverse of unscaled matrix, NULL paths all match. No STUB markers remain. No DIVERGENCE. Differential tests (4) pass in release; workspace and wasm32 builds OK. No changes needed.
