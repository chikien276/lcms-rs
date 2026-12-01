# system-libm (follow-up task)

## Files touched
- lcms-rs/lcms-core/src/math.rs (feature-switched wrappers; new `math::sys` audited FFI module; compile_error! on wasm32)
- lcms-rs/lcms-core/src/lib.rs (forbid/deny unsafe_code switched on the feature), lcms-core/Cargo.toml (feature `system-libm`, off by default)
- lcms-rs/lcms-std/Cargo.toml (feature `system-libm`, default ON; disable with `default-features = false`)
- lcms-rs/lcms-diff/Cargo.toml (default feature `system-libm`; lcms-std dev-dep with default-features = false), build.rs (`build_stock`), src/libm_export.rs (lcmsref_* now forward to `lcms_core::math`, so shimmed comparisons hold in both modes), tests/smoke.rs (expected value via lcms_core::math::pow), tests/stock_c_fidelity.rs (new)
- lcms-diff/tests/core_mtrx.rs: `b1` NaN canonicalizer now tests the bit pattern instead of `is_nan()` (see below). Assertions unchanged.
- port/PLAN.md: 4.1 rule 5, 4.4, 4.7 (two reference builds).

## Design
- `math::*` -> `libm::*` (default) or `sys::*` (extern "C" pow, exp, log, log10, sqrt, cbrt, floor, ceil, fabs, sin, cos, atan, atan2, fmod, powf, floorf, ceilf, fabsf, sqrtf, sinf). Unsafe is confined to `math::sys` with a SAFETY note; links `-lm` explicitly on non-Apple unix.
- Stock C: separate static lib `lcms2stock` built from unmodified src/*.c, no ref_libm.h. Symbols prefixed `lcmsstock_` via `-D` macros generated from `nm -g` of pass-1 objects (robust; no header guessing). Verified: no unprefixed defined symbol in the archive.

## Tests (release)
- stock_c_fidelity: 6 tests, all pass (curves 20 types x params, f32 + exhaustive u16; srgb<->Lab16/f32 x 4 flag sets x 4 intents; test3/4/5+crayons fixtures x intents x flags both directions and vs sRGB; gamma detect; BP + dest BP; CIECAM02 ~2900 fwd + rev points over 144 viewing conditions).
- Full `cargo test --release --workspace`, lcms-std with and without system-libm, lcms-diff `--no-default-features` (libm-crate mode), lcms-core `--features system-libm`, wasm32 no_std build: all pass (cargo test --release --workspace --no-fail-fast: 0 failures; lcms-std with/without system-libm ok; lcms-core --features system-libm ok; wasm32 no_std build ok; `--features system-libm` on wasm32 correctly hits compile_error!).

## Real mismatch found and resolved
- CIECAM02 forward differed by 1 ulp from stock C on macOS/arm64. Cause: Apple clang defaults to -fno-math-errno and folds `pow(x, 0.5)` into `sqrt(x)` (not bit-equal to libm pow). Not a port bug. Stock build now passes `-fmath-errno` (ISO C / GCC-Linux default), documented in PLAN 4.7. After that every stock comparison is bit-exact.
- gamma_parametric (shimmed) failed for type -7 in system-libm mode: LLVM rewrote the constant-base `pow(10.0, x)` call in Rust into `exp10(x)` (1 ulp off libm pow), which stock C never does. Fix: the transcendental `math::sys` wrappers are `#[inline(never)]` (exact ones - sqrt/floor/ceil/fabs - stay inline). stock_c_fidelity also now compares 60 random parameter sets per curve type.
- core_mtrx `vec_ops` (shimmed) started failing once `sqrt` became a visible libm call: LLVM treats NaN payloads as unspecified and folded `if x.is_nan() {NAN} else {x}` to `x`, so a NaN payload leaked. Fixed in the test helper only (bit-pattern NaN check); no library change.

## DIVERGENCES / STUBs
None. No FIDELITY tolerances.

## Open issues
- `nm` must be on PATH for the lcms-diff build (all platforms with a C toolchain have it). MSVC targets are not supported by the stock build.
- A C build with -fno-math-errno (Apple clang default) can differ from lcms-core by 1 ulp in pow(x,0.5)-style spots; this is inherent and documented.
- wasm32 keeps the libm crate; the `wasm` golden vectors are unchanged.
