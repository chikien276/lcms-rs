# core-numeric

Files: lcms-rs/lcms-core/src/fixed.rs, lcms-rs/lcms-core/src/math.rs (STUBs replaced).

Ported (C name -> Rust): _cmsQuickFloor/_cmsQuickFloorWord/_cmsQuickSaturateWord, _cmsToFixedDomain/_cmsFromFixedDomain,
FIXED_TO_INT/FIXED_REST_TO_INT/ROUND_FIXED_TO_INT, _cmsALIGNLONG/_cmsALIGNMEM, MAX_ENCODEABLE_*, MATRIX_DET_TOLERANCE,
FROM_8_TO_16/FROM_16_TO_8, _cms8Fixed8toDouble/_cmsDoubleTo8Fixed8/_cms15Fixed16toDouble/_cmsDoubleTo15Fixed16,
_cmsAdjustEndianess16/32/64 (64 returns value), FromFloatTo16, From16ToFloat, _cmsQuantizeVal, LinearInterp (lerp_u16),
fclamp. math: pow exp log log10 sqrt cbrt floor ceil fabs sin cos atan atan2 powf floorf ceilf (+ fabsf sqrtf sinf fmod).
Rust names: see PLAN 4.1 (u8f8_to_double, s15f16_to_double, double_to_s15f16, double_to_u8f8, from_float_to_16, from_16_to_float).

Tests: 11 pass (cargo test -p lcms-core --lib fixed:: / math::). lcms-diff has no build.rs yet, so goldens are
C-captured FNV-1a hashes over large input sets (up to 2M cases, exhaustive over u16/u8 where applicable), built from
src/*.c on arm64 macOS. Convert to lcms-diff proptests once diff-harness exists.

FIDELITY/DIVERGENCE: none. Adjust_endianess always swaps (matches C without CMS_USE_BIG_ENDIAN). PTR_ALIGNMENT = size_of::<usize>().
Out-of-range double->int casts saturate in Rust (UB in C, D9).
Note: fclamp/lerp_u16 live in fixed (intrp units should import them from there).
wasm32 build: target not installed (no rustup), skipped; code uses only core + libm.
STUBs created: none. Open issues: none.

## Review

Reviewer checked every function in fixed.rs and math.rs line by line against lcms2_internal.h, cmsplugin.c, cmslut.c and cmsintrp.c. All match: quick_floor magic constant and arithmetic shift, quick_floor_word u16/u32 truncation, saturate NaN ordering, fixed-domain ops, FROM_16_TO_8, 8.8/15.16 conversions, quantize_val (f64 promotion), lerp_u16 wrapping, fclamp ternary, f32*f64 promotion in from_float_to_16. Each fn has a `/// C:` line; no_std and forbid(unsafe) respected; math goes through libm.
Tests: 11 fixed::/math:: tests pass. Two failures in cfmt::tests (f_and_e, g_basics) belong to another unit.
wasm32 build not verified (target not installed). No changes made by reviewer.
Note: tests are hash goldens only, no live differential test yet (diff-harness pending).

## Differential follow-up
lcms-diff/tests added (see port/progress/diff-followup-wave12.md); all bit-exact vs C, no mismatches, no Rust changes.
