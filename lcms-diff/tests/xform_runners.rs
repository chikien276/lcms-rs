//! xform-runners differential tests: the seven kernels of src/cmsxform.c plus cmsDoTransform,
//! cmsDoTransformStride and cmsDoTransformLineStride (via c/shim_xform.c, which builds a _cmsTRANSFORM by hand),
//! against `lcms_core::xform::run`. Outputs are compared byte for byte over the whole buffer, so padding and
//! stale-lane behaviour are covered too.
use core::ffi::c_void;
use lcms_core::format::*;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::pack::registry::get_formatter;
use lcms_core::sig::{CMS_PACK_FLAGS_16BITS, CMS_PACK_FLAGS_FLOAT, FLAGS_COPY_ALPHA};
use lcms_core::xform::run::*;
use lcms_core::xform::{Kernel, Transform};
use lcms_core::Context;
use lcms_diff::ffi::*;
use proptest::prelude::*;

extern "C" {
    fn ref_xform_run(
        ctx: cmsContext, kind: i32, flags: u32, infmt: u32, outfmt: u32, nin: u32, nout: u32, grid: u32,
        tab: *const u16, ggrid: u32, gtab: *const u16, input: *const c_void, out: *mut c_void, ppl: u32,
        lines: u32, bli: u32, blo: u32, bpi: u32, bpo: u32, api: i32, cache_seed: i32,
    ) -> i32;
    fn ref_gamut_one_pixel(
        ctx: cmsContext, nin: u32, nout: u32, grid: u32, tab: *const u16, ggrid: u32, gtab: *const u16,
        w_in: *const u16, w_out: *mut u16,
    );
}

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

#[derive(Clone, Copy)]
struct Scn {
    infmt: PixelFormat,
    outfmt: PixelFormat,
    nin: u32,
    nout: u32,
    flags: u32,
}

fn s(infmt: PixelFormat, outfmt: PixelFormat, nin: u32, nout: u32, flags: u32) -> Scn {
    Scn { infmt, outfmt, nin, nout, flags }
}

fn planar(f: PixelFormat) -> bool {
    (f.0 >> 12) & 1 == 1
}

/// Scenarios for the 16-bit kernels (kinds 2..=6).
fn scenarios16() -> Vec<Scn> {
    vec![
        s(TYPE_RGB_8, TYPE_CMYK_8, 3, 4, 0),
        s(TYPE_RGB_16, TYPE_CMYK_16, 3, 4, 0),
        s(TYPE_RGBA_8, TYPE_RGBA_8, 3, 3, FLAGS_COPY_ALPHA),
        s(TYPE_RGBA_16, TYPE_RGB_16, 3, 3, FLAGS_COPY_ALPHA),
        s(TYPE_BGR_16, TYPE_RGB_16_PLANAR, 3, 3, 0),
        s(TYPE_RGB_16_PLANAR, TYPE_CMYK_8_PLANAR, 3, 4, 0),
        s(TYPE_GRAY_8, TYPE_RGB_16, 1, 3, 0),
        s(TYPE_RGB_8, TYPE_GRAY_16, 3, 1, 0),
    ]
}

/// Scenarios for the float kernels (kinds 0 and 1).
fn scenarios_float() -> Vec<Scn> {
    vec![
        s(TYPE_RGB_FLT, TYPE_CMYK_FLT, 3, 4, 0),
        s(TYPE_RGB_DBL, TYPE_RGB_FLT, 3, 3, 0),
        s(TYPE_GRAY_FLT, TYPE_RGB_FLT, 1, 3, 0),
        s(TYPE_RGB_16, TYPE_RGB_FLT, 3, 3, 0),
        s(TYPE_RGB_FLT, TYPE_RGB_8, 3, 3, 0),
    ]
}

fn bps(f: PixelFormat) -> usize {
    f.bytes_per_sample() as usize
}

fn pixel_bytes(f: PixelFormat) -> usize {
    (f.channels() + f.extra()) as usize * bps(f)
}

fn fill_sample(r: &mut Rng, f: PixelFormat, v: u64, out: &mut [u8]) {
    if f.is_float() {
        let x = (v % 1001) as f64 / 1000.0;
        if bps(f) == 8 {
            out.copy_from_slice(&x.to_ne_bytes());
        } else {
            out.copy_from_slice(&(x as f32).to_ne_bytes());
        }
    } else {
        let _ = r;
        match bps(f) {
            1 => out[0] = v as u8,
            _ => out.copy_from_slice(&(v as u16).to_ne_bytes()),
        }
    }
}

struct Layout {
    ppl: u32,
    lines: u32,
    bpl_in: u32,
    bpl_out: u32,
    bpp_in: u32,
    bpp_out: u32,
    in_len: usize,
    out_len: usize,
}

fn layout(r: &mut Rng, sc: &Scn, api: i32) -> Layout {
    let ppl = r.below(40) as u32 + if api == 0 { 0 } else { 1 };
    let lines = if api == 0 { r.below(4) as u32 + 1 } else { 1 };
    let pad_i = if api == 0 { r.below(3) as u32 * 3 } else { 0 };
    let pad_o = if api == 0 { r.below(3) as u32 * 2 } else { 0 };
    let plane_pad = if api == 2 { r.below(5) as u32 } else { 0 };
    let (nin, nout) = ((sc.infmt.channels() + sc.infmt.extra()) as usize, (sc.outfmt.channels() + sc.outfmt.extra()) as usize);
    let side = |f: PixelFormat, n: usize, pad: u32| -> (u32, u32) {
        let plane = ppl * bps(f) as u32;
        if planar(f) {
            (n as u32 * plane + pad, plane + plane_pad)
        } else {
            (ppl * pixel_bytes(f) as u32 + pad, plane + plane_pad)
        }
    };
    let (bpl_in, bpp_in) = side(sc.infmt, nin, pad_i);
    let (bpl_out, bpp_out) = side(sc.outfmt, nout, pad_o);
    // cmsDoTransformStride uses one stride for both sides.
    let (bpp_in, bpp_out) = if api == 2 { let m = bpp_in.max(bpp_out); (m, m) } else { (bpp_in, bpp_out) };
    let (bpl_in, bpl_out) = if api == 0 { (bpl_in, bpl_out) } else { (0, 0) };
    let tot = |bpl: u32, f: PixelFormat, n: usize, bpp: u32| -> usize {
        let one = if planar(f) { n * bpp as usize } else { ppl as usize * pixel_bytes(f) };
        (lines as usize - 1) * bpl as usize + one + 8
    };
    Layout {
        ppl,
        lines,
        bpl_in,
        bpl_out,
        bpp_in,
        bpp_out,
        in_len: tot(bpl_in, sc.infmt, nin, bpp_in),
        out_len: tot(bpl_out, sc.outfmt, nout, bpp_out),
    }
}

fn make_input(r: &mut Rng, sc: &Scn, l: &Layout) -> Vec<u8> {
    let mut buf: Vec<u8> = (0..l.in_len).map(|_| r.below(256) as u8).collect();
    let f = sc.infmt;
    let n = (f.channels() + f.extra()) as usize;
    let b = bps(f);
    let palette: Vec<Vec<u64>> = (0..3)
        .map(|k| (0..n).map(|_| if k == 0 { 0 } else if f.is_float() { r.below(1001) } else if b == 1 { r.below(256) } else { r.below(65536) }).collect())
        .collect();
    for line in 0..l.lines as usize {
        for p in 0..l.ppl as usize {
            let reuse = r.below(3) != 0;
            let pick = r.below(3) as usize;
            for c in 0..n {
                let v = if reuse { palette[pick][c] } else if f.is_float() { r.below(1001) } else if b == 1 { r.below(256) } else { r.below(65536) };
                let off = if planar(f) {
                    line * l.bpl_in as usize + c * l.bpp_in as usize + p * b
                } else {
                    line * l.bpl_in as usize + (p * n + c) * b
                };
                if off + b <= buf.len() {
                    let mut tmp = [0u8; 8];
                    fill_sample(r, f, v, &mut tmp[..b]);
                    buf[off..off + b].copy_from_slice(&tmp[..b]);
                }
            }
        }
    }
    buf
}

fn clut(r: &mut Rng, n_in: u32, n_out: u32, grid: u32, gamut: bool) -> Vec<u16> {
    let n = grid.pow(n_in) as usize * n_out as usize;
    (0..n)
        .map(|_| if gamut { [0u16, 0, 1, 40000, 65535][r.below(5) as usize] } else { r.below(65536) as u16 })
        .collect()
}

fn pipe(ctx: &Context, nin: u32, nout: u32, grid: u32, tab: &[u16]) -> Pipeline {
    let mut p = Pipeline::new(nin, nout).unwrap();
    p.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, grid, nin, nout, Some(tab)).unwrap()).unwrap();
    p
}

fn kernel_fn(kind: i32) -> fn(&Transform, &[u8], &mut [u8], u32, u32, &Stride) {
    match kind {
        0 => float_xform,
        1 => null_float_xform,
        2 => null_xform,
        3 => precalculated_xform,
        4 => precalculated_xform_gamut_check,
        5 => cached_xform,
        _ => cached_xform_gamut_check,
    }
}

fn run_case(seed: u64, kind: i32, api: i32) {
    let mut r = Rng(seed);
    let list = if kind <= 1 { scenarios_float() } else { scenarios16() };
    let sc = list[r.below(list.len() as u64) as usize];
    let l = layout(&mut r, &sc, api);
    let input = make_input(&mut r, &sc, &l);
    let grid = 2 + r.below(3) as u32;
    let ggrid = 2 + r.below(3) as u32;
    let tab = clut(&mut r, sc.nin, sc.nout, grid, false);
    let gtab = clut(&mut r, sc.nin, 1, ggrid, true);
    let gamut = matches!(kind, 4 | 6) || (kind == 0 && r.below(2) == 0);
    let alarms: [u16; 16] = core::array::from_fn(|_| r.below(65536) as u16);

    // C side.
    let cctx = unsafe { cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut()) };
    unsafe { cmsSetAlarmCodesTHR(cctx, alarms.as_ptr()) };
    let mut cout = vec![0xABu8; l.out_len];
    let rc = unsafe {
        ref_xform_run(
            cctx, kind, sc.flags, sc.infmt.0, sc.outfmt.0, sc.nin, sc.nout, grid, tab.as_ptr(), ggrid,
            if gamut { gtab.as_ptr() } else { core::ptr::null() },
            input.as_ptr().cast(), cout.as_mut_ptr().cast(), l.ppl, l.lines, l.bpl_in, l.bpl_out,
            l.bpp_in, l.bpp_out, api, 1,
        )
    };
    unsafe { cmsDeleteContext(cctx) };
    assert_eq!(rc, 0);

    // Rust side.
    let ctx = Context::new();
    ctx.set_alarm_codes(&alarms);
    let fl = if kind <= 1 { CMS_PACK_FLAGS_FLOAT } else { CMS_PACK_FLAGS_16BITS };
    let fi = get_formatter(&ctx, sc.infmt, Direction::Input, fl);
    let fo = get_formatter(&ctx, sc.outfmt, Direction::Output, fl);
    let lut = pipe(&ctx, sc.nin, sc.nout, grid, &tab);
    let gc = gamut.then(|| pipe(&ctx, sc.nin, 1, ggrid, &gtab));
    let mut x = Transform::from_parts_for_tests(
        &ctx, sc.infmt, sc.outfmt, sc.flags, Some(lut), gc, fi, fo, Kernel::Builtin(kernel_fn(kind)), [0; 16],
    );
    if matches!(kind, 5 | 6) {
        // Seed as cmsCreateExtendedTransform does: eval of the zero pixel.
        let zero = [0u16; 16];
        let mut seed = [0u16; 16];
        if gamut {
            transform_one_pixel_with_gamut_check(&x, &zero, &mut seed);
        } else {
            x.pipeline().unwrap().eval16(&zero, &mut seed);
        }
        x = Transform::from_parts_for_tests(
            &ctx, sc.infmt, sc.outfmt, sc.flags, Some(pipe(&ctx, sc.nin, sc.nout, grid, &tab)),
            gamut.then(|| pipe(&ctx, sc.nin, 1, ggrid, &gtab)),
            get_formatter(&ctx, sc.infmt, Direction::Input, fl), get_formatter(&ctx, sc.outfmt, Direction::Output, fl),
            Kernel::Builtin(kernel_fn(kind)), seed,
        );
    }
    let mut rout = vec![0xABu8; l.out_len];
    match api {
        0 => x.apply_line_stride(&input, &mut rout, l.ppl, l.lines, l.bpl_in, l.bpl_out, l.bpp_in, l.bpp_out),
        1 => x.apply(&input, &mut rout, l.ppl),
        _ => x.apply_stride(&input, &mut rout, l.ppl, l.bpp_in),
    }
    // A single 1-pixel result can legitimately equal the 0xAB fill (e.g. a 16-bit 0xABAB output),
    // so the "something was written" sanity check only applies to multi-pixel images.
    assert!(l.ppl * l.lines <= 1 || cout.iter().any(|&b| b != 0xAB), "nothing written");
    assert_eq!(cout, rout, "seed={seed} kind={kind} api={api} fmt={:#x}->{:#x}", sc.infmt.0, sc.outfmt.0);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]

    #[test]
    fn kernels_match_c_line_stride(seed in any::<u64>(), kind in 0i32..7) {
        run_case(seed, kind, 0);
    }

    #[test]
    fn kernels_match_c_do_transform(seed in any::<u64>(), kind in 0i32..7) {
        run_case(seed, kind, 1);
    }

    #[test]
    fn kernels_match_c_do_transform_stride(seed in any::<u64>(), kind in 0i32..7) {
        run_case(seed, kind, 2);
    }

    #[test]
    fn gamut_one_pixel_matches_c_stale_lanes(seed in any::<u64>()) {
        let mut r = Rng(seed);
        let (nin, nout) = (3u32, 1 + r.below(4) as u32);
        let (grid, ggrid) = (2 + r.below(3) as u32, 2 + r.below(3) as u32);
        let tab = clut(&mut r, nin, nout, grid, false);
        let gtab = clut(&mut r, nin, 1, ggrid, true);
        let alarms: [u16; 16] = core::array::from_fn(|_| r.below(65536) as u16);
        let w_in: [u16; 16] = core::array::from_fn(|i| if i < 3 { r.below(65536) as u16 } else { 0 });
        let prev: [u16; 16] = core::array::from_fn(|_| r.below(65536) as u16);
        let cctx = unsafe { cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut()) };
        unsafe { cmsSetAlarmCodesTHR(cctx, alarms.as_ptr()) };
        let mut cout = prev;
        unsafe { ref_gamut_one_pixel(cctx, nin, nout, grid, tab.as_ptr(), ggrid, gtab.as_ptr(), w_in.as_ptr(), cout.as_mut_ptr()) };
        unsafe { cmsDeleteContext(cctx) };
        let ctx = Context::new();
        ctx.set_alarm_codes(&alarms);
        let x = Transform::from_parts_for_tests(
            &ctx, TYPE_RGB_16, TYPE_RGB_16, 0, Some(pipe(&ctx, nin, nout, grid, &tab)),
            Some(pipe(&ctx, nin, 1, ggrid, &gtab)), None, None, Kernel::Builtin(precalculated_xform), [0; 16],
        );
        let mut rout = prev;
        transform_one_pixel_with_gamut_check(&x, &w_in, &mut rout);
        prop_assert_eq!(cout, rout);
    }
}

/// Cache equivalence: the cached kernels give the same bytes as the uncached ones (also on the Rust side).
#[test]
fn cached_equals_uncached() {
    for seed in 0..200u64 {
        let mut r = Rng(seed);
        let ctx = Context::new();
        let tab = clut(&mut r, 3, 3, 3, false);
        let input: Vec<u8> = (0..300).map(|i| if i % 6 < 3 { 0 } else { (r.below(3) * 100) as u8 }).collect();
        let mk = |k: i32, seed_out: [u16; 16]| {
            Transform::from_parts_for_tests(
                &ctx, TYPE_RGB_8, TYPE_RGB_8, 0, Some(pipe(&ctx, 3, 3, 3, &tab)), None,
                get_formatter(&ctx, TYPE_RGB_8, Direction::Input, 0), get_formatter(&ctx, TYPE_RGB_8, Direction::Output, 0),
                Kernel::Builtin(kernel_fn(k)), seed_out,
            )
        };
        let mut seed_out = [0u16; 16];
        mk(3, [0; 16]).pipeline().unwrap().eval16(&[0u16; 16], &mut seed_out);
        let (mut a, mut b) = (vec![0u8; 300], vec![0u8; 300]);
        mk(3, [0; 16]).apply(&input, &mut a, 100);
        mk(5, seed_out).apply(&input, &mut b, 100);
        assert_eq!(a, b);
    }
}

#[test]
fn null_formatters_nothing() {
    // Format 0 both ways: UnrollNothing / PackNothing leave the buffers untouched.
    let ctx = Context::new();
    let x = Transform::from_parts_for_tests(
        &ctx, PixelFormat(0), PixelFormat(0), 0, None, None, Some(Formatter::In16(unroll_nothing)),
        Some(Formatter::Out16(pack_nothing)), Kernel::Builtin(null_xform), [0; 16],
    );
    let mut out = [7u8; 4];
    x.apply(&[1, 2, 3, 4], &mut out, 2);
    assert_eq!(out, [7; 4]);
}

#[test]
fn in_place_matches_out_of_place() {
    let ctx = Context::new();
    let mut r = Rng(5);
    let tab = clut(&mut r, 3, 3, 4, false);
    let mk = || {
        Transform::from_parts_for_tests(
            &ctx, TYPE_RGB_16, TYPE_RGB_16, 0, Some(pipe(&ctx, 3, 3, 4, &tab)), None,
            get_formatter(&ctx, TYPE_RGB_16, Direction::Input, 0), get_formatter(&ctx, TYPE_RGB_16, Direction::Output, 0),
            Kernel::Builtin(precalculated_xform), [0; 16],
        )
    };
    let input: Vec<u8> = (0..120).map(|_| r.below(256) as u8).collect();
    let mut out = vec![0u8; 120];
    mk().apply(&input, &mut out, 20);
    let mut buf = input.clone();
    mk().apply_in_place(&mut buf, 20);
    assert_eq!(buf, out);
}

struct Split;
impl lcms_core::xform::Scheduler for Split {
    fn run(
        &self, _x: &Transform, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride,
        kernel: &(dyn Fn(&lcms_core::xform::WorkSlice, &[u8], &mut [u8]) + Sync),
    ) {
        // One slice per line.
        for i in 0..lines as usize {
            let ws = lcms_core::xform::WorkSlice {
                in_offset: i * stride.bytes_per_line_in as usize,
                out_offset: i * stride.bytes_per_line_out as usize,
                pixels_per_line: ppl,
                lines: 1,
                stride: *stride,
            };
            kernel(&ws, input, out);
        }
    }
}

#[test]
fn scheduler_dispatch_matches_serial() {
    let ctx = Context::new();
    let mut r = Rng(9);
    let tab = clut(&mut r, 3, 3, 4, false);
    let mk = || {
        Transform::from_parts_for_tests(
            &ctx, TYPE_RGB_8, TYPE_RGB_8, 0, Some(pipe(&ctx, 3, 3, 4, &tab)), None,
            get_formatter(&ctx, TYPE_RGB_8, Direction::Input, 0), get_formatter(&ctx, TYPE_RGB_8, Direction::Output, 0),
            Kernel::Builtin(precalculated_xform), [0; 16],
        )
    };
    let input: Vec<u8> = (0..4 * 36).map(|_| r.below(256) as u8).collect();
    let mut a = vec![0u8; 4 * 40];
    let mut b = vec![0u8; 4 * 40];
    mk().apply_line_stride(&input, &mut a, 10, 4, 36, 40, 0, 0);
    let mut x = mk();
    x.set_worker_for_tests(Some(lcms_core::context::SchedulerEntry {
        max_workers: 2,
        flags: 0,
        scheduler: std::sync::Arc::new(Split),
    }));
    x.apply_line_stride(&input, &mut b, 10, 4, 36, 40, 0, 0);
    assert_eq!(a, b);
}
