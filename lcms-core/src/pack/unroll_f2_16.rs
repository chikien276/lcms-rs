//! Float / double / Lab / XYZ unrollers that produce 16-bit working values (C: src/cmspack.c, unit
//! `unroll-float-to16`). Cursor convention: `fn(&TransformInfo, w, buf, pos, stride) -> new pos`; samples are
//! native-endian and read unaligned from `buf`. Out-of-range reads panic (bounds-checked) instead of C's UB.
use crate::fixed::quick_saturate_word;
use crate::format::TransformInfo;
use crate::pack::helpers::{is_ink_space, reverse_flavor_16, FormatInfo};
use crate::pcs::lab::{float_to_lab_encoded, float_to_xyz_encoded};
use crate::types::{CieLab, CieXyz, MAX_CHANNELS};

#[inline]
fn rd_f64(buf: &[u8], at: usize) -> f64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&buf[at..at + 8]);
    f64::from_ne_bytes(b)
}

#[inline]
fn rd_f32(buf: &[u8], at: usize) -> f32 {
    let mut b = [0u8; 4];
    b.copy_from_slice(&buf[at..at + 4]);
    f32::from_ne_bytes(b)
}

#[inline]
fn put3(w: &mut [u16; MAX_CHANNELS], v: [u16; 3]) {
    w[0] = v[0];
    w[1] = v[1];
    w[2] = v[2];
}

/// C: `UnrollLabDoubleTo16`. Planar: three f64 planes `stride` bytes apart; chunky: L,a,b then `extra` doubles.
pub fn unroll_lab_double_to_16(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let s = stride as usize;
    if info.in_fmt.planar() {
        let lab = CieLab { L: rd_f64(buf, pos), a: rd_f64(buf, pos + s), b: rd_f64(buf, pos + 2 * s) };
        put3(w, float_to_lab_encoded(&lab));
        pos + 8
    } else {
        let lab = CieLab { L: rd_f64(buf, pos), a: rd_f64(buf, pos + 8), b: rd_f64(buf, pos + 16) };
        put3(w, float_to_lab_encoded(&lab));
        pos + 24 + info.in_fmt.extra() as usize * 8
    }
}

/// C: `UnrollLabFloatTo16`. f32 values widened to f64 before encoding.
pub fn unroll_lab_float_to_16(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let s = stride as usize;
    if info.in_fmt.planar() {
        let lab = CieLab {
            L: rd_f32(buf, pos) as f64,
            a: rd_f32(buf, pos + s) as f64,
            b: rd_f32(buf, pos + 2 * s) as f64,
        };
        put3(w, float_to_lab_encoded(&lab));
        pos + 4
    } else {
        let lab = CieLab {
            L: rd_f32(buf, pos) as f64,
            a: rd_f32(buf, pos + 4) as f64,
            b: rd_f32(buf, pos + 8) as f64,
        };
        put3(w, float_to_lab_encoded(&lab));
        pos + (3 + info.in_fmt.extra() as usize) * 4
    }
}

/// C: `UnrollXYZDoubleTo16`.
pub fn unroll_xyz_double_to_16(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let s = stride as usize;
    if info.in_fmt.planar() {
        let xyz = CieXyz { X: rd_f64(buf, pos), Y: rd_f64(buf, pos + s), Z: rd_f64(buf, pos + 2 * s) };
        put3(w, float_to_xyz_encoded(&xyz));
        pos + 8
    } else {
        let xyz = CieXyz { X: rd_f64(buf, pos), Y: rd_f64(buf, pos + 8), Z: rd_f64(buf, pos + 16) };
        put3(w, float_to_xyz_encoded(&xyz));
        pos + 24 + info.in_fmt.extra() as usize * 8
    }
}

/// C: `UnrollXYZFloatTo16`.
pub fn unroll_xyz_float_to_16(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let s = stride as usize;
    if info.in_fmt.planar() {
        let xyz = CieXyz {
            X: rd_f32(buf, pos) as f64,
            Y: rd_f32(buf, pos + s) as f64,
            Z: rd_f32(buf, pos + 2 * s) as f64,
        };
        put3(w, float_to_xyz_encoded(&xyz));
        pos + 4
    } else {
        let xyz = CieXyz {
            X: rd_f32(buf, pos) as f64,
            Y: rd_f32(buf, pos + 4) as f64,
            Z: rd_f32(buf, pos + 8) as f64,
        };
        put3(w, float_to_xyz_encoded(&xyz));
        pos + (3 + info.in_fmt.extra() as usize) * 4
    }
}

/// Shared body of `UnrollDoubleTo16` / `UnrollFloatTo16`. `elem` is the sample size (8 or 4). In the double
/// variant C narrows each sample through f32 first; the float variant reads f32 directly. Either way the
/// multiply by `maximum` is done in f64.
#[inline]
fn unroll_generic(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
    elem: usize,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n_chan = f.nchan as usize;
    let extra = f.extra as usize;
    let maximum: f64 = if is_ink_space(info.in_fmt) { 655.35 } else { 65535.0 };
    // C: Stride /= PixelSize(InputFormat); PixelSize is never 0.
    let stride = (stride / f.pixel_size()) as usize;
    let start = if f.extra_first() { extra } else { 0 };

    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        let el = if f.planar { (i + start) * stride } else { i + start };
        let at = pos + el * elem;
        let v: f32 = if elem == 8 { rd_f64(buf, at) as f32 } else { rd_f32(buf, at) };
        let mut vi = quick_saturate_word(v as f64 * maximum);
        if f.flavor {
            vi = reverse_flavor_16(vi);
        }
        w[index] = vi;
    }

    if extra == 0 && f.swap_first && n_chan > 0 {
        w[..n_chan].rotate_left(1);
    }

    if f.planar {
        pos + elem
    } else {
        pos + (n_chan + extra) * elem
    }
}

/// C: `UnrollDoubleTo16`. Ink spaces are percentages (maximum 655.35).
pub fn unroll_double_to_16(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    unroll_generic(info, w, buf, pos, stride, 8)
}

/// C: `UnrollFloatTo16`.
pub fn unroll_float_to_16(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    unroll_generic(info, w, buf, pos, stride, 4)
}

/// C: `UnrollDouble1Chan`. Gray double replicated to three channels.
pub fn unroll_double_1chan(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let v = quick_saturate_word(rd_f64(buf, pos) * 65535.0);
    w[0] = v;
    w[1] = v;
    w[2] = v;
    pos + 8
}
