# test-pipeline-chains

Files:
- lcms-rs/lcms-core/tests/pipeline_chains.rs (15 tests, all pass in release)
- lcms-rs/lcms-diff/tests/pipeline_chains.rs (6 differential tests, all pass in release)

Ported (testbed/testcms2.c 3401-3593):
Check4StageLUT, Check4Stage16LUT, Check5StageLUT, Check5Stage16LUT, Check6StageLUT, Check6Stage16LUT,
CheckLab2LabLUT, CheckXYZ2XYZLUT, CheckLab2LabMatLUT, CheckNamedColorLUT.

The sweeps (CheckFloatLUT, Check16LUT, CheckStagesLUT, CheckFullLUT) and the identity builders are duplicated
from test-lut-blocks, because test binaries do not share modules. Each C check uses the same C order and
short-circuit `&&`.

## Tests

lcms-core (pipeline_chains.rs):
- Six `Check*StageLUT` chains, float and 16-bit CLUT variants, through the full 16-bit and float sweeps.
- Lab2Lab, XYZ2XYZ and Lab2Lab-matrix chains, float sweep plus stage count only, as in C.
- Named color chain, 256 entries, 16-bit index round trip.
- Shape checks: stage counts, Lab/XYZ stage signatures, named color 1->3 channel blessing.
- Out-of-range named color index yields zero outputs (C `EvalNamedColorPCS` zeroes them and signals an error).
- Stage-count failure message for the named color chain.

lcms-diff (pipeline_chains.rs), against C `cmsPipeline*`, `cmsStageAlloc*`, `_cmsStageAllocLab2XYZ`,
`_cmsStageAllocXYZ2Lab`, `_cmsStageAllocNamedColor` and `cmsAllocNamedColorList`/`cmsAppendNamedColor`:
- chain_creation_matches_c: channel and stage counts for all 9 chains.
- float_diagonal_exhaustive_matches_c: all 65535 float diagonal inputs per chain, bit-exact. The C side must pass its own sweep (cbad == 0).
- diagonal16_exhaustive_matches_c: all 65536 16-bit diagonal inputs per chain, bit-exact. The identity assertion applies only to the non-Lab chains.
- named_color_identity_matches_c: all 65536 16-bit inputs for `use_pcs` false and true, bit-exact. Indices 0..255 must return themselves.
- chains_random_inputs_match_c (proptest, 5000 cases): random u16 and f32 in [-0.25, 1.25].
- named_color_random_matches_c (proptest, 5000 cases): random lists of 1..=32 entries with 1..=8 colorants, random u16 and f32 indices (including out of range), bit-exact.

Results: `cargo test --release -p lcms-core --test pipeline_chains` 15/15 pass.
`cargo test --release -p lcms-diff --test pipeline_chains` 6/6 pass, about 0.13 s. Every test is under 30 s, so none is `#[ignore]`.

## Verification

- `cargo build --workspace`: finished. Only pre-existing warnings (`repository` field, unused deps in other crates).
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: finished.
- `rustfmt --edition 2021` was applied to both of my test files.

## FIDELITY / DIVERGENCE notes

- None. No tolerances are used, and every comparison is bit-exact or an exact integer match, as in C. No DIVERGENCE comments and no DIVERGENCES.md entries were added.
- The C `CheckNamedColorLUT` uninitialised `Inw[1..2]` is zero-initialised in both tests. The stage reads only input 0.
- The C check `Check16LUT` stops at 65534. The Rust unit test mirrors that, and the diff test covers 65535 as well.

## STUBs

- None created. None resolved. `grep -r 'STUB(test-pipeline-chains)'` finds no markers in the tree, so there were no `#[ignore]` tests to un-ignore.

## Open issues

- None for this unit.
- Stray file `lcms-rs/lcms-core/tests/lut_blocks.rs-E` exists in the tree. It belongs to another unit and was not touched.

## Review

Reviewer checked all 10 ported checks against testbed/testcms2.c 3250-3593 (stage orders, expected counts, short-circuit order, double-precision float product, loop bounds to 65535, named color use_pcs=FALSE). No discrepancies found; no edits needed. Re-ran: lcms-core pipeline_chains 15/15 pass, lcms-diff pipeline_chains 6/6 pass (release). No STUBs or DIVERGENCEs apply.
