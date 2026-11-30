# gamma-curve
Files: lcms-rs/lcms-core/src/gamma/mod.rs, lcms-rs/lcms-diff/tests/gamma_curve.rs, port/DIVERGENCES.md (appended).
Ported: AllocateToneCurveStruct, EntriesByGamma, EvalSegmentedFn, cmsBuild{Tabulated16,Segmented,TabulatedFloat,Parametric,Gamma}, cmsDupToneCurve (dup/Clone), cmsFreeToneCurve(+Triple) (Drop, no code), cmsEvalToneCurve{Float,16}, cmsGetToneCurveEstimatedTable(Entries), cmsGetToneCurveSegment, cmsGetToneCurveParametricType, cmsIsToneCurveMultisegment.
Tests: 2 unit, 6 differential (parametric all types x param sets, gamma, tabulated16/float proptest, segmented proptest; exhaustive eval16 on all 65536 inputs per curve). All pass in release; wasm32 build ok.
Divergences: see DIVERGENCES.md (unknown type Err, short params Err, empty float table Err). Quirk replicated: -Inf -> PLUS_INF.
Stubs resolved: STUB(gamma-curve). None created.
Note: C leaves Params[5..] uninitialised for tabulated-float outer segments; test compares only 5.

## Review
Reviewed mod.rs line by line against cmsgamma.c (Allocate, EvalSegmentedFn, builders, eval, accessors). Branches, float/double casts (R1 float division, x0/x1 promoted to double, Val*65535.0 saturate), identity-curve optimisation, and the isinf quirk all match C. Divergences are recorded in DIVERGENCES.md. No STUB(gamma-curve) remains. Diff tests (6, exhaustive eval16 over 65536 per curve) and unit tests pass in release; wasm32 build ok. No changes needed. Note: workspace build was transiently broken by another unit (ps2/emit.rs Mlu import) and cleared.
