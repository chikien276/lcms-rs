# xform-runners

Files: lcms-core/src/xform/run.rs (replaces STUBs), lcms-diff/c/shim_xform.c (replaces src/cmsxform.c in the C build), lcms-diff/tests/xform_runners.rs, docs/port/DIVERGENCES.md.

Ported (C names): FloatXFORM, NullFloatXFORM, NullXFORM, PrecalculatedXFORM, TransformOnePixelWithGamutCheck, PrecalculatedXFORMGamutCheck, CachedXFORM, CachedXFORMGamutCheck, cmsDoTransform (`apply`), cmsDoTransformStride (`apply_stride`, new), cmsDoTransformLineStride (`apply_line_stride`), UnrollNothing, PackNothing, ParalellizeIfSuitable (`parallelize_if_suitable` returns the SchedulerEntry; `dispatch` runs the scheduler with the real kernel as worker), apply_in_place.

API for xform-create: kernels are `pub fn` in `xform::run` (`float_xform`, `null_float_xform`, `null_xform`, `precalculated_xform`, `precalculated_xform_gamut_check`, `cached_xform`, `cached_xform_gamut_check`) to use as `Kernel::Builtin(..)`; `unroll_nothing`/`pack_nothing` as `Formatter::In16/Out16`; `transform_one_pixel_with_gamut_check(&Transform,&[u16;16],&mut [u16;16])` for the cache seed. `Transform::from_parts_for_tests` and `set_worker_for_tests` are doc(hidden) test constructors.
Scheduler closure contract: it receives the whole buffers and applies the WorkSlice byte offsets itself.

Tests (8, all pass, --release): proptests 1500 cases each x 3 entry points x 7 kernels x scenarios (chunky/planar/alpha-copy/float/double/line padding, poisoned output, custom alarm codes, cache seed) bit-exact vs C; one-pixel gamut stale-lane test; cache==uncached; scheduler split; in-place; nothing formatters.
Fidelity: wIn/wOut persist across pixels and lines; cache compares full 16 lanes; alarm f32 division; alarm codes read at run time.
Open: Transform accessor/end-to-end diff tests still wait for xform-create (no Transform::new yet). No STUB(xform-runners) #[ignore] tests existed.

## Review
Reviewed run.rs line by line against src/cmsxform.c (cmsDoTransform*, FloatXFORM, NullFloatXFORM, NullXFORM, PrecalculatedXFORM, TransformOnePixelWithGamutCheck, gamut/cached variants). No functional differences found: wIn/wOut persistence, full-16-lane cache compare, alarm f32 division, `> 0.0` / `>= 1` thresholds, u32 wrapping plane size, size_t line strides all match. Rebuilt workspace, ran xform_runners (8 pass, release) and the wasm32 no_std build: all OK. No STUB(xform-runners) markers remain. No edits needed.
