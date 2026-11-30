# test-parametric-oracles report

Files: lcms-rs/lcms-core/tests/parametric_oracles.rs, lcms-rs/lcms-diff/tests/testbed_parametric_oracles.rs.

Ported (testcms2.c): Gamma, CIE122, IEC61966_3, IEC61966_21, param_5..8, sigmoidal, CheckSingleParametric, CheckParametricToneCurves (types 1-8, 108, exact C params). Oracles evaluate in f64 via libm pow/log10 and cast to f32.

Tests: core 1 pass. Diff 1 pass: Rust vs C `cmsEvalToneCurveFloat` bit-exact for +-Type on 1001 + 65536 + 4 float inputs per type, plus the oracle/inverse round trip run against the C curves.

No DIVERGENCE, no STUBs created or resolved (no STUB(test-parametric-oracles) markers existed).
Open: the oracles are static test code with no C-reachable counterpart; the diff test carries a copy of them. If wasm32 build output is blank above, see Issues.

## Review
Checked all 11 functions against testcms2.c 2882-3153; branches and params match. Fixed one fidelity bug: `sigmoidal` computed `1 - x` in f64, but C evaluates it in f32 (float x, int 1); now `(1.0f32 - x) as f64` in both the core test and the diff copy. Other oracles verified (double math, f32 cast, f32 `i/1000`). Tests (release) pass; wasm32 core build OK. No DIVERGENCE, no STUBs.
