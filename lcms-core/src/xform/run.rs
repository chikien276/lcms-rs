//! Transform runners. C: cmsDoTransform, cmsDoTransformStride, cmsDoTransformLineStride and the static
//! kernels of src/cmsxform.c (FloatXFORM, NullFloatXFORM, NullXFORM, PrecalculatedXFORM,
//! PrecalculatedXFORMGamutCheck, CachedXFORM, CachedXFORMGamutCheck, TransformOnePixelWithGamutCheck,
//! UnrollNothing, PackNothing, ParalellizeIfSuitable).
//!
//! Conventions:
//! * A kernel is `fn(&Transform, &[u8], &mut [u8], pixels_per_line, lines, &Stride)`. C runs the formatters
//!   with moving pointers; here each formatter takes `(buf, pos)` and returns the next `pos`.
//! * The 1-pixel cache is a per-call local seeded from `cache_in/cache_out` (PLAN 3.9). `wIn`/`wOut` live across
//!   pixels and lines (C declares them outside the loops), so stale lanes behave exactly like C.
//! * Alarm codes are read from the [`Context`] at run time, per out-of-gamut pixel (D3).
//! * Buffers that are too small make the formatters or the line offsets panic on the slice index. C would read
//!   or write out of bounds (UB).
use super::{Kernel, Transform, WorkSlice};
use crate::alpha::handle_extra_channels;
use crate::context::{Context, SchedulerEntry};
use crate::format::{Formatter, PixelFormat, Stride, TransformInfo};
use crate::types::MAX_CHANNELS;
use alloc::vec::Vec;

/// C: `UnrollNothing`. Reads nothing and leaves `w` untouched; returns `pos`.
pub fn unroll_nothing(_info: &TransformInfo, _w: &mut [u16; MAX_CHANNELS], _buf: &[u8], pos: usize, _stride: u32) -> usize {
    pos
}

/// C: `PackNothing`. Writes nothing; returns `pos`.
pub fn pack_nothing(_info: &TransformInfo, _w: &[u16; MAX_CHANNELS], _buf: &mut [u8], pos: usize, _stride: u32) -> usize {
    pos
}

/// C: `ParalellizeIfSuitable`. The scheduler entry (if the context has a parallelization plug-in) that the
/// creator stores in `Transform::worker`. The C code also swaps `xform` for the scheduler; here
/// [`Transform::apply_line_stride`] dispatches through `worker` and keeps the real kernel in `kernel`.
pub fn parallelize_if_suitable(ctx: &Context) -> Option<SchedulerEntry> {
    ctx.0.scheduler.clone()
}

#[inline]
fn info(x: &Transform) -> TransformInfo<'_> {
    TransformInfo { in_fmt: x.in_fmt, out_fmt: x.out_fmt, ctx: &x.ctx, flags: x.flags }
}

/// The formatters of a transform resolved to callable form for one kernel call.
#[inline]
fn unroll16(x: &Transform, w: &mut [u16; MAX_CHANNELS], buf: &[u8], pos: usize, stride: u32) -> usize {
    match x.from_input.as_ref() {
        Some(Formatter::In16(f)) => f(&info(x), w, buf, pos, stride),
        Some(Formatter::Dyn16In(f)) => f(&info(x), w, buf, pos, stride),
        _ => panic!("transform has no 16-bit input formatter"),
    }
}
#[inline]
fn pack16(x: &Transform, w: &[u16; MAX_CHANNELS], buf: &mut [u8], pos: usize, stride: u32) -> usize {
    match x.to_output.as_ref() {
        Some(Formatter::Out16(f)) => f(&info(x), w, buf, pos, stride),
        Some(Formatter::Dyn16Out(f)) => f(&info(x), w, buf, pos, stride),
        _ => panic!("transform has no 16-bit output formatter"),
    }
}
#[inline]
fn unroll_f(x: &Transform, w: &mut [f32; MAX_CHANNELS], buf: &[u8], pos: usize, stride: u32) -> usize {
    match x.from_input.as_ref() {
        Some(Formatter::InFloat(f)) => f(&info(x), w, buf, pos, stride),
        Some(Formatter::DynFloatIn(f)) => f(&info(x), w, buf, pos, stride),
        _ => panic!("transform has no float input formatter"),
    }
}
#[inline]
fn pack_f(x: &Transform, w: &[f32; MAX_CHANNELS], buf: &mut [u8], pos: usize, stride: u32) -> usize {
    match x.to_output.as_ref() {
        Some(Formatter::OutFloat(f)) => f(&info(x), w, buf, pos, stride),
        Some(Formatter::DynFloatOut(f)) => f(&info(x), w, buf, pos, stride),
        _ => panic!("transform has no float output formatter"),
    }
}

/// C: `_cmsHandleExtraChannels(p, in, out, ...)` as called at the top of every kernel. Its error return is
/// ignored, as in C (the call there is `void`). `in == out` never holds here (see `apply_in_place`).
fn extra_channels(x: &Transform, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride) {
    let _ = handle_extra_channels(&x.ctx, x.flags, x.in_fmt, x.out_fmt, input, out, ppl, lines, stride, false);
}

/// The common line/pixel loops of the 16-bit kernels. `step` maps the freshly unrolled `wIn` to `wOut`.
/// `wIn` and `wOut` are zeroed once and live across pixels and lines.
#[inline]
fn loop16(
    x: &Transform,
    input: &[u8],
    out: &mut [u8],
    ppl: u32,
    lines: u32,
    stride: &Stride,
    mut step: impl FnMut(&[u16; MAX_CHANNELS], &mut [u16; MAX_CHANNELS]),
) {
    extra_channels(x, input, out, ppl, lines, stride);
    let mut w_in = [0u16; MAX_CHANNELS];
    let mut w_out = [0u16; MAX_CHANNELS];
    let (mut stride_in, mut stride_out) = (0usize, 0usize);
    for _ in 0..lines {
        let (mut accum, mut output) = (stride_in, stride_out);
        for _ in 0..ppl {
            accum = unroll16(x, &mut w_in, input, accum, stride.bytes_per_plane_in);
            step(&w_in, &mut w_out);
            output = pack16(x, &w_out, out, output, stride.bytes_per_plane_out);
        }
        stride_in = stride_in.wrapping_add(stride.bytes_per_line_in as usize);
        stride_out = stride_out.wrapping_add(stride.bytes_per_line_out as usize);
    }
}

fn lut_of(x: &Transform) -> &crate::lut::Pipeline {
    x.lut.as_ref().expect("transform has no pipeline")
}

/// C: `FloatXFORM`. Float conversion including the gamut check. Out of gamut (`> 0.0`) writes
/// `alarm[c] / 65535.0f` to all 16 lanes, in f32.
pub fn float_xform(x: &Transform, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride) {
    extra_channels(x, input, out, ppl, lines, stride);
    let mut f_in = [0f32; MAX_CHANNELS];
    let mut f_out = [0f32; MAX_CHANNELS];
    let (mut stride_in, mut stride_out) = (0usize, 0usize);
    for _ in 0..lines {
        let (mut accum, mut output) = (stride_in, stride_out);
        for _ in 0..ppl {
            accum = unroll_f(x, &mut f_in, input, accum, stride.bytes_per_plane_in);
            if let Some(gc) = x.gamut_check.as_ref() {
                let mut out_of_gamut = [0f32; 1];
                gc.eval_f32(&f_in, &mut out_of_gamut);
                if out_of_gamut[0] > 0.0 {
                    let alarm = x.ctx.alarm_codes();
                    for c in 0..MAX_CHANNELS {
                        f_out[c] = f32::from(alarm[c]) / 65535.0f32;
                    }
                } else {
                    lut_of(x).eval_f32(&f_in, &mut f_out);
                }
            } else {
                lut_of(x).eval_f32(&f_in, &mut f_out);
            }
            output = pack_f(x, &f_out, out, output, stride.bytes_per_plane_out);
        }
        stride_in = stride_in.wrapping_add(stride.bytes_per_line_in as usize);
        stride_out = stride_out.wrapping_add(stride.bytes_per_line_out as usize);
    }
}

/// C: `NullFloatXFORM`. Formatters only, float.
pub fn null_float_xform(x: &Transform, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride) {
    extra_channels(x, input, out, ppl, lines, stride);
    let mut f_in = [0f32; MAX_CHANNELS];
    let (mut stride_in, mut stride_out) = (0usize, 0usize);
    for _ in 0..lines {
        let (mut accum, mut output) = (stride_in, stride_out);
        for _ in 0..ppl {
            accum = unroll_f(x, &mut f_in, input, accum, stride.bytes_per_plane_in);
            output = pack_f(x, &f_in, out, output, stride.bytes_per_plane_out);
        }
        stride_in = stride_in.wrapping_add(stride.bytes_per_line_in as usize);
        stride_out = stride_out.wrapping_add(stride.bytes_per_line_out as usize);
    }
}

/// C: `NullXFORM`. Formatters only, 16 bits, no cache.
pub fn null_xform(x: &Transform, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride) {
    // C packs `wIn` itself; `wOut` here is a copy of it, which packs identically.
    loop16(x, input, out, ppl, lines, stride, |w_in, w_out| *w_out = *w_in);
}

/// C: `PrecalculatedXFORM`. No gamut check, no cache, 16 bits.
pub fn precalculated_xform(x: &Transform, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride) {
    let lut = lut_of(x);
    loop16(x, input, out, ppl, lines, stride, |w_in, w_out| lut.eval16(w_in, w_out));
}

/// C: `TransformOnePixelWithGamutCheck`. Out of gamut (`>= 1`) writes the alarm codes into the first
/// `Lut.OutputChannels` lanes of `w_out` only; the other lanes keep their previous contents.
pub fn transform_one_pixel_with_gamut_check(x: &Transform, w_in: &[u16; MAX_CHANNELS], w_out: &mut [u16; MAX_CHANNELS]) {
    let gc = x.gamut_check.as_ref().expect("transform has no gamut-check pipeline");
    let lut = lut_of(x);
    let mut out_of_gamut = [0u16; 1];
    gc.eval16(w_in, &mut out_of_gamut);
    if out_of_gamut[0] >= 1 {
        let alarm = x.ctx.alarm_codes();
        for i in 0..lut.output_channels() as usize {
            w_out[i] = alarm[i];
        }
    } else {
        lut.eval16(w_in, w_out);
    }
}

/// C: `PrecalculatedXFORMGamutCheck`. Gamut check, no cache, 16 bits.
pub fn precalculated_xform_gamut_check(
    x: &Transform,
    input: &[u8],
    out: &mut [u8],
    ppl: u32,
    lines: u32,
    stride: &Stride,
) {
    loop16(x, input, out, ppl, lines, stride, |w_in, w_out| transform_one_pixel_with_gamut_check(x, w_in, w_out));
}

/// C: `CachedXFORM`. 1-pixel cache seeded from the transform, 16 bits, no gamut check.
pub fn cached_xform(x: &Transform, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride) {
    let lut = lut_of(x);
    let mut cache_in = x.cache_in;
    let mut cache_out = x.cache_out;
    loop16(x, input, out, ppl, lines, stride, |w_in, w_out| {
        if *w_in == cache_in {
            *w_out = cache_out;
        } else {
            lut.eval16(w_in, w_out);
            cache_in = *w_in;
            cache_out = *w_out;
        }
    });
}

/// C: `CachedXFORMGamutCheck`. Cache and gamut check together.
pub fn cached_xform_gamut_check(x: &Transform, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride) {
    let mut cache_in = x.cache_in;
    let mut cache_out = x.cache_out;
    loop16(x, input, out, ppl, lines, stride, |w_in, w_out| {
        if *w_in == cache_in {
            *w_out = cache_out;
        } else {
            transform_one_pixel_with_gamut_check(x, w_in, w_out);
            cache_in = *w_in;
            cache_out = *w_out;
        }
    });
}

impl Transform {
    /// Runs the selected kernel on the whole call (no scheduler).
    fn run_kernel(&self, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride) {
        match &self.kernel {
            Kernel::Builtin(f) => f(self, input, out, ppl, lines, stride),
            Kernel::Plugin(k) => k.run(self, input, out, ppl, lines, stride),
        }
    }

    /// C: `p->xform(...)`. With a parallelization plug-in (`worker`), the scheduler runs first (C replaces
    /// `xform` by `SchedulerFn` and keeps the old kernel as `Worker`). The closure handed to the scheduler runs
    /// the kernel on a [`WorkSlice`]. It receives the whole buffers and applies the slice's byte offsets itself.
    fn dispatch(&self, input: &[u8], out: &mut [u8], ppl: u32, lines: u32, stride: &Stride) {
        match &self.worker {
            None => self.run_kernel(input, out, ppl, lines, stride),
            Some(w) => {
                let kernel = |ws: &WorkSlice, i: &[u8], o: &mut [u8]| {
                    self.run_kernel(&i[ws.in_offset..], &mut o[ws.out_offset..], ws.pixels_per_line, ws.lines, &ws.stride)
                };
                w.scheduler.run(self, input, out, ppl, lines, stride, &kernel)
            }
        }
    }

    /// C: `cmsDoTransform`. `pixels` pixels, contiguous. Planar formats get plane size `pixels * PixelSize`.
    pub fn apply(&self, input: &[u8], out: &mut [u8], pixels: u32) {
        let stride = Stride {
            bytes_per_line_in: 0,
            bytes_per_line_out: 0,
            // C: `Size * PixelSize(fmt)` in u32 arithmetic (wraps).
            bytes_per_plane_in: pixels.wrapping_mul(super::state::pixel_size(self.in_fmt)),
            bytes_per_plane_out: pixels.wrapping_mul(super::state::pixel_size(self.out_fmt)),
        };
        self.dispatch(input, out, pixels, 1, &stride);
    }

    /// C: `cmsDoTransformStride`. The legacy planar stride: `stride` is the plane size on both sides.
    pub fn apply_stride(&self, input: &[u8], out: &mut [u8], pixels: u32, stride: u32) {
        let s = Stride { bytes_per_line_in: 0, bytes_per_line_out: 0, bytes_per_plane_in: stride, bytes_per_plane_out: stride };
        self.dispatch(input, out, pixels, 1, &s);
    }

    /// In-place variant (D7); no C equivalent. C allows `in == out` when the pixel sizes match. The input and
    /// output pixel sizes must be equal (panics otherwise). Built-in kernels run on a copy of the buffer, which
    /// gives the same bytes as C's pixel-by-pixel overwrite for that case. Plug-in kernels use their
    /// `run_in_place`.
    pub fn apply_in_place(&self, buf: &mut [u8], pixels: u32) {
        use super::state::pixel_size;
        assert_eq!(
            pixel_size(self.in_fmt),
            pixel_size(self.out_fmt),
            "in-place transform needs equal input and output pixel sizes"
        );
        let stride = Stride {
            bytes_per_line_in: 0,
            bytes_per_line_out: 0,
            bytes_per_plane_in: pixels.wrapping_mul(pixel_size(self.in_fmt)),
            bytes_per_plane_out: pixels.wrapping_mul(pixel_size(self.out_fmt)),
        };
        match (&self.kernel, &self.worker) {
            (Kernel::Plugin(k), None) => k.run_in_place(self, buf, pixels, 1, &stride),
            _ => {
                let tmp: Vec<u8> = buf.to_vec();
                self.dispatch(&tmp, buf, pixels, 1, &stride);
            }
        }
    }

    /// C: `cmsDoTransformLineStride`. `bpp_in`/`bpp_out` are `BytesPerPlaneIn/Out`.
    pub fn apply_line_stride(
        &self,
        input: &[u8],
        out: &mut [u8],
        ppl: u32,
        lines: u32,
        bpl_in: u32,
        bpl_out: u32,
        bpp_in: u32,
        bpp_out: u32,
    ) {
        let stride = Stride {
            bytes_per_line_in: bpl_in,
            bytes_per_line_out: bpl_out,
            bytes_per_plane_in: bpp_in,
            bytes_per_plane_out: bpp_out,
        };
        self.dispatch(input, out, ppl, lines, &stride);
    }

    /// Builds a transform from ready parts, for tests of the runners (no profile linking). The real
    /// constructors are in `create.rs`. Everything not listed takes its zero/default value. The cache seed is
    /// `cache_in = 0`, `cache_out` as given.
    #[doc(hidden)]
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts_for_tests(
        ctx: &Context,
        in_fmt: PixelFormat,
        out_fmt: PixelFormat,
        flags: u32,
        lut: Option<crate::lut::Pipeline>,
        gamut_check: Option<crate::lut::Pipeline>,
        from_input: Option<Formatter>,
        to_output: Option<Formatter>,
        kernel: Kernel,
        cache_out: [u16; MAX_CHANNELS],
    ) -> Transform {
        use crate::sig::ColorSpaceSig;
        use crate::types::CieXyz;
        Transform {
            ctx: ctx.clone(),
            in_fmt,
            out_fmt,
            flags,
            lut,
            gamut_check,
            from_input,
            to_output,
            kernel,
            cache_in: [0; MAX_CHANNELS],
            cache_out,
            entry_cs: ColorSpaceSig::RGB,
            exit_cs: ColorSpaceSig::RGB,
            entry_wp: CieXyz::default(),
            exit_wp: CieXyz::default(),
            sequence: None,
            input_colorants: None,
            output_colorants: None,
            rendering_intent: 0,
            adaptation_state: 1.0,
            worker: None,
            user_data: None,
        }
    }

    /// Installs a scheduler entry (tests).
    #[doc(hidden)]
    pub fn set_worker_for_tests(&mut self, w: Option<SchedulerEntry>) {
        self.worker = w;
    }
}
