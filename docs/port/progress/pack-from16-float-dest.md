# pack-from16-float-dest report

Files: lcms-rs/lcms-core/src/pack/from16_float.rs (replaced STUB), lcms-rs/lcms-diff/c/shim_pack.c (appended REF_PACK wrappers), lcms-rs/lcms-diff/tests/pack_from16_float.rs (new).

Ported (cmspack.c): PackLabDoubleFrom16, PackLabFloatFrom16, PackXYZDoubleFrom16, PackXYZFloatFrom16, PackDoubleFrom16, PackFloatFrom16 (snake_case `pack_*_from16`).

Tests: 2 unit tests; 3 diff tests: generic (100k proptest cases, nchan 1..15, extra 0..2, all flag bits, ink/non-ink spaces, random prefilled buffer, strides 0..63), lab_xyz (100k cases, planar/chunky, extra 0..3), and an exhaustive single-channel test over all u16 and flag combos (#[ignore], slow). Bit-exact on the return offset and the entire buffer. All pass.

Fidelity: Reverse = maximum - w/maximum, the swap1 memmove rotate (guarded for nChan == 0), u32 planar index arithmetic, f64 math with narrowing at store are all preserved. No DIVERGENCE entries. Out-of-bounds buffer accesses panic instead of UB (test inputs stay in bounds).

STUBs: resolved STUB(pack-from16-float-dest); none created. Open issues: none.

## Review
Reviewed all six functions line by line against cmspack.c: branches, u32 planar index arithmetic, Reverse quirk, swap1 memmove rotate, f64 intermediates with narrowing at store, advance offsets all match. No STUB markers remain. Diff tests (generic, lab_xyz, exhaustive single-channel with --include-ignored) and unit tests pass; wasm32 no_std build OK. No changes needed.
