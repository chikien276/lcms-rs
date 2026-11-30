# scheduler-cleanroom (replaces excluded unit threaded-scheduler)

**Clean-room statement:** nothing under `plugins/` was opened, read, grepped or referenced. The design comes only from PLAN.md 3.9/4.4 and the worker/stride logic of `src/cmsxform.c` (`cmsDoTransformLineStride`, kernels) and the existing Rust runners (closure receives whole buffers and applies `WorkSlice` offsets itself). The split arithmetic below is original.

Files: `lcms-core/src/xform/sched.rs` (new, `pub mod sched` in `xform/mod.rs`), `lcms-std/src/threaded.rs` (feature `threads`), `lcms-std/src/lib.rs` (re-export), `lcms-std/tests/threaded.rs`, `lcms-diff/tests/xform_runners.rs` and `xform/state.rs` tests (signature `+ Sync`).

## Design
- `SerialScheduler` (core, no_std): one kernel call with `WorkSlice{0,0,ppl,lines,stride}` = C's non-threaded `p->xform(...)` call. Registering it equals no scheduler.
- `plan_stripes(in_fmt,out_fmt,ppl,lines,stride,max_stripes,min_pixels)`: units = lines if lines>1, else pixels. `n = min(max_stripes, units, total_pixels/min_pixels)`; if n<=1 one whole slice. Unit k of n gets `total/n` plus one extra for the first `total%n` stripes; start = `k*base + min(k,rem)`. Line split: offsets `start*bytes_per_line_{in,out}`. Pixel split (1 line): offsets `start*pixel_bytes`, where pixel_bytes = bytes_per_sample*(channels+extra) chunky, bytes_per_sample planar (kernel's plane offsets still apply on top). Offsets are computed in u64, falling back to one slice if not a `usize`.
- `output_layout` classifies output as `Contiguous` (chunky or one plane, lines non-overlapping), `Planar` (several planes, bytes disjoint: line pitch holds all planes, or one plane holds all lines, and plane pitch >= row), or `Overlapping` (-> serial).
- `RayonScheduler` (std, `threads`): `rayon::scope`. Contiguous: `split_at_mut` sub-slices per stripe with `out_offset` rebased to 0 (no unsafe). Planar: `SendPtr` (the only unsafe, PLAN 4.4) gives each task the whole output buffer; stripes touch disjoint bytes. `threaded_extensions(ctx, max_workers, flags)` registers it. `max_workers <= 0` = rayon pool size; default min stripe 4096 px.

## Tests (all pass, --release)
- core: 4 `sched` unit tests (cover-all/offset arithmetic, pixel split, min_pixels, layouts).
- lcms-std `tests/threaded.rs` (8): direct == SerialScheduler == RayonScheduler (workers 2,3,4,7, min_pixels 1) bit-for-bit, whole poisoned buffers compared, random sizes/strides/padding, single-line and multi-line, formats RGB8->CMYK8, RGB16 cached, RGB16 planar, RGB8 planar->CMYK8 planar cached, mixed planar/chunky, RGBA alpha copy (FLAGS_COPY_ALPHA), overlap fallback, extension registration. They use real built-in kernels through `Transform::from_parts_for_tests`, so no wave-13 dependency; no #[ignore] needed.
- `miri_planar_stripes` exercises the SendPtr path with tiny sizes. Miri is NOT installed on this stable toolchain (`cargo miri` unavailable), so it was only run as a normal test. Run `cargo +nightly miri test -p lcms-std --features threads miri_planar` where nightly exists.
- xform_runners diff tests still pass (8/8); wasm32 no_std core build OK; workspace builds.

## Notes
- DIVERGENCE: `Scheduler::run` kernel param gained `+ Sync`; overlap layouts run serially (see DIVERGENCES.md).
- Planar stripes create overlapping `&mut [u8]` over the whole buffer in different tasks while only disjoint bytes are written. This is the PLAN 4.4 design but is formally questionable under Stacked Borrows; verify with Miri (tree borrows) when nightly is available.
- Cache note: kernels' per-call pixel cache starts fresh per stripe; outputs proved identical in tests.
- STUB(threaded-scheduler): none existed in the tree except the module header in threaded.rs, now replaced.

## Orchestrator follow-up (wave 12-13 verification)

The planar path that gave each rayon task `&mut` access to the whole output buffer through `SendPtr` was removed:
several live `&mut [u8]` over the same memory is undefined behaviour in Rust even with disjoint writes (Miri would
flag it). Planar output now runs serially; only contiguous (chunky) output is split, via safe `split_at_mut`.
`lcms-std` contains no `unsafe` code. A sound parallel planar path would need per-stripe scratch buffers.
