# gamma-smooth
Files: lcms-core/src/gamma/smooth.rs (smooth2, ToneCurve::smooth), lcms-core/src/lib.rs (removed STUB should_panic test), lcms-diff/c/shim_gamma.c (ref_smooth2), lcms-diff/tests/gamma_smooth.rs.
Ported: smooth2, cmsSmoothToneCurve (f32 arithmetic, C operation order, 1-based arrays, negative-lambda notCheck quirk replicated).
Tests: 3 unit tests; 5 diff tests (all-lambda grid on gamma tables incl. 3/4/4097/4100 entries, degenerate tables, 3 proptests of 3000 cases incl. direct smooth2 bit compare). All pass, bit-exact vs C.
DIVERGENCE(gamma-smooth): C error log messages not emitted (ToneCurve has no context). Return values/tables identical. Listed in DIVERGENCES.md.
STUB resolved: STUB(gamma-smooth). Open issues: none (workspace build briefly failed in ps2/clut.rs from another unit, transient).

## Review
Reviewed smooth2 and cmsSmoothToneCurve line by line against C: f32 arithmetic, association order, lambda double compare, 1-based indexing, notCheck quirk, thresholds all match. Diff tests (5) and unit tests pass in release; wasm32 and workspace build OK; no STUB markers remain. The log-message divergence is acceptable. No changes needed. Verdict: pass.
