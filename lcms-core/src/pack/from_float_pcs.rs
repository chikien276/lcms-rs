//! Float (normalized 0..1) -> Lab/XYZ packers of `cmspack.c` (unit `pack-lab-xyz-from-float`).
//!
//! Ported: `PackLabFloatFromFloat`, `PackLabDoubleFromFloat`, `PackEncodedBytesLabV2FromFloat`,
//! `PackEncodedWordsLabV2FromFloat`, `PackXYZFloatFromFloat`, `PackXYZDoubleFromFloat`.
//! All follow the `PackF` convention of `crate::format`: `(info, w, buf, pos, stride) -> new pos`.
//! Samples are stored in native byte order. The planar stride is divided by `PixelSize(OutputFormat)`
//! and the element index is computed in u32 like C. Out-of-range buffer accesses panic instead of UB.
//!
//! Quirks preserved: `PackEncodedBytesLabV2FromFloat` uses the V4 encoder (`cmsFloat2LabEncoded`) and
//! truncates with `>> 8`.

use crate::fixed::MAX_ENCODEABLE_XYZ;
use crate::format::TransformInfo;
use crate::pack::helpers::FormatInfo;
use crate::pcs::lab::{float_to_lab_encoded, float_to_lab_encoded_v2};
use crate::types::{CieLab, MAX_CHANNELS};

#[inline]
fn lab_vals(w: &[f32; MAX_CHANNELS]) -> [f64; 3] {
    [(w[0] as f64) * 100.0, (w[1] as f64) * 255.0 - 128.0, (w[2] as f64) * 255.0 - 128.0]
}

#[inline]
fn xyz_vals(w: &[f32; MAX_CHANNELS]) -> [f64; 3] {
    [
        (w[0] as f64) * MAX_ENCODEABLE_XYZ,
        (w[1] as f64) * MAX_ENCODEABLE_XYZ,
        (w[2] as f64) * MAX_ENCODEABLE_XYZ,
    ]
}

/// Stores 3 samples of `sz` bytes (via `put`), planar or chunky; returns the new position.
fn store3(
    info: &TransformInfo,
    buf: &mut [u8],
    pos: usize,
    stride: u32,
    sz: usize,
    put: impl Fn(&mut [u8], usize, usize),
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    if f.planar {
        let stride = stride / f.pixel_size();
        for i in 0..3u32 {
            let at = pos + (i.wrapping_mul(stride) as usize) * sz;
            put(buf, at, i as usize);
        }
        pos + sz
    } else {
        for i in 0..3usize {
            put(buf, pos + i * sz, i);
        }
        pos + (3 + f.extra as usize) * sz
    }
}

#[inline]
fn wr_f32(buf: &mut [u8], at: usize, v: f32) {
    buf[at..at + 4].copy_from_slice(&v.to_ne_bytes());
}
#[inline]
fn wr_f64(buf: &mut [u8], at: usize, v: f64) {
    buf[at..at + 8].copy_from_slice(&v.to_ne_bytes());
}
#[inline]
fn wr_u16(buf: &mut [u8], at: usize, v: u16) {
    buf[at..at + 2].copy_from_slice(&v.to_ne_bytes());
}

/// C: `PackLabFloatFromFloat` (src/cmspack.c)
pub fn pack_lab_float_from_float(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let v = lab_vals(w_out);
    store3(info, buf, pos, stride, 4, |b, at, i| wr_f32(b, at, v[i] as f32))
}

/// C: `PackLabDoubleFromFloat` (src/cmspack.c)
pub fn pack_lab_double_from_float(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let v = lab_vals(w_out);
    store3(info, buf, pos, stride, 8, |b, at, i| wr_f64(b, at, v[i]))
}

/// C: `PackEncodedBytesLabV2FromFloat` (src/cmspack.c)
pub fn pack_encoded_bytes_lab_v2_from_float(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let v = lab_vals(w_out);
    let wlab = float_to_lab_encoded(&CieLab { L: v[0], a: v[1], b: v[2] });
    store3(info, buf, pos, stride, 1, |b, at, i| b[at] = (wlab[i] >> 8) as u8)
}

/// C: `PackEncodedWordsLabV2FromFloat` (src/cmspack.c)
pub fn pack_encoded_words_lab_v2_from_float(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let v = lab_vals(w_out);
    let wlab = float_to_lab_encoded_v2(&CieLab { L: v[0], a: v[1], b: v[2] });
    store3(info, buf, pos, stride, 2, |b, at, i| wr_u16(b, at, wlab[i]))
}

/// C: `PackXYZFloatFromFloat` (src/cmspack.c)
pub fn pack_xyz_float_from_float(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let v = xyz_vals(w_out);
    store3(info, buf, pos, stride, 4, |b, at, i| wr_f32(b, at, v[i] as f32))
}

/// C: `PackXYZDoubleFromFloat` (src/cmspack.c)
pub fn pack_xyz_double_from_float(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let v = xyz_vals(w_out);
    store3(info, buf, pos, stride, 8, |b, at, i| wr_f64(b, at, v[i]))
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
    fn lab_float_chunky() {
        let ctx = Context::new();
        let i = info(&ctx, TYPE_Lab_FLT);
        let mut w = [0f32; MAX_CHANNELS];
        w[0] = 1.0;
        w[1] = 0.5;
        w[2] = 0.0;
        let mut buf = [0u8; 12];
        assert_eq!(pack_lab_float_from_float(&i, &w, &mut buf, 0, 0), 12);
        assert_eq!(f32::from_ne_bytes(buf[0..4].try_into().unwrap()), 100.0);
        assert_eq!(f32::from_ne_bytes(buf[4..8].try_into().unwrap()), -0.5);
        assert_eq!(f32::from_ne_bytes(buf[8..12].try_into().unwrap()), -128.0);
    }

    #[test]
    fn encoded_bytes_and_words() {
        let ctx = Context::new();
        let i = info(&ctx, TYPE_Lab_8);
        let mut w = [0f32; MAX_CHANNELS];
        w[0] = 1.0;
        w[1] = 128.0 / 255.0;
        w[2] = 128.0 / 255.0;
        let mut buf = [0u8; 3];
        assert_eq!(pack_encoded_bytes_lab_v2_from_float(&i, &w, &mut buf, 0, 0), 3);
        assert_eq!(buf, [0xFF, 0x80, 0x80]);
        let i = info(&ctx, TYPE_Lab_16);
        let mut buf = [0u8; 6];
        assert_eq!(pack_encoded_words_lab_v2_from_float(&i, &w, &mut buf, 0, 0), 6);
        assert_eq!(u16::from_ne_bytes([buf[0], buf[1]]), 0xFF00);
    }

    #[test]
    fn xyz_double_advance() {
        let ctx = Context::new();
        let i = info(&ctx, TYPE_XYZ_DBL);
        let mut w = [0f32; MAX_CHANNELS];
        w[1] = 1.0;
        let mut buf = [0u8; 24];
        assert_eq!(pack_xyz_double_from_float(&i, &w, &mut buf, 0, 0), 24);
        assert_eq!(f64::from_ne_bytes(buf[8..16].try_into().unwrap()), MAX_ENCODEABLE_XYZ);
    }
}
