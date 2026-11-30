# cam02-kernel

Files: lcms-rs/lcms-core/src/cam02.rs, lcms-rs/lcms-diff/c/shim_cam02.c (replaces src/cmscam02.c, exposes statics), lcms-rs/lcms-diff/tests/cam02_kernel.rs.

Ported (15): compute_n, compute_z, computeNbb, computeFL, computeD, XYZtoCAT02, ChromaticAdaptation, CAT02toHPE, NonlinearCompression, ComputeCorrelates, InverseCorrelates, InverseNonlinearity, HPEtoCAT02, InverseChromaticAdaptation, CAT02toXYZ (snake_case, pub fns taking/returning `Cam02Color` by value). Types `Cam02Color`, `Cam02` (pub fields; cam02-api adds new/forward/reverse).

Tests: 1 unit roundtrip; 4 diff tests (model constants over ~180 models, grid, hue-branch/special/NaN cases, proptest 20k) all bit-exact vs C.
Fidelity: truncated pi 3.141592654; exact grouping; no mul_add. No divergences. Note: C helpers update adopted_white in place; callers (cam02-api) must do the same (Init order: n,z,Nbb,FL,[D],Ncb, then 4 white steps assigning to m.adopted_white).
ComputeCorrelates stores e,t into the color (C keeps them local); harmless.
STUBs: resolved the module-level STUB(cam02-kernel / cam02-api) marker; cam02-api remains.
Open: diff harness needs `extern crate lcms_diff;` in test files to link the C lib.

## Review
Line-by-line check of all 15 functions vs src/cmscam02.c: expression grouping, constants, truncated pi, branch order all match; libm via lcms_core::math; C shim built with -ffp-contract=off. 4 diff tests pass bit-exact; wasm32 no_std build OK; no STUB(cam02-kernel) left. Fix: doc comments changed to the `/// C: static` convention. Verdict: fixed (cosmetic only).
