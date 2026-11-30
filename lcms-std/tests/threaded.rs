//! Scheduler tests. Transform-level tests wait for `Transform::new` (wave 13), so these build a transform from
//! parts (`Transform::from_parts_for_tests`) around the real built-in kernels. Run with
//! `cargo test --release -p lcms-std --features threads`.
#![cfg(feature = "threads")]

use lcms_core::context::SchedulerEntry;
use lcms_core::format::*;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::pack::registry::get_formatter;
use lcms_core::sig::FLAGS_COPY_ALPHA;
use lcms_core::xform::run::*;
use lcms_core::xform::sched::SerialScheduler;
use lcms_core::xform::{Kernel, Scheduler, Transform};
use lcms_core::Context;
use lcms_std::RayonScheduler;
use std::sync::Arc;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn pipe(ctx: &Context, r: &mut Rng, nin: u32, nout: u32) -> Pipeline {
    let grid = 4u32;
    let n = grid.pow(nin) as usize * nout as usize;
    let tab: Vec<u16> = (0..n).map(|_| r.below(65536) as u16).collect();
    let mut p = Pipeline::new(nin, nout).unwrap();
    p.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, grid, nin, nout, Some(&tab)).unwrap()).unwrap();
    p
}

fn build(ctx: &Context, r: &mut Rng, infmt: PixelFormat, outfmt: PixelFormat, flags: u32, cached: bool) -> Transform {
    let lut = pipe(ctx, r, infmt.channels(), outfmt.channels());
    let k: fn(&Transform, &[u8], &mut [u8], u32, u32, &lcms_core::format::Stride) =
        if cached { cached_xform } else { precalculated_xform };
    Transform::from_parts_for_tests(
        ctx,
        infmt,
        outfmt,
        flags,
        Some(lut),
        None,
        get_formatter(ctx, infmt, Direction::Input, 0),
        get_formatter(ctx, outfmt, Direction::Output, 0),
        Kernel::Builtin(k),
        [0; 16],
    )
}

fn nplanes(f: PixelFormat) -> u32 {
    if f.planar() { f.channels() + f.extra() } else { 1 }
}

/// Picks line/plane strides for one side. Returns (bytes_per_line, bytes_per_plane, buffer_len).
fn side(r: &mut Rng, f: PixelFormat, ppl: u32, lines: u32) -> (u32, u32, usize) {
    let bps = f.bytes_per_sample();
    if f.planar() {
        let np = nplanes(f);
        let row = ppl * bps;
        if r.below(2) == 0 {
            // Plane-major: one plane holds all lines.
            let bpl = row + r.below(4) as u32;
            let bpp = lines * bpl + r.below(8) as u32;
            (bpl, bpp, (np * bpp) as usize)
        } else {
            // Line-major: all planes of a line, then the next line.
            let bpp = row + r.below(4) as u32;
            let bpl = np * bpp + r.below(8) as u32;
            (bpl, bpp, (lines * bpl) as usize)
        }
    } else {
        let row = ppl * bps * (f.channels() + f.extra());
        let bpl = row + r.below(7) as u32;
        (bpl, 0, (lines * bpl) as usize + 3)
    }
}

fn case(seed: u64, infmt: PixelFormat, outfmt: PixelFormat, flags: u32, cached: bool) {
    let ctx = Context::new();
    let mut r = Rng(seed);
    let single = r.below(3) == 0;
    let lines = if single { 1 } else { 2 + r.below(12) as u32 };
    let ppl = 1 + r.below(if single { 300 } else { 40 }) as u32;
    let (bli, bpi, ilen) = side(&mut r, infmt, ppl, lines);
    let (blo, bpo, olen) = side(&mut r, outfmt, ppl, lines);
    let input: Vec<u8> = (0..ilen).map(|_| r.below(256) as u8).collect();

    let run = |sched: Option<Arc<dyn Scheduler>>, workers: i32| {
        let mut r2 = Rng(seed ^ 0x55);
        let mut x = build(&ctx, &mut r2, infmt, outfmt, flags, cached);
        if let Some(scheduler) = sched {
            x.set_worker_for_tests(Some(SchedulerEntry { max_workers: workers, flags: 0, scheduler }));
        }
        let mut out = vec![0xAAu8; olen];
        x.apply_line_stride(&input, &mut out, ppl, lines, bli, blo, bpi, bpo);
        out
    };
    let direct = run(None, 0);
    let serial = run(Some(Arc::new(SerialScheduler)), 1);
    assert_eq!(direct, serial, "serial scheduler differs (seed {seed})");
    for workers in [2, 3, 4, 7] {
        let rayon = run(Some(Arc::new(RayonScheduler::new(workers).with_min_pixels(1))), workers);
        assert_eq!(direct, rayon, "rayon differs (seed {seed}, workers {workers}, {ppl}x{lines})");
    }
}

#[test]
fn chunky_8bit_rgb_to_cmyk() {
    for seed in 0..120 {
        case(seed, TYPE_RGB_8, TYPE_CMYK_8, 0, false);
    }
}

#[test]
fn chunky_16bit_cached() {
    for seed in 0..80 {
        case(1000 + seed, TYPE_RGB_16, TYPE_RGB_16, 0, true);
    }
}

#[test]
fn planar_16bit_and_8bit() {
    for seed in 0..120 {
        case(2000 + seed, TYPE_RGB_16_PLANAR, TYPE_RGB_16_PLANAR, 0, false);
        case(3000 + seed, TYPE_RGB_8_PLANAR, TYPE_CMYK_8_PLANAR, 0, true);
    }
}

#[test]
fn mixed_planar_chunky() {
    for seed in 0..80 {
        case(4000 + seed, TYPE_RGB_8_PLANAR, TYPE_RGB_16, 0, false);
        case(5000 + seed, TYPE_RGB_16, TYPE_RGB_8_PLANAR, 0, false);
    }
}

#[test]
fn alpha_copy() {
    for seed in 0..80 {
        case(6000 + seed, TYPE_RGBA_8, TYPE_RGBA_8, FLAGS_COPY_ALPHA, false);
        case(7000 + seed, TYPE_RGBA_16, TYPE_BGRA_8, FLAGS_COPY_ALPHA, true);
    }
}

/// Overlapping output lines (`bytes_per_line_out` smaller than a line) must fall back to serial and equal the
/// serial scheduler result.
#[test]
fn overlapping_output_runs_serially() {
    let ctx = Context::new();
    let mut r = Rng(77);
    let input: Vec<u8> = (0..400).map(|_| r.below(256) as u8).collect();
    let mk = |sched: Option<Arc<dyn Scheduler>>| {
        let mut r2 = Rng(5);
        let mut x = build(&ctx, &mut r2, TYPE_RGB_8, TYPE_RGB_8, 0, false);
        if let Some(scheduler) = sched {
            x.set_worker_for_tests(Some(SchedulerEntry { max_workers: 4, flags: 0, scheduler }));
        }
        let mut out = vec![0u8; 200];
        x.apply_line_stride(&input, &mut out, 10, 8, 30, 12, 0, 0);
        out
    };
    let a = mk(None);
    let b = mk(Some(Arc::new(RayonScheduler::new(4).with_min_pixels(1))));
    assert_eq!(a, b);
}

/// Small planar image through the unsafe `SendPtr` path. Cheap enough for `cargo miri test miri_planar`.
#[test]
fn miri_planar_stripes() {
    for seed in 0..3 {
        case_small_planar(seed);
    }
}

fn case_small_planar(seed: u64) {
    let ctx = Context::new();
    let mut r = Rng(seed);
    let (ppl, lines) = (5u32, 3u32);
    let row = ppl * 2;
    let bpl = row;
    let bpp = lines * bpl;
    let input: Vec<u8> = (0..(3 * bpp) as usize).map(|_| r.below(256) as u8).collect();
    let go = |sched: Option<Arc<dyn Scheduler>>| {
        let mut r2 = Rng(seed);
        let mut x = build(&ctx, &mut r2, TYPE_RGB_16_PLANAR, TYPE_RGB_16_PLANAR, 0, false);
        if let Some(scheduler) = sched {
            x.set_worker_for_tests(Some(SchedulerEntry { max_workers: 3, flags: 0, scheduler }));
        }
        let mut out = vec![0xAAu8; (3 * bpp) as usize];
        x.apply_line_stride(&input, &mut out, ppl, lines, bpl, bpl, bpp, bpp);
        out
    };
    assert_eq!(go(None), go(Some(Arc::new(RayonScheduler::new(3).with_min_pixels(1)))));
    // And a single line, split by pixels.
    let mut r2 = Rng(seed);
    let mut x = build(&ctx, &mut r2, TYPE_RGB_16_PLANAR, TYPE_RGB_16_PLANAR, 0, false);
    let inp: Vec<u8> = (0..60).map(|i| i as u8 ^ seed as u8).collect();
    let mut a = vec![0u8; 60];
    x.apply_line_stride(&inp, &mut a, 10, 1, 20, 20, 20, 20);
    x.set_worker_for_tests(Some(SchedulerEntry {
        max_workers: 4,
        flags: 0,
        scheduler: Arc::new(RayonScheduler::new(4).with_min_pixels(1)),
    }));
    let mut b = vec![0u8; 60];
    x.apply_line_stride(&inp, &mut b, 10, 1, 20, 20, 20, 20);
    assert_eq!(a, b);
}

#[test]
fn threaded_extensions_registers() {
    let mut ctx = Context::new();
    lcms_std::threaded_extensions(&mut ctx, 2, 0);
    let mut r = Rng(1);
    let mut x = build(&ctx, &mut r, TYPE_RGB_8, TYPE_RGB_8, 0, false);
    x.set_worker_for_tests(None);
    let input = vec![7u8; 30];
    let mut out = vec![0u8; 30];
    x.apply(&input, &mut out, 10);
}
