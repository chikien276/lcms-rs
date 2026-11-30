# types-curves

Files touched:
- lcms-rs/lcms-core/src/tagtypes/curves.rs (replaces the STUB(types-curves) file)
- lcms-rs/lcms-diff/c/shim_cmstypes.c (appended section `types-curves`; the file still replaces src/cmstypes.c)
- lcms-rs/lcms-diff/tests/types_curves.rs (new)
- port/DIVERGENCES.md (appended section `types-curves`)
- port/progress/types-curves.md (this file)

Functions ported (C names, src/cmstypes.c):
- Type_Curve_Read -> `read_curve`; Type_Curve_Write -> `write_curve`; Type_Curve_Dup/Free -> `CurveHandler::dup` (Clone) and Drop
- DecideCurveType -> `decide_curve_type(icc_version: f64, &TagValue) -> TagTypeSig` (matches TagDescriptor.decide_type)
- Type_ParametricCurve_Read -> `read_parametric_curve`; Type_ParametricCurve_Write -> `write_parametric_curve`; Dup/Free -> `ParametricCurveHandler`
- ParamsByType -> `PARAMS_BY_TYPE_READ = [1,3,4,5,7]`, `PARAMS_BY_TYPE_WRITE = [0,1,3,4,5,7]`
- Handler structs `CurveHandler` (sig CURVE) and `ParametricCurveHandler` (sig PARAMETRIC_CURVE) implement TagTypeHandler, for the type registry to add.

Tests added and results (cargo test --release):
- lcms-core unit tests in tagtypes::curves: 6, all pass (curv linear/gamma/table, limits, para round trip, refusals, decide, handlers).
- lcms-diff/tests/types_curves.rs: 8, all pass in about 2 s:
  - curv_exhaustive_count_short_payload: every count 0..=0x8000 with a short payload.
  - para_exhaustive_type_u16: every u16 ICC type, full and truncated parameter blocks.
  - curv_read_random, para_read_random: 20000 cases each, through the handler trait. Accept/reject, stream position, n_items, table, segments, eval16 samples and written bytes are compared.
  - build_write_decide_random: 20000 cases over gamma, parametric types -5..=7 with 15.16 half-step parameters, tabulated16 and tabulated float curves. Compares the C and Rust builders, the curv and para writers, Dup and DecideCurveType for versions {2.1, 3.9999, 4.0, 4.4, 0, -1, 5, NaN}.
  - curve_edge_cases and params_by_type_matches_c_read_lengths.
- Verified: cargo build --workspace OK; cargo build -p lcms-core --target wasm32-unknown-unknown --no-default-features OK; clippy clean for my files.

FIDELITY / DIVERGENCE notes:
- DIVERGENCE(types-curves): Type_ParametricCurve_Write on a table-only curve (no segments) dereferences a NULL segment array in C. Rust returns Err(UnknownExtension). The C writer is never called on such curves in the tests.
- Replicated quirk: DecideCurveType sends a sampled single segment (type 0) to `para`, and the para writer then fails. Same as C.
- Replicated: curv Count > 0x7FFF fails with no log; Count in 32761..=0x7FFF fails after the count, before any entry is read (C table allocation limit 32760).
- Test-only: C leaves segment Params beyond the type's count uninitialised, so the comparison only checks the parameters each type uses (1,3,4,5,7; 5 for float types 6..9).

STUBs: resolved STUB(types-curves) (curves.rs). None created. No #[ignore] tests were waiting on this unit.

Open issues / notes for other units:
- types-type-registry: add rows for CurveHandler and ParametricCurveHandler to SUPPORTED_TAG_TYPES (not touched here; registry.rs is still a stub).
- HandlerCx.icc_version is u32 in tagtypes/mod.rs (PLAN 3.8 says f64). Curves do not use it, so it was left unchanged.
- AGENTS.md (the global instruction says to read it first) does not exist in this repository. PLAN.md already records this.

## Review
Reviewed curves.rs line by line against Type_Curve_*, DecideCurveType, Type_ParametricCurve_* in src/cmstypes.c. All branches present, no STUB left, DIVERGENCE recorded. Diff tests (8) and unit tests pass in release; wasm32 and workspace builds OK. No changes needed.
