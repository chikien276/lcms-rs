# core-mtrx
Files: lcms-rs/lcms-core/src/mtrx.rs, lcms-rs/lcms-diff/tests/core_mtrx.rs
Ported: _cmsVEC3init/minus/cross/dot/length/distance, _cmsMAT3identity/isIdentity/per/inverse/solve/eval, CloseEnough (private).
API: Vec3::{init,minus,cross,dot,length,distance}, Mat3::{IDENTITY,identity,is_identity,per,inverse->Option,solve->Option,eval}; out-params returned by value.
Tests: 2 unit, 3 diff (100k proptest cases each for vec ops and mat ops, bit-exact incl. NaN/inf/denormals, singular boundary). All pass.
Fidelity: expression order identical to C; no divergences. STUBs: resolved STUB(core-mtrx). Open issues: none.
Note: tests canonicalise NaN sign/payload (differs between C and Rust codegen); all non-NaN results bit-exact.

## Review
Reviewed line by line against cmsmtrx.c: all 13 functions match (operation order, constants, singular check). No STUBs remain. C shim built with -ffp-contract=off; diff tests (3) and unit tests (2) pass, wasm32 no_std build OK. No changes needed.
