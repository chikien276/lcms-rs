//! Rayon scheduler for transforms (feature `threads`). Clean-room: designed only from PLAN 3.9/4.4 and the
//! stride logic of src/cmsxform.c; `plugins/` was not consulted. See `port/progress/scheduler-cleanroom.md`.
//!
//! The call is cut into disjoint stripes by `lcms_core::xform::sched::plan_stripes` (lines, or pixels for a
//! single line). Each stripe runs the kernel closure on a rayon task.
//!
//! * Contiguous output (chunky formats): the output buffer is split with `split_at_mut` and each task gets its
//!   own sub-slice, with the slice's output offset rebased to 0. No unsafe code.
//! * Planar output: the planes of one stripe are interleaved with those of other stripes, so no sub-slice split
//!   exists. It runs serially (overlapping `&mut` views of one buffer would be undefined behaviour).
//! * Overlapping or unrecognised layouts, tiny images and one-worker setups run the kernel once, serially.
#![cfg(feature = "threads")]

use lcms_core::context::Plugin;
use lcms_core::format::Stride;
use lcms_core::xform::sched::{contiguous_out_extent, output_layout, plan_stripes, OutLayout};
use lcms_core::xform::{Scheduler, Transform, WorkSlice};
use lcms_core::Context;
use std::sync::Arc;

/// Default minimum stripe size in pixels. Below this a stripe costs more to dispatch than to run.
pub const DEFAULT_MIN_PIXELS: u32 = 4096;

/// Splits transform calls across rayon threads.
#[derive(Clone, Copy, Debug)]
pub struct RayonScheduler {
    /// `<= 0` means the size of the rayon pool.
    pub max_workers: i32,
    /// Smallest stripe in pixels (see [`DEFAULT_MIN_PIXELS`]).
    pub min_pixels: u32,
}

impl RayonScheduler {
    pub fn new(max_workers: i32) -> Self {
        RayonScheduler { max_workers, min_pixels: DEFAULT_MIN_PIXELS }
    }
    pub fn with_min_pixels(mut self, min_pixels: u32) -> Self {
        self.min_pixels = min_pixels;
        self
    }
}

impl Scheduler for RayonScheduler {
    fn run(
        &self,
        x: &Transform,
        input: &[u8],
        out: &mut [u8],
        ppl: u32,
        lines: u32,
        stride: &Stride,
        kernel: &(dyn Fn(&WorkSlice, &[u8], &mut [u8]) + Sync),
    ) {
        let workers = if self.max_workers > 0 { self.max_workers as usize } else { rayon::current_num_threads() };
        let in_fmt = x.input_format();
        let out_fmt = x.output_format();
        // DIVERGENCE(scheduler-cleanroom): overlapping output layouts run serially instead of racing.
        let layout = output_layout(out_fmt, ppl, lines, stride);
        // Planar output also runs serially: each stripe's bytes are scattered across every plane, and handing
        // tasks overlapping `&mut [u8]` views of the whole buffer is undefined behaviour even when their
        // writes are disjoint. A sound parallel planar path would need per-stripe scratch buffers.
        let stripes = if layout != OutLayout::Contiguous || workers <= 1 {
            Vec::new()
        } else {
            plan_stripes(in_fmt, out_fmt, ppl, lines, stride, workers, self.min_pixels)
        };
        if stripes.len() <= 1 {
            let ws = WorkSlice { in_offset: 0, out_offset: 0, pixels_per_line: ppl, lines, stride: *stride };
            kernel(&ws, input, out);
            return;
        }
        match layout {
            OutLayout::Contiguous => {
                let mut rest: &mut [u8] = out;
                let mut consumed = 0usize;
                rayon::scope(|s| {
                    for ws in stripes {
                        let extent = usize::try_from(contiguous_out_extent(out_fmt, &ws)).unwrap_or(usize::MAX);
                        let skip = ws.out_offset.saturating_sub(consumed).min(rest.len());
                        let (_, tail) = std::mem::take(&mut rest).split_at_mut(skip);
                        let take = extent.min(tail.len());
                        let (mine, tail) = tail.split_at_mut(take);
                        rest = tail;
                        consumed += skip + take;
                        let ws = WorkSlice { out_offset: 0, ..ws };
                        s.spawn(move |_| kernel(&ws, input, mine));
                    }
                });
            }
            _ => unreachable!("only contiguous output is split into stripes"),
        }
    }
}

/// Registers a [`RayonScheduler`] as the context's parallelization plug-in (C: `cmsThreadedExtensions`
/// equivalent). `max_workers <= 0` uses the rayon pool size. `flags` is stored in the entry.
pub fn threaded_extensions(ctx: &mut Context, max_workers: i32, flags: u32) {
    let scheduler = Arc::new(RayonScheduler::new(max_workers));
    let _ = ctx.register(Plugin::Parallelization { max_workers, flags, scheduler });
}
