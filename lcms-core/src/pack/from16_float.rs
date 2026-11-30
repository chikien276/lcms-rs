//! 16-bit -> float/double packers of `cmspack.c` (unit `pack-from16-float-dest`).
//!
//! Ported: `PackLabDoubleFrom16`, `PackLabFloatFrom16`, `PackXYZDoubleFrom16`, `PackXYZFloatFrom16`,
//! `PackDoubleFrom16`, `PackFloatFrom16`. All follow the `Pack16` convention of `crate::format`:
//! `(info, w, buf, pos, stride) -> new pos`. Samples are stored in native byte order.
//!
//! Quirks preserved from C (PLAN 4.2): with `Reverse` the value is `maximum - w/maximum` (not `1 - v`);
//! with `Extra == 0 && SwapFirst` the pixel is rotated by one sample (memmove) and the first sample is
//! overwritten by the last computed value; the planar stride is divided by the sample size and the
//! planar index arithmetic is done in u32 like C. Out-of-range buffer accesses panic instead of UB.

use crate::format::TransformInfo;
use crate::pack::helpers::FormatInfo;
use crate::pcs::lab::lab_encoded_to_float;
use crate::pcs::lab::xyz_encoded_to_float;
use crate::types::MAX_CHANNELS;

#[inline]
fn wr_f64(buf: &mut [u8], at: usize, v: f64) {
    buf[at..at + 8].copy_from_slice(&v.to_ne_bytes());
}

#[inline]
fn wr_f32(buf: &mut [u8], at: usize, v: f32) {
    buf[at..at + 4].copy_from_slice(&v.to_ne_bytes());
}

/// Planar element offset `idx * stride` computed in u32 like C, as a byte offset for sample size `sz`.
#[inline]
fn planar_off(pos: usize, idx: u32, stride: u32, sz: usize) -> usize {
    pos + (idx.wrapping_mul(stride) as usize) * sz
}

/// Writes three f64/f32 values (planar or chunky) and returns the new position. `vals` are f64; for the
/// float variants they are narrowed at store.
fn store3(
    info: &TransformInfo,
    buf: &mut [u8],
    pos: usize,
    stride: u32,
    vals: [f64; 3],
    double: bool,
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    let sz = if double { 8 } else { 4 };
    let put = |buf: &mut [u8], at: usize, v: f64| {
        if double {
            wr_f64(buf, at, v)
        } else {
            wr_f32(buf, at, v as f32)
        }
    };
    if f.planar {
        let stride = stride / f.pixel_size();
        for (i, v) in vals.iter().enumerate() {
            put(buf, planar_off(pos, i as u32, stride, sz), *v);
        }
        pos + sz
    } else {
        for (i, v) in vals.iter().enumerate() {
            put(buf, pos + i * sz, *v);
        }
        pos + (3 + f.extra as usize) * sz
    }
}

/// C: `PackLabDoubleFrom16` (src/cmspack.c)
pub fn pack_lab_double_from16(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let lab = lab_encoded_to_float(&[w_out[0], w_out[1], w_out[2]]);
    store3(info, buf, pos, stride, [lab.L, lab.a, lab.b], true)
}

/// C: `PackLabFloatFrom16` (src/cmspack.c)
pub fn pack_lab_float_from16(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let lab = lab_encoded_to_float(&[w_out[0], w_out[1], w_out[2]]);
    store3(info, buf, pos, stride, [lab.L, lab.a, lab.b], false)
}

/// C: `PackXYZDoubleFrom16` (src/cmspack.c)
pub fn pack_xyz_double_from16(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let xyz = xyz_encoded_to_float(&[w_out[0], w_out[1], w_out[2]]);
    store3(info, buf, pos, stride, [xyz.X, xyz.Y, xyz.Z], true)
}

/// C: `PackXYZFloatFrom16` (src/cmspack.c)
pub fn pack_xyz_float_from16(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let xyz = xyz_encoded_to_float(&[w_out[0], w_out[1], w_out[2]]);
    store3(info, buf, pos, stride, [xyz.X, xyz.Y, xyz.Z], false)
}

fn pack_generic(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
    double: bool,
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    let n_chan = f.nchan;
    let extra = f.extra;
    let sz: usize = if double { 8 } else { 4 };
    let maximum: f64 = if f.is_ink() { 655.35 } else { 65535.0 };
    let mut v: f64 = 0.0;
    let stride = stride / f.pixel_size();
    let start: u32 = if f.extra_first() { extra } else { 0 };

    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        v = (w_out[index as usize] as f64) / maximum;
        if f.flavor {
            v = maximum - v;
        }
        let at = if f.planar {
            planar_off(pos, i.wrapping_add(start), stride, sz)
        } else {
            pos + ((i + start) as usize) * sz
        };
        if double {
            wr_f64(buf, at, v);
        } else {
            wr_f32(buf, at, v as f32);
        }
    }

    if extra == 0 && f.swap_first && n_chan > 0 {
        buf.copy_within(pos..pos + (n_chan as usize - 1) * sz, pos + sz);
        if double {
            wr_f64(buf, pos, v);
        } else {
            wr_f32(buf, pos, v as f32);
        }
    }

    if f.planar {
        pos + sz
    } else {
        pos + (n_chan + extra) as usize * sz
    }
}

/// C: `PackDoubleFrom16` (src/cmspack.c)
pub fn pack_double_from16(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    pack_generic(info, w_out, buf, pos, stride, true)
}

/// C: `PackFloatFrom16` (src/cmspack.c)
pub fn pack_float_from16(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    pack_generic(info, w_out, buf, pos, stride, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::format::*;

    fn info(ctx: &Context, f: PixelFormat) -> TransformInfo<'_> {
        TransformInfo { in_fmt: f, out_fmt: f, ctx, flags: 0 }
    }

    #[test]
    fn double_rgb_chunky() {
        let ctx = Context::new();
        let i = info(&ctx, TYPE_RGB_DBL);
        let mut w = [0u16; MAX_CHANNELS];
        w[0] = 65535;
        w[1] = 0;
        w[2] = 32768;
        let mut buf = [0u8; 24];
        let n = pack_double_from16(&i, &w, &mut buf, 0, 0);
        assert_eq!(n, 24);
        assert_eq!(f64::from_ne_bytes(buf[0..8].try_into().unwrap()), 1.0);
        assert_eq!(f64::from_ne_bytes(buf[16..24].try_into().unwrap()), 32768.0 / 65535.0);
    }

    #[test]
    fn lab_float_advance() {
        let ctx = Context::new();
        let i = info(&ctx, TYPE_Lab_FLT);
        let w = [0u16; MAX_CHANNELS];
        let mut buf = [0u8; 12];
        assert_eq!(pack_lab_float_from16(&i, &w, &mut buf, 0, 0), 12);
    }
}
