# test-reverse-interp
Files: lcms-rs/lcms-core/tests/reverse_interp.rs, lcms-rs/lcms-diff/tests/test_reverse_interp.rs
Ported: CheckReverseInterpolation3x3, CheckReverseInterpolation4x3 (using Pipeline::eval_reverse_f32).
Tests: 2 unit + 2 diff (bit-exact replay incl. forward feasibility), all pass in release.
DIVERGENCE: none. STUBs: none created/resolved.
Note: Rust API takes result of n_in length; tests use [f32;4] buffers, with Result[3]=K as in C.

## Review
Checked line by line vs testcms2.c (tables, sequencing, K handling, hint chaining, thresholds). Faithful; unit and diff tests pass in release; wasm32 build ok. No changes needed.
