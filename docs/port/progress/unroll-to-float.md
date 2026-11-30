# unroll-to-float report

## Files
- `lcms-rs/lcms-core/src/pack/unroll_float.rs` (replaced STUB)
- `lcms-rs/lcms-diff/c/shim_pack.c` (appended `ref_Unroll*ToFloat` wrappers and `ref_lab4toFloat`)
- `lcms-rs/lcms-diff/tests/unroll_float.rs` (new)
- `port/DIVERGENCES.md` (appended)

## Ported (src/cmspack.c)
Unroll8ToFloat, Unroll16ToFloat, UnrollFloatsToFloat, UnrollDoublesToFloat, UnrollLabDoubleToFloat, UnrollLabFloatToFloat, UnrollXYZDoubleToFloat, UnrollXYZFloatToFloat, lab4toFloat, UnrollLabV2_8ToFloat, UnrollALabV2_8ToFloat, UnrollLabV2_16ToFloat. Rust names: `unroll8_to_float`, ..., `lab4_to_float`. All use the `UnrollF` signature.

## Fidelity notes
- Precision per C: f32 for 8/16/float paths; f64 for double paths, narrowed at the end. Lab float: `(f32 + 128.0f32) as f64 / 255.0`; XYZ float and Lab float L divide in f64 (C promotes to double).
- Planar index arithmetic in u32 with wrapping_mul; buffer reads are bounds-checked slices (panic instead of OOB).

## Tests
- Unit tests in module (4).
- Diff tests (`cargo test -p lcms-diff --test unroll_float`): proptest 1e5 cases for each of the 8 generic/Lab/XYZ unrollers over random format words (planar, swap, swapfirst, flavor, premul, extra, ink spaces) with bit-exact comparison of output floats and consumed byte count; lab4toFloat proptest; exhaustive 2^16 per word position for LabV2_16, 2^8 per byte for LabV2_8 and ALabV2_8. NaN inputs excluded (payload not compared).

## DIVERGENCE
- nChan==0 && SwapFirst && Extra==0 (C UB). See DIVERGENCES.md.

## STUBs
- Resolved: STUB(unroll-to-float) in pack/unroll_float.rs. Created: none.

## Open issues
- Diff test files must `use lcms_diff as _` to link the C archive if they use no other lcms_diff item.
- Shared shim_pack.c is edited concurrently by several units; my block was briefly clobbered once and re-added.

## Review
Line-by-line against src/cmspack.c: all 12 functions present with `/// C:` docs, no STUB markers left. Precision matches C (f32 paths, f64 double paths, Lab/XYZ float promoted to f64 for the division, `+128` in f32), planar index math wraps in u32, constants verbatim. The single DIVERGENCE (nChan==0 && SwapFirst) is recorded in DIVERGENCES.md and tagged in code. no_std and unsafe clean. Ran: 14 diff tests pass (bit-exact), 4 lib unit tests pass, wasm32 no_std build clean. No changes needed.
