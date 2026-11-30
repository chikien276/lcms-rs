//! Rayon scheduler for transforms (feature `threads`). Clean-room: designed only from PLAN 3.9/4.4 and the
//! stride logic of src/cmsxform.c; `plugins/` was not consulted. See `port/progress/scheduler-cleanroom.md`.
//!
//! The call is cut into disjoint stripes by `lcms_core::xform::sched::plan_stripes` (lines, or pixels for a
//! single line). Each stripe runs the kernel closure on a rayon task.
//!
//! * Contiguous output (chunky formats): the output buffer is split with `split_at_mut` and each task gets its
//!   own sub-slice, with the slice's output offset rebased to 0. No unsafe code.
//! * Planar output: the planes of one stripe are interleaved with those of other stripes, so no sub-slice split
//!   exists. Tasks receive the whole buffer through [`SendPtr`] and the kernel writes only its stripe's bytes.
//! * Overlapping or unrecognised layouts, tiny images and one-worker setups run the kernel once, serially.
#![cfg(feature = "threads")]
#![allow(unsafe_code)]

use lcms_core::context::Plugin;
use lcms_core::format::Stride;
use lcms_core::xform::sched::{contiguous_out_extent, output_layout, plan_stripes, OutLayout};
use lcms_core::xform::{Scheduler, Transform, WorkSlice};
use lcms_core::Context;
use std::sync::Arc;

/// Default minimum stripe size in pixels. Below this a stripe costs more to dispatch than to run.
pub const DEFAULT_MIN_PIXELS: u32 = 4096;

/// Raw pointer to the output buffer that may cross threads. See the SAFETY notes at the use sites.
pub(crate) struct SendPtr {
    ptr: *mut u8,
    len: usize,
}

// SAFETY: `SendPtr` is only a base pointer and a length. It is handed to tasks of one `rayon::scope` that all
// end before `run` returns, so the pointee outlives every use. Tasks only touch the bytes of their own stripe
// (see `RayonScheduler::run`), so no byte is accessed by two threads and `u8` has no thread affinity.
unsafe impl Send for SendPtr {}
// SAFETY: sharing `&SendPtr` only lets tasks copy the pointer out; the pointee rules above apply.
unsafe impl Sync for SendPtr {}

impl SendPtr {
    pub(crate) fn new(buf: &mut [u8]) -> Self {
        SendPtr { ptr: buf.as_mut_ptr(), len: buf.len() }
    }

    /// Rebuilds the whole output buffer for one task.
    ///
    /// # Safety
    /// The original buffer must still be alive and exclusively reserved for this scope. The caller must only
    /// write the bytes of a stripe that no other live slice from this pointer writes or reads.
    pub(crate) unsafe fn slice(&self) -> &mut [u8] {
        // SAFETY: pointer and length come from a live `&mut [u8]` (see `new`); the caller upholds the
        // disjoint-stripe requirement above.
        unsafe { std::slice::from_raw_parts_mut(self.ptr, self.len) }
    }
}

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
        let stripes = if layout == OutLayout::Overlapping || workers <= 1 {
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
            _ => {
                let base = SendPtr::new(out);
                let base = &base;
                rayon::scope(|s| {
                    for ws in stripes {
                        s.spawn(move |_| {
                            // SAFETY: `base` wraps `out`, which `run` borrows mutably for the whole scope and
                            // which is not touched by anything else meanwhile. `plan_stripes` makes the
                            // stripes disjoint in pixels, and `output_layout` returned `Planar`, which
                            // guarantees that distinct (line, plane, pixel) positions map to distinct output
                            // bytes. The kernel writes only the positions of `ws`, so no byte is accessed by
                            // two tasks.
                            let whole = unsafe { base.slice() };
                            kernel(&ws, input, whole);
                        });
                    }
                });
            }
        }
    }
}

/// Registers a [`RayonScheduler`] as the context's parallelization plug-in (C: `cmsThreadedExtensions`
/// equivalent). `max_workers <= 0` uses the rayon pool size. `flags` is stored in the entry.
pub fn threaded_extensions(ctx: &mut Context, max_workers: i32, flags: u32) {
    let scheduler = Arc::new(RayonScheduler::new(max_workers));
    let _ = ctx.register(Plugin::Parallelization { max_workers, flags, scheduler });
}
