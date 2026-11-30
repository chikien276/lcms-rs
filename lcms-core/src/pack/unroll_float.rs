//! Unrollers that produce `f32` pixels (unit `unroll-to-float`): everything in `cmspack.c` named
//! `Unroll*ToFloat`, plus `lab4toFloat`.
//!
//! All unrollers follow the `UnrollF` convention: read one pixel at `pos`, fill `w`, return the position of
//! the next pixel. Bounds are checked by slice indexing.

use crate::fixed::{from_8_to_16, MAX_ENCODEABLE_XYZ};
use crate::format::TransformInfo;
use crate::pack::helpers::{fom_lab_v2_to_lab_v4, FormatInfo};
use crate::types::MAX_CHANNELS;

#[inline]
fn rd_u8(buf: &[u8], pos: usize, idx: u32) -> u8 {
    buf[pos + idx as usize]
}

#[inline]
fn rd_u16(buf: &[u8], pos: usize, idx: u32) -> u16 {
    let o = pos + (idx as usize) * 2;
    u16::from_ne_bytes([buf[o], buf[o + 1]])
}

#[inline]
fn rd_f32(buf: &[u8], pos: usize, idx: u32) -> f32 {
    let o = pos + (idx as usize) * 4;
    f32::from_ne_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]])
}

#[inline]
fn rd_f64(buf: &[u8], pos: usize, idx: u32) -> f64 {
    let o = pos + (idx as usize) * 8;
    f64::from_ne_bytes([
        buf[o],
        buf[o + 1],
        buf[o + 2],
        buf[o + 3],
        buf[o + 4],
        buf[o + 5],
        buf[o + 6],
        buf[o + 7],
    ])
}

/// The `Extra == 0 && SwapFirst` rotation: move `w[0]` to the end (`memmove` + store).
#[inline]
fn rotate_swap_first(w: &mut [f32; MAX_CHANNELS], n_chan: u32, extra: u32, swap_first: bool) {
    // DIVERGENCE(unroll-to-float): C computes `(nChan - 1) * sizeof(float)` and writes `wIn[nChan - 1]`,
    // which underflows for nChan == 0 (UB). Rust does nothing in that case.
    if extra == 0 && swap_first && n_chan > 0 {
        let n = n_chan as usize;
        let tmp = w[0];
        w.copy_within(1..n, 0);
        w[n - 1] = tmp;
    }
}

#[inline]
fn next_pos(f: &FormatInfo, pos: usize, size: usize) -> usize {
    if f.planar {
        pos + size
    } else {
        pos + (f.nchan + f.extra) as usize * size
    }
}

/// C: `Unroll8ToFloat` (src/cmspack.c). Any 8-bit input to float.
pub fn unroll8_to_float(
    info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n_chan = f.nchan;
    let stride = stride / f.pixel_size();
    let start = if f.extra_first() { f.extra } else { 0 };
    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        let mut v: f32 = if f.planar {
            rd_u8(buf, pos, (i + start).wrapping_mul(stride)) as f32
        } else {
            rd_u8(buf, pos, i + start) as f32
        };
        v /= 255.0f32;
        w[index as usize] = if f.flavor { 1.0f32 - v } else { v };
    }
    rotate_swap_first(w, n_chan, f.extra, f.swap_first);
    next_pos(&f, pos, 1)
}

/// C: `Unroll16ToFloat` (src/cmspack.c). Any 16-bit input to float.
pub fn unroll16_to_float(
    info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n_chan = f.nchan;
    let stride = stride / f.pixel_size();
    let start = if f.extra_first() { f.extra } else { 0 };
    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        let mut v: f32 = if f.planar {
            rd_u16(buf, pos, (i + start).wrapping_mul(stride)) as f32
        } else {
            rd_u16(buf, pos, i + start) as f32
        };
        v /= 65535.0f32;
        w[index as usize] = if f.flavor { 1.0f32 - v } else { v };
    }
    rotate_swap_first(w, n_chan, f.extra, f.swap_first);
    next_pos(&f, pos, 2)
}

/// C: `UnrollFloatsToFloat` (src/cmspack.c). Float input, with premultiplied alpha and ink scaling.
pub fn unroll_floats_to_float(
    info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n_chan = f.nchan;
    let extra_first = f.extra_first();
    let maximum: f32 = if f.is_ink() { 100.0f32 } else { 1.0f32 };
    let mut alpha_factor: f32 = 1.0f32;
    let stride = stride / f.pixel_size();

    if f.premul && f.extra != 0 {
        alpha_factor = if f.planar {
            (if extra_first { rd_f32(buf, pos, 0) } else { rd_f32(buf, pos, n_chan.wrapping_mul(stride)) })
                / maximum
        } else {
            (if extra_first { rd_f32(buf, pos, 0) } else { rd_f32(buf, pos, n_chan) }) / maximum
        };
    }

    let start = if extra_first { f.extra } else { 0 };
    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        let mut v: f32 = if f.planar {
            rd_f32(buf, pos, (i + start).wrapping_mul(stride))
        } else {
            rd_f32(buf, pos, i + start)
        };
        if f.premul && alpha_factor > 0.0f32 {
            v /= alpha_factor;
        }
        v /= maximum;
        w[index as usize] = if f.flavor { 1.0f32 - v } else { v };
    }
    rotate_swap_first(w, n_chan, f.extra, f.swap_first);
    next_pos(&f, pos, 4)
}

/// C: `UnrollDoublesToFloat` (src/cmspack.c). Double input, computed in f64 and narrowed at the end.
pub fn unroll_doubles_to_float(
    info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n_chan = f.nchan;
    let extra_first = f.extra_first();
    let maximum: f64 = if f.is_ink() { 100.0 } else { 1.0 };
    let mut alpha_factor: f64 = 1.0;
    let stride = stride / f.pixel_size();

    if f.premul && f.extra != 0 {
        alpha_factor = if f.planar {
            (if extra_first { rd_f64(buf, pos, 0) } else { rd_f64(buf, pos, n_chan.wrapping_mul(stride)) })
                / maximum
        } else {
            (if extra_first { rd_f64(buf, pos, 0) } else { rd_f64(buf, pos, n_chan) }) / maximum
        };
    }

    let start = if extra_first { f.extra } else { 0 };
    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        let mut v: f64 = if f.planar {
            rd_f64(buf, pos, (i + start).wrapping_mul(stride))
        } else {
            rd_f64(buf, pos, i + start)
        };
        if f.premul && alpha_factor > 0.0 {
            v /= alpha_factor;
        }
        v /= maximum;
        w[index as usize] = (if f.flavor { 1.0 - v } else { v }) as f32;
    }
    rotate_swap_first(w, n_chan, f.extra, f.swap_first);
    next_pos(&f, pos, 8)
}

/// C: `UnrollLabDoubleToFloat` (src/cmspack.c). Lab doubles (L 0..100, a/b -128..127) to 0..1.
pub fn unroll_lab_double_to_float(
    info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    if f.planar {
        let stride = stride / f.pixel_size();
        w[0] = (rd_f64(buf, pos, 0) / 100.0) as f32;
        w[1] = ((rd_f64(buf, pos, stride) + 128.0) / 255.0) as f32;
        w[2] = ((rd_f64(buf, pos, stride.wrapping_mul(2)) + 128.0) / 255.0) as f32;
        pos + 8
    } else {
        w[0] = (rd_f64(buf, pos, 0) / 100.0) as f32;
        w[1] = ((rd_f64(buf, pos, 1) + 128.0) / 255.0) as f32;
        w[2] = ((rd_f64(buf, pos, 2) + 128.0) / 255.0) as f32;
        pos + 8 * (3 + f.extra) as usize
    }
}

/// C: `UnrollLabFloatToFloat` (src/cmspack.c). Lab floats to 0..1. The `+ 128` is done in f32 and the
/// division by `255.0` in f64, as in C.
pub fn unroll_lab_float_to_float(
    info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let (i0, i1, i2, step) = if f.planar {
        let stride = stride / f.pixel_size();
        (0, stride, stride.wrapping_mul(2), 4)
    } else {
        (0, 1, 2, 4 * (3 + f.extra) as usize)
    };
    w[0] = ((rd_f32(buf, pos, i0) as f64) / 100.0) as f32;
    w[1] = (((rd_f32(buf, pos, i1) + 128.0f32) as f64) / 255.0) as f32;
    w[2] = (((rd_f32(buf, pos, i2) + 128.0f32) as f64) / 255.0) as f32;
    pos + step
}

/// C: `UnrollXYZDoubleToFloat` (src/cmspack.c). XYZ doubles divided by `MAX_ENCODEABLE_XYZ`.
pub fn unroll_xyz_double_to_float(
    info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let (i1, i2, step) = if f.planar {
        let stride = stride / f.pixel_size();
        (stride, stride.wrapping_mul(2), 8)
    } else {
        (1, 2, 8 * (3 + f.extra) as usize)
    };
    w[0] = (rd_f64(buf, pos, 0) / MAX_ENCODEABLE_XYZ) as f32;
    w[1] = (rd_f64(buf, pos, i1) / MAX_ENCODEABLE_XYZ) as f32;
    w[2] = (rd_f64(buf, pos, i2) / MAX_ENCODEABLE_XYZ) as f32;
    pos + step
}

/// C: `UnrollXYZFloatToFloat` (src/cmspack.c). XYZ floats divided (in f64) by `MAX_ENCODEABLE_XYZ`.
pub fn unroll_xyz_float_to_float(
    info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let (i1, i2, step) = if f.planar {
        let stride = stride / f.pixel_size();
        (stride, stride.wrapping_mul(2), 4)
    } else {
        (1, 2, 4 * (3 + f.extra) as usize)
    };
    w[0] = ((rd_f32(buf, pos, 0) as f64) / MAX_ENCODEABLE_XYZ) as f32;
    w[1] = ((rd_f32(buf, pos, i1) as f64) / MAX_ENCODEABLE_XYZ) as f32;
    w[2] = ((rd_f32(buf, pos, i2) as f64) / MAX_ENCODEABLE_XYZ) as f32;
    pos + step
}

/// C: `lab4toFloat` (src/cmspack.c). Lab V4 16-bit words to 0..1 floats, all in f32.
#[inline]
pub fn lab4_to_float(w: &mut [f32; MAX_CHANNELS], lab4: [u16; 3]) {
    let l: f32 = (lab4[0] as f32) / 655.35f32;
    let a: f32 = ((lab4[1] as f32) / 257.0f32) - 128.0f32;
    let b: f32 = ((lab4[2] as f32) / 257.0f32) - 128.0f32;
    w[0] = l / 100.0f32;
    w[1] = (a + 128.0f32) / 255.0f32;
    w[2] = (b + 128.0f32) / 255.0f32;
}

/// C: `UnrollLabV2_8ToFloat` (src/cmspack.c). Three Lab V2 bytes.
pub fn unroll_lab_v2_8_to_float(
    _info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let lab4 = [
        fom_lab_v2_to_lab_v4(from_8_to_16(buf[pos])),
        fom_lab_v2_to_lab_v4(from_8_to_16(buf[pos + 1])),
        fom_lab_v2_to_lab_v4(from_8_to_16(buf[pos + 2])),
    ];
    lab4_to_float(w, lab4);
    pos + 3
}

/// C: `UnrollALabV2_8ToFloat` (src/cmspack.c). Alpha byte first, then three Lab V2 bytes.
pub fn unroll_alab_v2_8_to_float(
    _info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let pos = pos + 1; // A
    let lab4 = [
        fom_lab_v2_to_lab_v4(from_8_to_16(buf[pos])),
        fom_lab_v2_to_lab_v4(from_8_to_16(buf[pos + 1])),
        fom_lab_v2_to_lab_v4(from_8_to_16(buf[pos + 2])),
    ];
    lab4_to_float(w, lab4);
    pos + 3
}

/// C: `UnrollLabV2_16ToFloat` (src/cmspack.c). Three Lab V2 16-bit words (native order, no swap).
pub fn unroll_lab_v2_16_to_float(
    _info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let lab4 = [
        fom_lab_v2_to_lab_v4(rd_u16(buf, pos, 0)),
        fom_lab_v2_to_lab_v4(rd_u16(buf, pos, 1)),
        fom_lab_v2_to_lab_v4(rd_u16(buf, pos, 2)),
    ];
    lab4_to_float(w, lab4);
    pos + 6
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::format::*;

    fn run(f: UnrollF, fmt: PixelFormat, buf: &[u8], stride: u32) -> ([f32; MAX_CHANNELS], usize) {
        let ctx = Context::new();
        let info = TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx: &ctx, flags: 0 };
        let mut w = [0f32; MAX_CHANNELS];
        let n = f(&info, &mut w, buf, 0, stride);
        (w, n)
    }

    #[test]
    fn rgb8_chunky() {
        let (w, n) = run(unroll8_to_float, TYPE_RGB_8, &[255, 0, 51], 0);
        assert_eq!(&w[..3], &[1.0, 0.0, 51.0f32 / 255.0]);
        assert_eq!(n, 3);
    }

    #[test]
    fn zero_channels_swapfirst_does_not_underflow() {
        let fmt = PixelFormat(1 << 14);
        let (_, n) = run(unroll8_to_float, fmt, &[1, 2, 3], 0);
        assert_eq!(n, 0);
    }

    #[test]
    fn bgr8_swaps() {
        let (w, _) = run(unroll8_to_float, TYPE_BGR_8, &[255, 0, 51], 0);
        assert_eq!(&w[..3], &[51.0f32 / 255.0, 0.0, 1.0]);
    }

    #[test]
    fn lab_v2_16_white() {
        let mut b = [0u8; 6];
        b[0..2].copy_from_slice(&0xff00u16.to_ne_bytes());
        b[2..4].copy_from_slice(&0x8000u16.to_ne_bytes());
        b[4..6].copy_from_slice(&0x8000u16.to_ne_bytes());
        let (w, n) = run(unroll_lab_v2_16_to_float, TYPE_LabV2_16, &b, 0);
        assert_eq!(n, 6);
        assert!((w[0] - 1.0).abs() < 1e-6);
    }
}
