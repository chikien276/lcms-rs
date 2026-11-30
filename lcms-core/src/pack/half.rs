//! Half-float formatters of `cmspack.c` (unit `pack-half`): `UnrollHalfTo16`, `UnrollHalfToFloat`,
//! `PackHalfFrom16`, `PackHalfFromFloat`. Samples are native-endian u16 half bit patterns.
//!
//! Quirks preserved (PLAN 4.2): with `Reverse` the 16-bit paths compute `maximum - v` (not `1 - v`);
//! planar index arithmetic is done in u32 like C; the `Extra == 0 && SwapFirst` rotation is a memmove.
//! Out-of-range buffer accesses panic instead of UB. `nChan == 0` with the rotation is UB in C
//! (DIVERGENCE(pack-half): treated as a no-op).

use crate::fixed::quick_saturate_word;
use crate::format::TransformInfo;
use crate::half::{float_to_half, half_to_float};
use crate::pack::helpers::FormatInfo;
use crate::types::MAX_CHANNELS;

#[inline]
fn rd_h(buf: &[u8], pos: usize, idx: u32) -> u16 {
    let o = pos + (idx as usize) * 2;
    u16::from_ne_bytes([buf[o], buf[o + 1]])
}

#[inline]
fn wr_h(buf: &mut [u8], pos: usize, idx: u32, v: u16) {
    let o = pos + (idx as usize) * 2;
    buf[o..o + 2].copy_from_slice(&v.to_ne_bytes());
}

#[inline]
fn next_pos(f: &FormatInfo, pos: usize) -> usize {
    if f.planar {
        pos + 2
    } else {
        pos + (f.nchan + f.extra) as usize * 2
    }
}

/// C: `UnrollHalfTo16` (src/cmspack.c)
pub fn unroll_half_to16(
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n_chan = f.nchan;
    let maximum: f32 = if f.is_ink() { 655.35f32 } else { 65535.0f32 };
    let stride = stride / f.pixel_size();
    let start = if f.extra_first() { f.extra } else { 0 };

    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        let h = if f.planar {
            rd_h(buf, pos, (i.wrapping_add(start)).wrapping_mul(stride))
        } else {
            rd_h(buf, pos, i + start)
        };
        let mut v: f32 = half_to_float(h);
        if f.flavor {
            v = maximum - v;
        }
        w[index as usize] = quick_saturate_word((v as f64) * (maximum as f64));
    }

    // DIVERGENCE(pack-half): nChan == 0 is a no-op (C memmove of nChan-1 is UB).
    if f.extra == 0 && f.swap_first && n_chan > 0 {
        let n = n_chan as usize;
        let tmp = w[0];
        w.copy_within(1..n, 0);
        w[n - 1] = tmp;
    }
    next_pos(&f, pos)
}

/// C: `UnrollHalfToFloat` (src/cmspack.c)
pub fn unroll_half_to_float(
    info: &TransformInfo,
    w: &mut [f32; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.in_fmt);
    let n_chan = f.nchan;
    let maximum: f32 = if f.is_ink() { 100.0f32 } else { 1.0f32 };
    let stride = stride / f.pixel_size();
    let start = if f.extra_first() { f.extra } else { 0 };

    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        let h = if f.planar {
            rd_h(buf, pos, (i.wrapping_add(start)).wrapping_mul(stride))
        } else {
            rd_h(buf, pos, i + start)
        };
        let mut v: f32 = half_to_float(h);
        v /= maximum;
        w[index as usize] = if f.flavor { 1.0f32 - v } else { v };
    }

    // DIVERGENCE(pack-half): nChan == 0 is a no-op (C memmove of nChan-1 is UB).
    if f.extra == 0 && f.swap_first && n_chan > 0 {
        let n = n_chan as usize;
        let tmp = w[0];
        w.copy_within(1..n, 0);
        w[n - 1] = tmp;
    }
    next_pos(&f, pos)
}

/// Shared tail of both packers: the `Extra == 0 && SwapFirst` memmove plus store of the last value.
#[inline]
fn swap_first_tail(buf: &mut [u8], pos: usize, n_chan: u32, v: f32) {
    // DIVERGENCE(pack-half): nChan == 0 is a no-op (C memmove of nChan-1 is UB).
    if n_chan > 0 {
        let n = n_chan as usize;
        buf.copy_within(pos..pos + (n - 1) * 2, pos + 2);
        wr_h(buf, pos, 0, float_to_half(v));
    }
}

/// C: `PackHalfFrom16` (src/cmspack.c)
pub fn pack_half_from16(
    info: &TransformInfo,
    w_out: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    let n_chan = f.nchan;
    let maximum: f32 = if f.is_ink() { 655.35f32 } else { 65535.0f32 };
    let mut v: f32 = 0.0;
    let stride = stride / f.pixel_size();
    let start = if f.extra_first() { f.extra } else { 0 };

    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        v = (w_out[index as usize] as f32) / maximum;
        if f.flavor {
            v = maximum - v;
        }
        let idx = if f.planar { i.wrapping_add(start).wrapping_mul(stride) } else { i + start };
        wr_h(buf, pos, idx, float_to_half(v));
    }

    if f.extra == 0 && f.swap_first {
        swap_first_tail(buf, pos, n_chan, v);
    }
    next_pos(&f, pos)
}

/// C: `PackHalfFromFloat` (src/cmspack.c)
pub fn pack_half_from_float(
    info: &TransformInfo,
    w_out: &[f32; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    stride: u32,
) -> usize {
    let f = FormatInfo::decode(info.out_fmt);
    let n_chan = f.nchan;
    let maximum: f32 = if f.is_ink() { 100.0f32 } else { 1.0f32 };
    let mut v: f32 = 0.0;
    let stride = stride / f.pixel_size();
    let start = if f.extra_first() { f.extra } else { 0 };

    for i in 0..n_chan {
        let index = if f.do_swap { n_chan - i - 1 } else { i };
        v = w_out[index as usize] * maximum;
        if f.flavor {
            v = maximum - v;
        }
        let idx = if f.planar { i.wrapping_add(start).wrapping_mul(stride) } else { i + start };
        wr_h(buf, pos, idx, float_to_half(v));
    }

    if f.extra == 0 && f.swap_first {
        swap_first_tail(buf, pos, n_chan, v);
    }
    next_pos(&f, pos)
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
    fn rgb_half_roundtrip() {
        let ctx = Context::new();
        let i = info(&ctx, TYPE_RGB_HALF_FLT);
        let mut buf = [0u8; 6];
        for (k, h) in [0x3C00u16, 0x0000, 0x3800].iter().enumerate() {
            buf[k * 2..k * 2 + 2].copy_from_slice(&h.to_ne_bytes());
        }
        let mut w = [0f32; MAX_CHANNELS];
        assert_eq!(unroll_half_to_float(&i, &mut w, &buf, 0, 0), 6);
        assert_eq!(&w[..3], &[1.0, 0.0, 0.5]);
        let mut o = [0u8; 6];
        assert_eq!(pack_half_from_float(&i, &w, &mut o, 0, 0), 6);
        assert_eq!(o, buf);
        let mut w16 = [0u16; MAX_CHANNELS];
        unroll_half_to16(&i, &mut w16, &buf, 0, 0);
        assert_eq!(&w16[..3], &[65535, 0, 32768]);
    }
}
