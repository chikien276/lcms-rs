# intrp-16-1d-3d report

Files: lcms-rs/lcms-core/src/intrp/k16.rs (replaced STUB), lcms-rs/lcms-diff/tests/intrp16.rs (new).
Ported (C names): LinLerp1D -> lin_lerp_1d, Eval1Input -> eval_1_input, BilinearInterp16 -> bilinear_interp_16,
TrilinearInterp16 -> trilinear_interp_16, TetrahedralInterp16 -> tetrahedral_interp_16 (all `fn(&InterpParams,&[u16],&[u16],&mut [u16])`, ready for Interpolator::L16). Uses fixed::{to_fixed_domain, lerp_u16, ...}.
Tests: 4 unit tests in k16 (pass); 4 differential tests in lcms-diff/tests/intrp16.rs vs real C (via _cmsComputeInterpParamsEx and the Lerp16 slot at struct offset 208, LP64) - all pass in --release: exhaustive 1D (nSamples 1..32768, 1 and 3 outputs), 2D/3D grids {2..255/33}, outputs {1,3,4,7}, corner combos, 20k random + tie-forced points per table, 4 table kinds, trilinear flag, single-node dims. Bit-exact.
FIDELITY: bit-exact; Bilinear/Trilinear use arithmetic-shift LERP macro, 1D/Eval1Input use lerp_u16 (logical), as in C.
DIVERGENCE: table reads clamp to last element instead of OOB (C UB), e.g. Domain==0 dim adding a stride; results identical to C in the tested cases. For 1D tables > 32768 entries, C overflows int and crashes (SIGBUS observed at 65535 nodes); Rust wraps like C but clamps the index. Not added to port/DIVERGENCES.md.
STUBs created: none. Open issues: diff test relies on cmsInterpParams LP64 layout (offset 208) and a link_anchor test (lcms_diff must be referenced to link the C archive). InterpParams::new still STUB (other unit); tests build params via local helper. wasm32 target not checked (not installed). Note: a transient error.rs compile failure from another unit appeared and resolved.

## Review
Verdict: pass. Line-by-line check against cmsintrp.c: LinLerp1D, Eval1Input, BilinearInterp16, TrilinearInterp16, TetrahedralInterp16 all match (all 6 tetra branches' offset accumulation and c-differencing order verified, LERP macro arithmetic shift, wrapping casts, u16 truncation). Unit tests (4) and release diff tests (4, bit-exact vs C) re-run and pass. Notes: wasm32-unknown-unknown target IS installed; the no_std build was re-run by the reviewer (see result in review summary). DIVERGENCE (bounds-clamped reads) is still not in port/DIVERGENCES.md (file does not exist yet); orchestrator should record it as D-intrp-oob.
