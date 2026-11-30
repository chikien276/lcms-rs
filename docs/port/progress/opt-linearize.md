# opt-linearize

Files: lcms-rs/lcms-core/src/opt/linearize.rs (new body), lcms-rs/lcms-core/src/opt/mod.rs (STUB(opt-linearize) forwarder now calls linearize::optimize_by_computing_linearization), lcms-rs/lcms-diff/c/shim_opt.c (appended ref_linearize), lcms-rs/lcms-diff/tests/opt_linearize.rs, port/DIVERGENCES.md.

Ported: OptimizeByComputingLinearization (reuses is_degenerated, slope_limiting, xform_sampler16, fix_white_misalignment, Prelin8, Prelin16).

Tests: 2 unit tests, 4 differential tests (8-bit and 16-bit proptests of 400 cases each, format rejections, smooth gamma). Compared bit-exact: return value, flags, stage count, prelin curve tables, CLUT table, eval16 output. All pass in release.

Divergences: see DIVERGENCES.md (non-3 channels returns false; evaluator rebuilt after white fixup).

STUBs resolved: STUB(opt-linearize). Created: none.

Open issues: lcms-diff/c/shim_xform.c (another unit) failed to compile with the host clang (incompatible function pointer types, hard error); I built with CFLAGS=-Wno-incompatible-function-pointer-types to run my tests.

## Review
Line-by-line check against OptimizeByComputingLinearization: all branches present (format gates, colorspace, degenerate last curve stage, gray ramp via f64->f32, quick_saturate_word, slope limiting, monotonic/degenerate checks, reverse_ex, dup+insert, CLUT resample, 8/16-bit evaluator, absolute-intent flag, white fixup). No STUB markers remain. Divergences documented. Diff tests (4) pass in release; wasm32 build OK. No fixes needed. Note: shim_xform.c host-clang issue is outside this unit.
