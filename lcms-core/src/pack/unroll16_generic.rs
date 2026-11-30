//! Generic 16-bit unrollers of `cmspack.c` (unit `unroll16-generic`).
//!
//! C: `UnrollChunkyBytes`, `UnrollPlanarBytes`, `UnrollAnyWords`, `UnrollAnyWordsPremul`,
//! `UnrollPlanarWords`, `UnrollPlanarWordsPremul`. All have the `Unroll16` signature
//! (`fn(info, w, buf, pos, stride) -> new pos`); `pos` is the byte offset of the pixel in `buf`.
//!
//! Quirks preserved (cmspack-a 4.3): byte unrollers apply flavor reverse BEFORE un-premultiply, word
//! unrollers AFTER; `alpha_factor == 0` leaves values undivided; byte unrollers with `Premul && Extra == 0`
//! keep `alpha_factor = 1`; `UnrollAnyWordsPremul` has no SwapFirst rotation.
//!
//! DIVERGENCE(unroll16-generic): the word premul unrollers read the alpha word even when `Extra == 0`
//! in C (an out-of-pixel read). Here, with `Extra == 0` and alpha not first (no alpha channel exists; the ExtraFirst case reads word 0 as in C) alpha is taken as 0xFFFF
//! (so `alpha_factor = 0x10000`, un-premultiply is the identity); no out-of-bounds read happens.
//! See port/DIVERGENCES.md.

use crate::fixed::{from_8_to_16, to_fixed_domain};
use crate::format::TransformInfo;
use crate::pack::helpers::{change_endian, reverse_flavor_16, FormatInfo};
use crate::types::MAX_CHANNELS;

#[inline]
fn rd16(buf: &[u8], at: usize) -> u16 {
    u16::from_ne_bytes([buf[at], buf[at + 1]])
}

/// Byte-unroller un-premultiply step: `v = (v << 16) / alpha_factor` clamped to 0xffff, when `alpha_factor > 0`.
#[inline]
fn unpremul(v: u32, alpha_factor: u32) -> u32 {
    if alpha_factor > 0 {
        let r = (v << 16) / alpha_factor;
        if r > 0xffff {
            0xffff
        } else {
            r
        }
    } else {
        v
    }
}

/// C: `UnrollChunkyBytes`.
pub fn unroll_chunky_bytes(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n = f.nchan as usize;
    let extra = f.extra as usize;
    let extra_first = f.extra_first();
    let mut p = pos;
    let mut alpha_factor: u32 = 1;

    if extra_first {
        if f.premul && extra != 0 {
            alpha_factor = to_fixed_domain(from_8_to_16(buf[p]) as i32) as u32;
        }
        p += extra;
    } else if f.premul && extra != 0 {
        alpha_factor = to_fixed_domain(from_8_to_16(buf[p + n]) as i32) as u32;
    }

    for i in 0..n {
        let index = if f.do_swap { n - i - 1 } else { i };
        let mut v = from_8_to_16(buf[p]) as u32;
        if f.flavor {
            v = reverse_flavor_16(v as u16) as u32;
        }
        if f.premul {
            v = unpremul(v, alpha_factor);
        }
        w[index] = v as u16;
        p += 1;
    }

    if !extra_first {
        p += extra;
    }

    if extra == 0 && f.swap_first && n > 0 {
        w[..n].rotate_left(1);
    }
    p
}

/// C: `UnrollPlanarBytes`.
pub fn unroll_planar_bytes(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n = f.nchan as usize;
    let extra = f.extra as usize;
    let stride_u = stride as usize;
    let extra_first = f.extra_first();
    let mut p = pos;
    let mut alpha_factor: u32 = 1;

    if extra_first {
        if f.premul && extra != 0 {
            alpha_factor = to_fixed_domain(from_8_to_16(buf[p]) as i32) as u32;
        }
        p += extra * stride_u;
    } else if f.premul && extra != 0 {
        alpha_factor = to_fixed_domain(from_8_to_16(buf[p + n * stride_u]) as i32) as u32;
    }

    for i in 0..n {
        let index = if f.do_swap { n - i - 1 } else { i };
        let mut v = from_8_to_16(buf[p]) as u32;
        if f.flavor {
            v = reverse_flavor_16(v as u16) as u32;
        }
        if f.premul {
            v = unpremul(v, alpha_factor);
        }
        w[index] = v as u16;
        p += stride_u;
    }
    pos + 1
}

/// C: `UnrollAnyWords`.
pub fn unroll_any_words(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n = f.nchan as usize;
    let extra = f.extra as usize;
    let extra_first = f.extra_first();
    let mut p = pos;

    if extra_first {
        p += extra * 2;
    }
    for i in 0..n {
        let index = if f.do_swap { n - i - 1 } else { i };
        let mut v = rd16(buf, p);
        if f.endian16 {
            v = change_endian(v);
        }
        w[index] = if f.flavor { reverse_flavor_16(v) } else { v };
        p += 2;
    }
    if !extra_first {
        p += extra * 2;
    }
    if extra == 0 && f.swap_first && n > 0 {
        w[..n].rotate_left(1);
    }
    p
}

/// C: `UnrollAnyWordsPremul`. See the module note on `Extra == 0` (DIVERGENCE(unroll16-generic)).
pub fn unroll_any_words_premul(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n = f.nchan as usize;
    let extra = f.extra as usize;
    let extra_first = f.extra_first();
    let mut p = pos;

    let alpha: u16 = if extra_first {
        rd16(buf, pos)
    } else if extra == 0 {
        // DIVERGENCE(unroll16-generic): C reads past the pixel here.
        0xffff
    } else {
        rd16(buf, pos + n * 2)
    };
    let alpha_factor = to_fixed_domain(alpha as i32) as u32;

    if extra_first {
        p += extra * 2;
    }
    for i in 0..n {
        let index = if f.do_swap { n - i - 1 } else { i };
        let mut v = rd16(buf, p) as u32;
        if f.endian16 {
            v = change_endian(v as u16) as u32;
        }
        v = unpremul(v, alpha_factor);
        w[index] = if f.flavor { reverse_flavor_16(v as u16) } else { v as u16 };
        p += 2;
    }
    if !extra_first {
        p += extra * 2;
    }
    p
}

/// C: `UnrollPlanarWords`. Note: only `DoSwap` (not `ExtraFirst`) skips the leading extra planes.
pub fn unroll_planar_words(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n = f.nchan as usize;
    let stride_u = stride as usize;
    let mut p = pos;

    if f.do_swap {
        p += f.extra as usize * stride_u;
    }
    for i in 0..n {
        let index = if f.do_swap { n - i - 1 } else { i };
        let mut v = rd16(buf, p);
        if f.endian16 {
            v = change_endian(v);
        }
        w[index] = if f.flavor { reverse_flavor_16(v) } else { v };
        p += stride_u;
    }
    pos + 2
}

/// C: `UnrollPlanarWordsPremul`. Alpha word index is `nChan * Stride / 2` (u32 arithmetic) in u16 units.
/// See the module note on `Extra == 0` (DIVERGENCE(unroll16-generic)).
pub fn unroll_planar_words_premul(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n = f.nchan as usize;
    let extra = f.extra as usize;
    let stride_u = stride as usize;
    let extra_first = f.extra_first();
    let mut p = pos;

    let alpha: u16 = if extra_first {
        rd16(buf, pos)
    } else if extra == 0 {
        // DIVERGENCE(unroll16-generic): C reads past the pixel here.
        0xffff
    } else {
        let idx = (f.nchan.wrapping_mul(stride) / 2) as usize;
        rd16(buf, pos + idx * 2)
    };
    let alpha_factor = to_fixed_domain(alpha as i32) as u32;

    if extra_first {
        p += extra * stride_u;
    }
    for i in 0..n {
        let index = if f.do_swap { n - i - 1 } else { i };
        let mut v = rd16(buf, p) as u32;
        if f.endian16 {
            v = change_endian(v as u16) as u32;
        }
        v = unpremul(v, alpha_factor);
        w[index] = if f.flavor { reverse_flavor_16(v as u16) } else { v as u16 };
        p += stride_u;
    }
    pos + 2
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::format::*;

    fn run(f: Unroll16, fmt: PixelFormat, buf: &[u8], stride: u32) -> ([u16; MAX_CHANNELS], usize) {
        let ctx = Context::new();
        let info = TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx: &ctx, flags: 0 };
        let mut w = [0u16; MAX_CHANNELS];
        let r = f(&info, &mut w, buf, 0, stride);
        (w, r)
    }

    #[test]
    fn chunky_bytes_rgb_swap() {
        let (w, r) = run(unroll_chunky_bytes, TYPE_BGR_8, &[1, 2, 3], 0);
        assert_eq!(&w[..3], &[0x0303, 0x0202, 0x0101]);
        assert_eq!(r, 3);
    }

    #[test]
    fn planar_bytes_basic() {
        let (w, r) = run(unroll_planar_bytes, TYPE_RGB_8_PLANAR, &[10, 0, 0, 0, 20, 0, 0, 0, 30], 4);
        assert_eq!(&w[..3], &[0x0a0a, 0x1414, 0x1e1e]);
        assert_eq!(r, 1);
    }

    #[test]
    fn any_words_endian_and_advance() {
        let (w, r) = run(unroll_any_words, TYPE_RGB_16_SE, &[0x12, 0x34, 0, 1, 0xff, 0], 0);
        assert_eq!(
            &w[..3],
            &[
                u16::from_ne_bytes([0x12, 0x34]).swap_bytes(),
                u16::from_ne_bytes([0, 1]).swap_bytes(),
                u16::from_ne_bytes([0xff, 0]).swap_bytes()
            ]
        );
        assert_eq!(r, 6);
    }

    #[test]
    fn words_premul_no_extra_is_identity() {
        let fmt = PixelFormat(TYPE_RGB_16.0 | premul_sh(1));
        let mut b = [0u8; 6];
        b[..2].copy_from_slice(&1234u16.to_ne_bytes());
        let (w, r) = run(unroll_any_words_premul, fmt, &b, 0);
        assert_eq!(w[0], 1234);
        assert_eq!(r, 6);
    }
}
