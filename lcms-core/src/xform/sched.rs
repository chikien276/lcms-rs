//! Scheduling support for transforms (PLAN 3.9). Clean-room: designed only from PLAN 3.9 and the
//! worker/stride logic of src/cmsxform.c (`cmsDoTransformLineStride` and the kernels). `plugins/` was not consulted.
//!
//! * [`SerialScheduler`]: the default scheduler. One worker call over the whole image, which is the same call
//!   the C library makes when no parallelization plug-in is registered.
//! * [`plan_stripes`] / [`output_layout`]: pure `no_std` arithmetic that cuts an image into stripes (by lines, or
//!   by pixels for a single line) for a parallel scheduler (see `lcms-std::threaded`).
//!
//! Scheduler closure contract: the kernel closure receives whole buffers and applies the [`WorkSlice`] byte
//! offsets itself.
use super::{Scheduler, Transform, WorkSlice};
use crate::format::{PixelFormat, Stride};
use alloc::vec;
use alloc::vec::Vec;

/// Runs the worker once over the whole image. Registering it is equivalent to registering no scheduler.
#[derive(Clone, Copy, Debug, Default)]
pub struct SerialScheduler;

impl Scheduler for SerialScheduler {
    fn run(
        &self,
        _x: &Transform,
        input: &[u8],
        out: &mut [u8],
        ppl: u32,
        lines: u32,
        stride: &Stride,
        kernel: &(dyn Fn(&WorkSlice, &[u8], &mut [u8]) + Sync),
    ) {
        let ws = WorkSlice { in_offset: 0, out_offset: 0, pixels_per_line: ppl, lines, stride: *stride };
        kernel(&ws, input, out);
    }
}

/// How the output bytes of a call are laid out, which decides whether stripes can be written in parallel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutLayout {
    /// Every line is one contiguous byte range and the ranges of different lines do not overlap (chunky
    /// formats, or a single plane). A stripe owns one contiguous output range.
    Contiguous,
    /// Several planes. The bytes written by different stripes are disjoint but their ranges interleave, so
    /// stripes cannot be given separate sub-slices.
    Planar,
    /// Lines or planes overlap (or the layout is not understood). The call must run serially.
    Overlapping,
}

/// Bytes of one pixel on one side: chunky formats carry all channels, planar formats one sample per plane.
fn pixel_bytes(fmt: PixelFormat) -> u64 {
    let sample = fmt.bytes_per_sample() as u64;
    if fmt.planar() {
        sample
    } else {
        sample * (fmt.channels() as u64 + fmt.extra() as u64)
    }
}

/// Classifies the output layout of a call. Pure arithmetic on the format and the strides.
pub fn output_layout(out_fmt: PixelFormat, ppl: u32, lines: u32, stride: &Stride) -> OutLayout {
    let nplanes = if out_fmt.planar() { out_fmt.channels() as u64 + out_fmt.extra() as u64 } else { 1 };
    let row = ppl as u64 * pixel_bytes(out_fmt); // bytes of one plane of one line (whole line if chunky)
    let bpl = stride.bytes_per_line_out as u64;
    let bpp = stride.bytes_per_plane_out as u64;
    let lines = lines as u64;
    if nplanes > 1 && bpp < row {
        return OutLayout::Overlapping;
    }
    if lines > 1 && bpl < row {
        return OutLayout::Overlapping;
    }
    if nplanes <= 1 {
        return OutLayout::Contiguous;
    }
    // Planar, several planes.
    if lines <= 1 {
        return OutLayout::Planar;
    }
    // Several lines: either each line's planes fit inside the line pitch (lines are contiguous ranges), or the
    // planes are far enough apart that one plane holds all the lines.
    if bpl >= (nplanes - 1) * bpp + row {
        OutLayout::Planar
    } else if bpp >= lines * bpl {
        OutLayout::Planar
    } else {
        OutLayout::Overlapping
    }
}

/// Byte length of the contiguous output range written by a slice when the layout is [`OutLayout::Contiguous`].
pub fn contiguous_out_extent(out_fmt: PixelFormat, ws: &WorkSlice) -> u64 {
    let last = ws.pixels_per_line as u64 * pixel_bytes(out_fmt);
    if ws.lines == 0 || ws.pixels_per_line == 0 {
        return 0;
    }
    (ws.lines as u64 - 1) * ws.stride.bytes_per_line_out as u64 + last
}

/// Splits `total` items into `n` parts as evenly as possible (the first `total % n` parts get one more).
fn part(total: u32, n: u32, k: u32) -> (u32, u32) {
    let base = total / n;
    let rem = total % n;
    let count = base + (k < rem) as u32;
    let start = k * base + k.min(rem);
    (start, count)
}

/// Cuts a call into at most `max_stripes` disjoint [`WorkSlice`]s that together cover every pixel exactly once.
///
/// * More than one line: the stripes are runs of whole lines.
/// * One line: the stripes are runs of pixels. The slice offsets point at the first pixel (a pixel is the
///   chunky pixel size, or one sample for planar formats, so the plane offsets of the kernel still apply).
/// * No stripe is made smaller than `min_pixels` pixels (0 counts as 1), so small images stay in one slice.
///
/// The caller is responsible for checking [`output_layout`] first. Returns one slice covering the whole call
/// when splitting is not worthwhile or an offset does not fit a `usize`.
pub fn plan_stripes(
    in_fmt: PixelFormat,
    out_fmt: PixelFormat,
    ppl: u32,
    lines: u32,
    stride: &Stride,
    max_stripes: usize,
    min_pixels: u32,
) -> Vec<WorkSlice> {
    let whole = WorkSlice { in_offset: 0, out_offset: 0, pixels_per_line: ppl, lines, stride: *stride };
    let by_lines = lines > 1;
    let units = if by_lines { lines } else { ppl };
    let total_pixels = ppl as u64 * lines as u64;
    let min_pixels = min_pixels.max(1) as u64;
    let n = (max_stripes as u64).min(units as u64).min(total_pixels / min_pixels);
    if n <= 1 {
        return vec![whole];
    }
    let n = n as u32;
    let (in_unit, out_unit) = if by_lines {
        (stride.bytes_per_line_in as u64, stride.bytes_per_line_out as u64)
    } else {
        (pixel_bytes(in_fmt), pixel_bytes(out_fmt))
    };
    let mut v = Vec::with_capacity(n as usize);
    for k in 0..n {
        let (start, count) = part(units, n, k);
        let (Ok(io), Ok(oo)) = (usize::try_from(start as u64 * in_unit), usize::try_from(start as u64 * out_unit)) else {
            return vec![whole];
        };
        let (p, l) = if by_lines { (ppl, count) } else { (count, 1) };
        v.push(WorkSlice { in_offset: io, out_offset: oo, pixels_per_line: p, lines: l, stride: *stride });
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::*;

    fn covered(v: &[WorkSlice], ppl: u32, lines: u32) -> bool {
        let n: u64 = v.iter().map(|w| w.pixels_per_line as u64 * w.lines as u64).sum();
        n == ppl as u64 * lines as u64
    }

    #[test]
    fn line_split_covers_all() {
        let st = Stride { bytes_per_line_in: 30, bytes_per_line_out: 40, bytes_per_plane_in: 0, bytes_per_plane_out: 0 };
        for lines in 2..40u32 {
            for w in 1..9usize {
                let v = plan_stripes(TYPE_RGB_8, TYPE_CMYK_8, 10, lines, &st, w, 1);
                assert!(v.len() <= w && covered(&v, 10, lines));
                let mut next = 0;
                for s in &v {
                    assert_eq!(s.in_offset, next * 30);
                    assert_eq!(s.out_offset, next * 40);
                    next += s.lines as usize;
                }
                assert_eq!(next, lines as usize);
            }
        }
    }

    #[test]
    fn pixel_split_offsets() {
        let st = Stride::default();
        let v = plan_stripes(TYPE_RGB_16, TYPE_CMYK_8, 1000, 1, &st, 4, 1);
        assert_eq!(v.len(), 4);
        assert_eq!(v[1].in_offset, 250 * 6);
        assert_eq!(v[1].out_offset, 250 * 4);
        let p = plan_stripes(TYPE_RGB_16_PLANAR, TYPE_RGB_16_PLANAR, 1001, 1, &st, 4, 1);
        assert_eq!(p[1].in_offset, 251 * 2);
        assert!(covered(&p, 1001, 1));
    }

    #[test]
    fn min_pixels_keeps_small_images_whole() {
        let st = Stride::default();
        assert_eq!(plan_stripes(TYPE_RGB_8, TYPE_RGB_8, 100, 1, &st, 8, 64).len(), 1);
        assert_eq!(plan_stripes(TYPE_RGB_8, TYPE_RGB_8, 100, 1, &st, 8, 25).len(), 4);
    }

    #[test]
    fn layouts() {
        let chunky = Stride { bytes_per_line_in: 0, bytes_per_line_out: 30, bytes_per_plane_in: 0, bytes_per_plane_out: 0 };
        assert_eq!(output_layout(TYPE_RGB_8, 10, 4, &chunky), OutLayout::Contiguous);
        let tight = Stride { bytes_per_line_out: 29, ..chunky };
        assert_eq!(output_layout(TYPE_RGB_8, 10, 4, &tight), OutLayout::Overlapping);
        // Planar, plane holds all lines.
        let pl = Stride { bytes_per_line_out: 10, bytes_per_plane_out: 40, ..chunky };
        assert_eq!(output_layout(TYPE_RGB_8_PLANAR, 10, 4, &pl), OutLayout::Planar);
        let bad = Stride { bytes_per_line_out: 10, bytes_per_plane_out: 20, ..chunky };
        assert_eq!(output_layout(TYPE_RGB_8_PLANAR, 10, 4, &bad), OutLayout::Overlapping);
    }
}
