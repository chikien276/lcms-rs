# opt-simple

Files:
- lcms-rs/lcms-core/src/opt/pre.rs (implemented; replaces the STUB(opt-simple) placeholder)
- lcms-rs/lcms-diff/c/shim_opt.c (new shim TU; replaces src/cmsopt.c in the build; `ref_*` exports for the pre-optimizer helpers and a pipeline dump). Other opt units have appended their own section to this file.
- lcms-rs/lcms-diff/tests/opt_pre.rs (new differential tests)
- lcms-rs/lcms-diff/tests/opt_pre.proptest-regressions (proptest regression seeds, written by the two bugs found during bring-up, both fixed)
- port/DIVERGENCES.md (appended section `opt-simple`)

Ported (src/cmsopt.c): `_RemoveElement` (remove_element), `_Remove1Op` (remove_1op), `_Remove2Op` (remove_2op), `CloseEnoughFloat` (close_enough_float), `isFloatMatrixIdentity` (is_float_matrix_identity), `_MultiplyMatrix` (multiply_matrix), `PreOptimize` (pre_optimize).

API: all functions are `pub` in `lcms_core::opt::pre`. Each takes `&mut Pipeline` (or `&mut Vec<Stage>` for remove_element). The pipeline channel counts are not recomputed, the same as C, which unlinks and relinks stages directly and never calls BlessLUT.

Fidelity:
- `CLOSE_ENOUGH_FLOAT = 0.00001_f32 as f64`. This is the float literal promoted to double, not 1e-5 in f64. It differs from `_cmsMAT3isIdentity` (1/65535), which is kept separate in `Mat3::is_identity`.
- Compare order and expression shape are copied from C. `fabs(b - a) < thr`. The product is `Mat3::per(m2, m1)`.
- Early `return false` in `_MultiplyMatrix` (offset present, or a channel count != 3) discards the `any` flag even when earlier folds happened in that call. Replicated.
- `Stage::alloc_matrix` failure after both matrices are removed returns false with both removed, as in C. Not reachable with 3x3 inputs.

DIVERGENCE(opt-simple) (see port/DIVERGENCES.md): a stage whose `implements` is MATRIX but whose payload is not a matrix, or whose 3x3 payload has fewer than nine coefficients, is treated as a non-matrix stage. C reads it as a matrix (UB). Only reachable by building `Stage` with hand-set public fields.

Tests:
- lcms-core unit tests (`opt::pre::tests`): 12, all pass in release. They cover the threshold boundary, the no-advance cursor rule, the offset and non-3x3 refusals, the identity-product removal, and the PreOptimize cascade and return value.
- lcms-diff `tests/opt_pre.rs`: 8 tests, all pass in release (0.5 s total, none ignored).
  - `pre_optimize_matches_c` (3000 cases): random chains of identity, matrix (3x3 and non-3x3, with and without offset, near-identity), gamma, clip, Lab2XYZ/XYZ2Lab, LabV2toV4/LabV4toV2, the four FloatPCS normalisation matrices, plus injected removable pairs and inverse diagonal pairs. Compares the return value, the stage list (signature, channels, matrix bits, offsets) and the pipeline channel counts.
  - `remove_1op_matches_c`, `remove_2op_matches_c`, `multiply_matrix_matches_c`, `remove_element_matches_c` (3000 cases each), run on the same chains.
  - `close_enough_float_matches_c` (100000 cases): arbitrary bit patterns, NaN, infinities, and values on the 1e-5 threshold.
  - `is_float_matrix_identity_matches_c` (100000 cases): identity plus deviations around the threshold.
  - `hand_chain_matches_c`: a fixed chain (Lab pair, diag(2)*diag(0.5), Clip).
- All comparisons are bit-exact (`lcms_diff::cmp::bits_eq`). No ignored tests. No `STUB(opt-simple)` existed in the tree, so nothing was un-ignored.

Bugs found and fixed during bring-up (both in `matrix_payload`, now fixed):
1. The payload accessor required nine coefficients, so non-3x3 matrices with fewer than nine coefficients were skipped where C returns false. Fixed: the accessor returns any matrix payload, and the nine-coefficient check moved to the 3x3 fold path only.
2. Caught by the same fix (pre_optimize mismatch): the cascade diverged from C once (1) was present.

Verification:
- `cargo build --workspace`: OK (only the pre-existing unused-field and unused-dependency warnings).
- `cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features`: OK.
- `cargo test --release -p lcms-core --lib opt::pre`: 12 passed.
- `cargo test --release -p lcms-diff --test opt_pre`: 8 passed.

STUBs created: none. STUBs resolved: the single `STUB(opt-simple)` placeholder in pre.rs.

Open issues / notes for other units:
- `optimize_pipeline` (`_cmsOptimizePipeline`) is not part of this unit. It calls `pre_optimize` and returns its result as AnyOpt, as in C.
- `Stage::alloc_matrix` returns `Result`, so the failure branch in multiply_matrix is reachable only in theory.
- The shim `shim_opt.c` is shared with opt-evaluators-basic, which has appended its own section. Keep the `#include "../../../src/cmsopt.c"` line at the top.

## Review

Reviewed pre.rs line by line against src/cmsopt.c lines 105-300. All seven functions ported with C doc lines, control flow (cursor non-advance, early return on missing partner, return false discarding folds, operation order) matches. Threshold 0.00001f promoted to f64 is correct. Matrix product order m2*m1 matches. No STUBs remain. DIVERGENCE(opt-simple) is documented. no_std build OK, no unsafe. Re-ran lib tests (12) and diff tests (8) in release: all pass. No changes needed.
