//! Generic float -> 8/16-bit/float/double packers of `cmspack.c` (unit `pack-from-float-generic`).
//!
//! Ported: `PackBytesFromFloat`, `PackWordsFromFloat`, `PackFloatsFromFloat`, `PackDoublesFromFloat`.
//! All follow the `PackF` convention of `crate::format`: `(info, w, buf, pos, stride) -> new pos`.
//!
//! Arithmetic is done in f64 exactly like C (`f32 * f64` promotes). Samples are stored in native byte
//! order. The `Extra == 0 && SwapFirst` quirk (memmove one element right, then store the last computed
//! value at element 0) is reproduced as a rotate-right of the written elements.

use crate::fixed::{from_16_to_8, quick_saturate_word};
use crate::format::TransformInfo;
use crate::pack::helpers::FormatInfo;
use crate::types::MAX_CHANNELS;

/// Shared body. `size` is the element size in bytes, `stride_div` the divisor applied to `Stride`
/// (C: `Stride /= 2`, `Stride /= PixelSize`, or none), `conv` converts one f64 value to its stored bytes.
#[inline]
fn pack_generic(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
    size: usize,
    stride_div: u32,
    maximum: f64,
    conv: impl Fn(f64) -> [u8; 8],
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    let n_chan = f.nchan as usize;
    let extra = f.extra;
    let start = if f.extra_first() { extra } else { 0 };
    let stride = stride / stride_div;
    let mut last = [0u8; 8];

    for i in 0..f.nchan {
        let index = if f.do_swap { n_chan - i as usize - 1 } else { i as usize };
        let mut v = w_out[index] as f64 * maximum;
        if f.flavor {
            v = maximum - v;
        }
        last = conv(v);
        let elem = if f.planar {
            (i.wrapping_add(start)).wrapping_mul(stride) as usize
        } else {
            (i + start) as usize
        };
        let at = pos + elem * size;
        buf[at..at + size].copy_from_slice(&last[..size]);
    }

    // C: memmove(swap1 + 1, swap1, (nChan - 1) * size); *swap1 = v;
    // DIVERGENCE(pack-from-float-generic): C underflows the memmove length for nChan == 0; Rust does nothing.
    if extra == 0 && f.swap_first && n_chan > 0 {
        buf.copy_within(pos..pos + (n_chan - 1) * size, pos + size);
        buf[pos..pos + size].copy_from_slice(&last[..size]);
    }

    if f.planar {
        pos + size
    } else {
        pos + (n_chan + extra as usize) * size
    }
}

/// C: `PackBytesFromFloat`.
pub fn pack_bytes_from_float(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    pack_generic(info, w_out, buf, pos, stride, 1, 1, 65535.0, |v| {
        let mut b = [0u8; 8];
        b[0] = from_16_to_8(quick_saturate_word(v));
        b
    })
}

/// C: `PackWordsFromFloat` (`Stride /= 2`).
pub fn pack_words_from_float(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    pack_generic(info, w_out, buf, pos, stride, 2, 2, 65535.0, |v| {
        let mut b = [0u8; 8];
        b[..2].copy_from_slice(&quick_saturate_word(v).to_ne_bytes());
        b
    })
}

/// C: `PackFloatsFromFloat` (`Stride /= PixelSize`; ink spaces scale by 100).
pub fn pack_floats_from_float(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    let maximum = if f.is_ink() { 100.0 } else { 1.0 };
    pack_generic(info, w_out, buf, pos, stride, 4, f.pixel_size(), maximum, |v| {
        let mut b = [0u8; 8];
        b[..4].copy_from_slice(&(v as f32).to_ne_bytes());
        b
    })
}

/// C: `PackDoublesFromFloat` (`Stride /= PixelSize`; ink spaces scale by 100).
pub fn pack_doubles_from_float(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    let maximum = if f.is_ink() { 100.0 } else { 1.0 };
    pack_generic(info, w_out, buf, pos, stride, 8, f.pixel_size(), maximum, |v| v.to_ne_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::format::*;

    fn info(ctx: &Context, fmt: u32) -> TransformInfo<'_> {
        TransformInfo { in_fmt: PixelFormat(fmt), out_fmt: PixelFormat(fmt), ctx, flags: 0 }
    }

    #[test]
    fn bytes_rgb() {
        let ctx = Context::new();
        let fmt = colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(1);
        let mut w = [0f32; MAX_CHANNELS];
        w[0] = 1.0;
        w[1] = 0.5;
        w[2] = 0.0;
        let mut b = [0u8; 4];
        let n = pack_bytes_from_float(&info(&ctx, fmt), &w, &mut b, 0, 0);
        assert_eq!(n, 3);
        assert_eq!(&b[..3], &[255, 128, 0]);
    }

    #[test]
    fn swapfirst_rotates() {
        let ctx = Context::new();
        let fmt = colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(2) | swapfirst_sh(1);
        let mut w = [0f32; MAX_CHANNELS];
        w[0] = 1.0;
        w[2] = 0.5;
        let mut b = [0u8; 6];
        pack_words_from_float(&info(&ctx, fmt), &w, &mut b, 0, 0);
        let g = |i: usize| u16::from_ne_bytes([b[2 * i], b[2 * i + 1]]);
        assert_eq!((g(0), g(1), g(2)), (32768, 65535, 0));
    }
}
