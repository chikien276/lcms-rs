# intrp-float-1d-3d

Files: lcms-rs/lcms-core/src/intrp/kf32.rs (STUB replaced); lcms-rs/lcms-diff/c/shim_intrp.c (appended `ref_eval_float`);
lcms-rs/lcms-diff/tests/intrp_kf32.rs (new).

Ported (C -> Rust): LinLerp1Dfloat -> lin_lerp_1d_float, Eval1InputFloat -> eval_1_input_float,
BilinearInterpFloat -> bilinear_interp_float, TrilinearInterpFloat -> trilinear_interp_float,
TetrahedralInterpFloat -> tetrahedral_interp_float. All match the `Interpolator::F32` fn pointer type. Uses fixed::fclamp.

Tests: 4 unit tests (cargo test -p lcms-core --lib kf32) and 3 proptest differential tests against the real C
(`cargo test -p lcms-diff --test intrp_kf32`): 1D (1 and N outputs), 2D, 3D tetra and trilinear, bit-exact, incl. NaN/inf/-1/2/1e-10/grid nodes.
The C side goes through `_cmsComputeInterpParamsEx(..., CMS_LERP_FLAGS_FLOAT[|TRILINEAR])` and `LerpFloat`.
The test must `use lcms_diff as _;` so the C static lib is linked.

DIVERGENCE(D6): C reads one node past the table when fclamp(in)<1 but fclamp(in)*Domain rounds to Domain
(e.g. 0.99999994, Domain 32). Rust drops the upper-node offset when cell >= Domain (weight is 0 anyway). Diff tests skip those inputs.
Also covers Domain==0 single-node dims. Not yet listed in port/DIVERGENCES.md (file not present; orchestrator should add D6 entry).
FIDELITY: none; bit-exact (f32 ops, no FMA, i32/u32 wrapping index math as C).
wasm32: target not installed, skipped. STUBs created: none. Open issues: none.

## Review
Verdict: pass. All 5 functions compared line by line with src/cmsintrp.c: branches, association order, f32 intermediates,
floor/ceil via lcms_core::math, wrapping i32/u32 index math, fclamp reuse all match. D6 guard (cell >= Domain) is the only
divergence and is correct. Ran: `cargo test -p lcms-core --lib kf32` (4 pass), `cargo test -p lcms-diff --test intrp_kf32` (3 pass, bit-exact vs C).
Domain is f32 so exhaustive testing is not applicable; proptest differential is adequate. wasm32 target not installed, not verified
(code uses only core/alloc-free constructs in non-test code). D6 still needs an entry in port/DIVERGENCES.md by the orchestrator.
