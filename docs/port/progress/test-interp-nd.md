# test-interp-nd

Files: lcms-rs/lcms-core/tests/interp_nd.rs, lcms-rs/lcms-diff/tests/testbed_interp_nd.rs.

Ported (C testbed names): Fn8D1/2/3, Sampler3D..8D (one `sampler_nd`), CheckOne3D..8D (`check_one`),
Check3Dinterp, Check3DinterpGranular, Check4Dinterp, Check4DinterpGranular, Check5D..8DinterpGranular,
Check4DinterpResampled (via optimize_pipeline, FORCE_CLUT | GRIDPOINTS(9), tol 2).

Tests: 10 core (all pass, release) + 10 diff (C vs Rust bit-exact on probes + 20000 random inputs each, one proptest).
The Rust results equal the C ones bit for bit, including the resampled optimizer output and updated formats/flags.

FIDELITY: Fn8D sums in u32 (C int promotion), truncation to u16. No DIVERGENCES. No STUBs created or resolved
(none marked STUB(test-interp-nd) in tree). No shim C files needed (public API + existing ref_OptimizePipeline).
Open issues: none.

## Review

Reviewed against testbed/testcms2.c: Fn8D1-3, samplers, CheckOne, probe literals, dimensions and Resampled flags all match. Core and diff tests re-run in release, all 20 pass. No changes needed.
