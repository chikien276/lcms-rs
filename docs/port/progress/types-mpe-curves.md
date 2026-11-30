# types-mpe-curves
Files: lcms-core/src/tagtypes/mpe_curves.rs, lcms-diff/c/shim_cmstypes.c (appended section), lcms-diff/tests/types_mpe_curves.rs.
Ported: GenericMPEdup/Free (generic_mpe_dup / Drop), ReadSegmentedCurve, ReadMPECurve (closure), Type_MPEcurve_Read (read_mpe_curve_stage), WriteSegmentedCurve, WriteMPECurve (closure), Type_MPEcurve_Write (write_mpe_curve_stage); MpeCurveHandler (TagTypeHandler, value = TagValue::Custom(Box<Stage>)).
Tests: 2 unit, 6 diff (incl. 20k-case proptest, truncation sweep, error cases, parametric type -10..11 writes). All pass; wasm32 no_std build ok.
FIDELITY: stale Table16 (implicit first sample patched after build, in order); f32 sanitizer; Count+1 wrap/512MiB cap; type check on write.
DIVERGENCE: none.
STUBs: resolved STUB(types-mpe-curves) in mpe_curves.rs; none created.
Open: lcms-core currently fails to build from tagtypes/mpe_mc.rs (duplicate `vec` import, another unit) at one point during my run; later builds were fine. Sampled Count==0 (nGridPoints 1) not diff-tested since C would deref NULL if interp alloc fails.

## Review
Reviewed mpe_curves.rs line by line against ReadSegmentedCurve/Type_MPEcurve_Read/WriteSegmentedCurve/Type_MPEcurve_Write. Branches, stale-Table16 patch order, Count+1 wrap, type check on write all match. No STUB markers remain. Diff tests (6) and unit tests pass in release; wasm32 no_std build ok. Minor unreachable difference: nSegments==0 on write (C wraps unsigned) saturates here. No changes needed.
