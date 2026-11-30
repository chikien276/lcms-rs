//! Generic 16-bit -> 8/16-bit packers of `cmspack.c` (unit `pack16-generic`).
//!
//! Ported: `PackChunkyBytes`, `PackChunkyWords`, `PackPlanarBytes`, `PackPlanarWords`.
//! All follow the `Pack16` convention of `crate::format`: `(info, w, buf, pos, stride) -> new pos`.
//!
//! Quirks preserved from C (PLAN 4.2): the premultiply alpha is read back from the *output buffer*
//! (before the pixel is written); with `Premul && Extra == 0` the factor stays 0 (all channels become 0);
//! `PackChunkyWords` multiplies the endian-swapped value; `PackPlanarWords` reads alpha without byte
//! swapping (native order). Words are stored in native byte order.

use crate::fixed::{from_16_to_8, from_8_to_16, to_fixed_domain};
use crate::format::TransformInfo;
use crate::pack::helpers::{change_endian, reverse_flavor_16, FormatInfo};
use crate::types::MAX_CHANNELS;

/// C: `v * alpha_factor + 0x8000 >> 16` on u32.
#[inline]
fn premul(v: u16, alpha_factor: u32) -> u16 {
    (v as u32).wrapping_mul(alpha_factor).wrapping_add(0x8000).wrapping_shr(16) as u16
}

#[inline]
fn rd16(buf: &[u8], at: usize) -> u16 {
    u16::from_ne_bytes([buf[at], buf[at + 1]])
}

#[inline]
fn wr16(buf: &mut [u8], at: usize, v: u16) {
    buf[at..at + 2].copy_from_slice(&v.to_ne_bytes());
}

#[inline]
fn alpha_fixed(v: u16) -> u32 {
    to_fixed_domain(v as i32) as u32
}

/// C: `PackChunkyBytes`. Generic chunky 16 -> 8 bit packer.
pub fn pack_chunky_bytes(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    let n_chan = f.nchan as usize;
    let extra = f.extra as usize;
    let extra_first = f.extra_first();
    let mut out = pos;
    let mut v: u16 = 0;
    let mut alpha_factor: u32 = 0;

    if extra_first {
        if f.premul && extra != 0 {
            alpha_factor = alpha_fixed(from_8_to_16(buf[out]) as u16);
        }
        out += extra;
    } else if f.premul && extra != 0 {
        alpha_factor = alpha_fixed(from_8_to_16(buf[out + n_chan]) as u16);
    }

    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        v = w_out[index];
        if f.flavor {
            v = reverse_flavor_16(v);
        }
        if f.premul {
            v = premul(v, alpha_factor);
        }
        buf[out] = from_16_to_8(v);
        out += 1;
    }

    if !extra_first {
        out += extra;
    }

    if extra == 0 && f.swap_first && n_chan > 0 {
        buf.copy_within(pos..pos + n_chan - 1, pos + 1);
        buf[pos] = from_16_to_8(v);
    }
    out
}

/// C: `PackChunkyWords`. Generic chunky 16 -> 16 bit packer.
pub fn pack_chunky_words(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    let n_chan = f.nchan as usize;
    let extra = f.extra as usize;
    let extra_first = f.extra_first();
    let mut out = pos;
    let mut v: u16 = 0;
    let mut alpha_factor: u32 = 0;

    if extra_first {
        if f.premul && extra != 0 {
            alpha_factor = alpha_fixed(rd16(buf, out));
        }
        out += extra * 2;
    } else if f.premul && extra != 0 {
        alpha_factor = alpha_fixed(rd16(buf, pos + n_chan * 2));
    }

    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        v = w_out[index];
        if f.endian16 {
            v = change_endian(v);
        }
        if f.flavor {
            v = reverse_flavor_16(v);
        }
        if f.premul {
            v = premul(v, alpha_factor);
        }
        wr16(buf, out, v);
        out += 2;
    }

    if !extra_first {
        out += extra * 2;
    }

    if extra == 0 && f.swap_first && n_chan > 0 {
        buf.copy_within(pos..pos + (n_chan - 1) * 2, pos + 2);
        wr16(buf, pos, v);
    }
    out
}

/// C: `PackPlanarBytes`. Generic planar 16 -> 8 bit packer; returns `pos + 1`.
pub fn pack_planar_bytes(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    let n_chan = f.nchan as usize;
    let extra = f.extra as usize;
    let stride = stride as usize;
    let mut out = pos;
    let mut alpha_factor: u32 = 0;

    if f.extra_first() {
        if f.premul && extra != 0 {
            alpha_factor = alpha_fixed(from_8_to_16(buf[out]) as u16);
        }
        out += extra * stride;
    } else if f.premul && extra != 0 {
        alpha_factor = alpha_fixed(from_8_to_16(buf[pos + n_chan * stride]) as u16);
    }

    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        let mut v = w_out[index];
        if f.flavor {
            v = reverse_flavor_16(v);
        }
        if f.premul {
            v = premul(v, alpha_factor);
        }
        buf[out] = from_16_to_8(v);
        out += stride;
    }
    pos + 1
}

/// C: `PackPlanarWords`. Generic planar 16 -> 16 bit packer; returns `pos + 2`.
pub fn pack_planar_words(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    let n_chan = f.nchan as usize;
    let extra = f.extra as usize;
    let stride = stride as usize;
    let mut out = pos;
    let mut alpha_factor: u32 = 0;

    if f.extra_first() {
        if f.premul && extra != 0 {
            alpha_factor = alpha_fixed(rd16(buf, out));
        }
        out += extra * stride;
    } else if f.premul && extra != 0 {
        // C reads the alpha word without byte swapping, even when SwapEndian is set.
        alpha_factor = alpha_fixed(rd16(buf, pos + n_chan * stride));
    }

    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        let mut v = w_out[index];
        if f.endian16 {
            v = change_endian(v);
        }
        if f.flavor {
            v = reverse_flavor_16(v);
        }
        if f.premul {
            v = premul(v, alpha_factor);
        }
        wr16(buf, out, v);
        out += stride;
    }
    pos + 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::format::*;

    fn info(ctx: &Context, fmt: PixelFormat) -> TransformInfo<'_> {
        TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx, flags: 0 }
    }

    #[test]
    fn chunky_bytes_rgb() {
        let ctx = Context::new();
        let mut w = [0u16; MAX_CHANNELS];
        w[0] = 0xffff;
        w[1] = 0x8080;
        w[2] = 0;
        let mut b = [0u8; 4];
        let r = pack_chunky_bytes(&info(&ctx, TYPE_RGB_8), &w, &mut b, 0, 0);
        assert_eq!(r, 3);
        assert_eq!(b, [0xff, 0x80, 0, 0]);
    }

    #[test]
    fn chunky_words_bgr_swap() {
        let ctx = Context::new();
        let mut w = [0u16; MAX_CHANNELS];
        w[0] = 1;
        w[1] = 2;
        w[2] = 3;
        let mut b = [0u8; 6];
        let r = pack_chunky_words(&info(&ctx, TYPE_BGR_16), &w, &mut b, 0, 0);
        assert_eq!(r, 6);
        assert_eq!([rd16(&b, 0), rd16(&b, 2), rd16(&b, 4)], [3, 2, 1]);
    }

    #[test]
    fn planar_bytes_rgb() {
        let ctx = Context::new();
        let mut w = [0u16; MAX_CHANNELS];
        w[0] = 0xffff;
        w[2] = 0xffff;
        let mut b = [0u8; 6];
        let r = pack_planar_bytes(&info(&ctx, TYPE_RGB_8_PLANAR), &w, &mut b, 0, 2);
        assert_eq!(r, 1);
        assert_eq!(b, [0xff, 0, 0, 0, 0xff, 0]);
    }
}
