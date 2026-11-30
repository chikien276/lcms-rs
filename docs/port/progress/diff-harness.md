# diff-harness report

## Files
lcms-rs/lcms-diff/{Cargo.toml (build.rs, cc build-dep, proptest as normal dep), build.rs, c/ref_libm.h, c/shim_pack.c, c/shim_intrp.c, src/{lib,libm_export,ffi,cmp,strat}.rs, tests/smoke.rs}

## What it does
- build.rs: cc-compiles src/*.c only (no plugins): -O2 -std=c99 -ffp-contract=off -fno-fast-math -fno-strict-aliasing -DCMS_NO_REGISTER_KEYWORD, `-include c/ref_libm.h`; -msse2 -mfpmath=sse only on x86_64. FAST_FLOOR/NO_HALF/BIG_ENDIAN undefined.
- ref_libm.h: routes pow exp log log10 sqrt cbrt sin cos atan atan2 floor ceil fabs powf floorf ceilf and time() to lcmsref_*. Rust exports (libm crate) with per-function call counters (`call_count(name)`, `reset_counters()`).
- Fixed clock: `lcmsref_time`, default 1_700_000_000 (`set_fixed_time`). Profile creation dates and saved profiles are deterministic.
- Shim convention: any c/shim_<x>.c that `#include "../../../src/cmsX.c"` REPLACES cmsX.c in the build (build.rs parses the include) and may export `ref_*` wrappers of statics. Provided: shim_pack.c (ref_UnrollChunkyBytes), shim_intrp.c (ref_LinLerp1D, ref_Eval1Input). Later units add shims/decls in ffi.rs.
- ffi.rs: hand-written decls (sRGB profile, save to mem, MD5 ID, tone curves, shim exports) + `save_profile_to_vec`.
- cmp.rs: bits_eq / first_mismatch / hex_window / ulp_diff / bytes_eq, macros `assert_bits_eq!`, `assert_ulps!`.
- strat.rs: fmt_strategy (composed from bit layout, independent of TYPE_* consts which core-pixel-format has not filled yet), named_formats, pixel_size, pixels_strategy, float_pixels_strategy, edge_f32/edge_u16.

## Tests (8 pass): cmp unit tests (3); smoke.rs: sRGB profile via FFI, libm routing counter (pow count>0 and bit-equal to libm::pow), fixed clock date + byte-identical saved profiles, shim symbols link, fmt strategy proptest.

## Notes
- Mac arm64 / Apple clang: builds and passes. wasm32 check of lcms-core: see run output below in orchestrator (target availability not verified by rustup, not installed to avoid toolchain changes).
- time() is redirected via ref_libm.h force-include (#define time lcmsref_time) rather than -Dtime.
- No `capture` bin or golden vectors yet (PLAN mentions `cargo run -p lcms-diff --bin capture`); not in this unit's list.
- fmt_strategy does not yet enumerate all TYPE_* constants; update once core-pixel-format lands.
## STUBs: none. Open: x86-64 -msse2 flags untested on this host.

## Review
- Reviewed all files against PLAN 4.x and the spec; 8 tests re-run and pass (cargo test -p lcms-diff). wasm32 target not installed (rustup absent): skipped.
- Fixed: `cmp::ulp_diff` could overflow i64 in the subtraction for opposite-extreme f64 values (debug panic); now computed in i128.
- Note: C also calls sqrtf/fabsf/gmtime, which are not routed (sqrtf/fabsf are exact IEEE ops, gmtime is deterministic given the fixed clock); acceptable.
- Note: `ffi::Tm` layout matches glibc/Darwin 64-bit only. No STUBs, no unsafe policy issues (std dev crate).
