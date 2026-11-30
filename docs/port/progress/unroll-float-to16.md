# unroll-float-to16 report

## Files
- `lcms-rs/lcms-core/src/pack/unroll_f2_16.rs`: replaced the STUB body.
- `lcms-rs/lcms-diff/c/shim_pack.c`: appended `ref_run_unroll_f2_16(which, fmt, w, accum, stride)` (zeroed `_cmsTRANSFORM`, InputFormat set).
- `lcms-rs/lcms-diff/tests/unroll_f2_16.rs`: new differential tests.
- No changes to `pack/mod.rs` (already declares the module).

## Functions ported (7)
`UnrollLabDoubleTo16`, `UnrollLabFloatTo16`, `UnrollXYZDoubleTo16`, `UnrollXYZFloatTo16`, `UnrollDoubleTo16`, `UnrollFloatTo16`, `UnrollDouble1Chan`
-> `unroll_lab_double_to_16`, `unroll_lab_float_to_16`, `unroll_xyz_double_to_16`, `unroll_xyz_float_to_16`, `unroll_double_to_16`, `unroll_float_to_16`, `unroll_double_1chan` (all `Unroll16` signature). Double/Float share one generic body (`unroll_generic`).

## Fidelity notes
- Double variant narrows through f32 as C does (`v = (cmsFloat32Number) double`); multiply by 655.35/65535.0 in f64; `quick_saturate_word`.
- Stride divided by PixelSize (0 bytes -> 8) for the generic ones; Lab/XYZ planar use byte stride unchanged.
- SwapFirst rotation only when Extra==0, guarded for nChan==0.
- Reads are bounds-checked (panic instead of C UB). No DIVERGENCE entries.

## Tests
- Diff (`cargo test -p lcms-diff --test unroll_f2_16`): proptest 5000 cases each (PT_CASES env overrides) for double/float generic (random colour space, 1..15 channels, extra, planar, swap, swapfirst, flavor, strides, NaN/inf/out-of-range values), Lab/XYZ f32/f64 chunky+planar, Double1Chan; plus known-format test. Bit-exact on w[16] and returned offset.
- No ignored STUB tests existed.

## STUBs
Resolved: `pack/unroll_f2_16.rs`. Created: none.

## Open issues
- `pack/unroll_float.rs` (other unit) imports `crate::format::MAX_CHANNELS`, which is private; it broke the lcms-core build temporarily (not mine).
- lcms-diff test binaries need `extern crate lcms_diff;` to link the C archive if they use no other lcms_diff item.

## Review
Reviewed line by line against cmspack.c: all 7 functions match (f32 narrowing in the double variant, f64 multiply, Stride/PixelSize, ExtraFirst, SwapFirst rotation, return offsets). No STUB markers left, no divergences needed. Diff tests run and pass (5 tests, ~78s in debug). Workspace and wasm32 builds OK. Verdict: pass, no changes.
