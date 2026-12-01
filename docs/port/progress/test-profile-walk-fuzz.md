# test-profile-walk-fuzz

Files: lcms-rs/lcms-core/src/walk.rs (new, `pub mod walk` #[doc(hidden)] in lib.rs), lcms-rs/lcms-core/tests/walk.rs,
lcms-rs/lcms-diff/tests/walk_fuzz.rs, lcms-rs/fuzz/Cargo.toml and fuzz/fuzz_targets/{profile_all, profile_roundtrip,
transform_build, pipeline_eval, tag_types, cgats_parse, postscript, cube_parse, it8_roundtrip}.rs.

Ported (fuzzers.c): ReadAllTags, ReadAllRAWTags, FetchInfo, FetchAllInfos, ReadAllLUTS, GenerateCSA, GenerateCRD,
drive_profile, LLVMFuzzerTestOneInput (fuzz_profile_all). Extra drivers for the other 8 targets live in walk.rs
so tests and cargo-fuzz share them (no_std + alloc, wasm builds).

Tests: 5 in lcms-core/tests/walk.rs (fixtures + alltags seed corpus embedded, mutation sweep) pass; 2 diff tests
(open result, tag count, ReadAllTags stop index, raw tag sizes, TAC bits, CSA/CRD sizes vs C on 11 inputs and 200
mutated test5.icc variants) pass. Fuzz crate `cargo check` passes (not run under libFuzzer).

DIVERGENCE: none. STUBs resolved: STUB(test-profile-walk-fuzz) in fuzz/profile_all.rs.
Open: `cargo build --workspace` fails in lcms-wasm (7 errors, not this unit's files).

## Review
Checked walk.rs against fuzzers/fuzzers.c: all 9 listed functions present with C: docs and no missing branches (4 intents x 3 LUT kinds, black point, TAC, CSA/CRD size-then-fill). Extra 8 fuzz targets present and wired in fuzz/Cargo.toml. No STUB markers remain; no unsafe; no_std+alloc; wasm32 build passes. Ran lcms-core tests/walk.rs (5 pass) and lcms-diff walk_fuzz (2 pass) in release; fuzz crate cargo check OK; cargo build --workspace now succeeds. No changes needed.
