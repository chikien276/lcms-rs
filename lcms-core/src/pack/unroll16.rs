//! Fixed-layout 8-bit and 16-bit unrollers of `cmspack.c` (unit `unroll16-fixed`).
//!
//! Each function reads one pixel of a fixed channel order at byte offset `pos` of `buf`, writes the 16-bit
//! working values `w[0..n]`, and returns the byte offset of the next pixel. `stride` is ignored, as in C
//! (these formats are never planar). Only the channels the C function writes are touched, so the other
//! entries of `w` keep their previous values.
//!
//! Bytes are read with `FROM_8_TO_16` (`crate::fixed::from_8_to_16`) and 16-bit words are read in native
//! byte order, like the C casts `*(cmsUInt16Number*) accum`. Reads past the end of `buf` give 0 instead of
//! reading out of bounds (DIVERGENCE(unroll16-fixed)); for in-range input this matches C exactly.
//!
//! The reversed and Lab V2 variants reuse the helpers of `pack::helpers` (unit `pack-helpers`).

use crate::fixed::from_8_to_16;
use crate::format::TransformInfo;
use crate::types::MAX_CHANNELS;

use super::helpers::{fom_lab_v2_to_lab_v4, reverse_flavor_16, reverse_flavor_8};

/// Byte at `pos + k`, or 0 past the end of `buf` (DIVERGENCE(unroll16-fixed)).
#[inline]
fn byte(buf: &[u8], pos: usize, k: usize) -> u8 {
    buf.get(pos.saturating_add(k)).copied().unwrap_or(0)
}

/// C: `FROM_8_TO_16(*accum)` at byte `pos + k`.
#[inline]
fn ch8(buf: &[u8], pos: usize, k: usize) -> u16 {
    from_8_to_16(byte(buf, pos, k))
}

/// C: `FROM_8_TO_16(REVERSE_FLAVOR_8(*accum))` at byte `pos + k`.
#[inline]
fn rch8(buf: &[u8], pos: usize, k: usize) -> u16 {
    from_8_to_16(reverse_flavor_8(byte(buf, pos, k)))
}

/// C: `*(cmsUInt16Number*) accum` at byte `pos + k` (native byte order).
#[inline]
fn word(buf: &[u8], pos: usize, k: usize) -> u16 {
    u16::from_ne_bytes([byte(buf, pos, k), byte(buf, pos, k.saturating_add(1))])
}

/// Position after `n` bytes.
#[inline]
fn adv(pos: usize, n: usize) -> usize {
    pos.saturating_add(n)
}

// ---------------------------------------------------------------------------------------------------------
// 8-bit fixed orders
// ---------------------------------------------------------------------------------------------------------

/// C: `Unroll4Bytes` (src/cmspack.c): CMYK, 8-bit.
pub fn unroll4_bytes(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = ch8(buf, pos, 0);
    w[1] = ch8(buf, pos, 1);
    w[2] = ch8(buf, pos, 2);
    w[3] = ch8(buf, pos, 3);
    adv(pos, 4)
}

/// C: `Unroll4BytesReverse` (src/cmspack.c): CMYK, 8-bit, flavor reversed.
pub fn unroll4_bytes_reverse(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = rch8(buf, pos, 0);
    w[1] = rch8(buf, pos, 1);
    w[2] = rch8(buf, pos, 2);
    w[3] = rch8(buf, pos, 3);
    adv(pos, 4)
}

/// C: `Unroll4BytesSwapFirst` (src/cmspack.c): KCMY, 8-bit.
pub fn unroll4_bytes_swap_first(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[3] = ch8(buf, pos, 0);
    w[0] = ch8(buf, pos, 1);
    w[1] = ch8(buf, pos, 2);
    w[2] = ch8(buf, pos, 3);
    adv(pos, 4)
}

/// C: `Unroll4BytesSwap` (src/cmspack.c): KYMC, 8-bit.
pub fn unroll4_bytes_swap(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[3] = ch8(buf, pos, 0);
    w[2] = ch8(buf, pos, 1);
    w[1] = ch8(buf, pos, 2);
    w[0] = ch8(buf, pos, 3);
    adv(pos, 4)
}

/// C: `Unroll4BytesSwapSwapFirst` (src/cmspack.c): KYMC with the first channel last, 8-bit.
pub fn unroll4_bytes_swap_swap_first(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[2] = ch8(buf, pos, 0);
    w[1] = ch8(buf, pos, 1);
    w[0] = ch8(buf, pos, 2);
    w[3] = ch8(buf, pos, 3);
    adv(pos, 4)
}

/// C: `Unroll3Bytes` (src/cmspack.c): RGB, 8-bit.
pub fn unroll3_bytes(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = ch8(buf, pos, 0);
    w[1] = ch8(buf, pos, 1);
    w[2] = ch8(buf, pos, 2);
    adv(pos, 3)
}

/// C: `Unroll3BytesSkip1Swap` (src/cmspack.c): ABGR-style, 8-bit, leading byte skipped, BGR order.
pub fn unroll3_bytes_skip1_swap(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[2] = ch8(buf, pos, 1);
    w[1] = ch8(buf, pos, 2);
    w[0] = ch8(buf, pos, 3);
    adv(pos, 4)
}

/// C: `Unroll3BytesSkip1SwapSwapFirst` (src/cmspack.c): BGRA order, 8-bit, trailing byte skipped.
pub fn unroll3_bytes_skip1_swap_swap_first(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[2] = ch8(buf, pos, 0);
    w[1] = ch8(buf, pos, 1);
    w[0] = ch8(buf, pos, 2);
    adv(pos, 4)
}

/// C: `Unroll3BytesSkip1SwapFirst` (src/cmspack.c): ARGB order, 8-bit, leading byte skipped.
pub fn unroll3_bytes_skip1_swap_first(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = ch8(buf, pos, 1);
    w[1] = ch8(buf, pos, 2);
    w[2] = ch8(buf, pos, 3);
    adv(pos, 4)
}

/// C: `Unroll3BytesSwap` (src/cmspack.c): BGR, 8-bit.
pub fn unroll3_bytes_swap(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[2] = ch8(buf, pos, 0);
    w[1] = ch8(buf, pos, 1);
    w[0] = ch8(buf, pos, 2);
    adv(pos, 3)
}

/// C: `UnrollLabV2_8` (src/cmspack.c): Lab V2, 8-bit, converted to V4 words.
pub fn unroll_lab_v2_8(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = fom_lab_v2_to_lab_v4(ch8(buf, pos, 0));
    w[1] = fom_lab_v2_to_lab_v4(ch8(buf, pos, 1));
    w[2] = fom_lab_v2_to_lab_v4(ch8(buf, pos, 2));
    adv(pos, 3)
}

/// C: `UnrollALabV2_8` (src/cmspack.c): alpha-first Lab V2, 8-bit, converted to V4 words.
pub fn unroll_alab_v2_8(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = fom_lab_v2_to_lab_v4(ch8(buf, pos, 1));
    w[1] = fom_lab_v2_to_lab_v4(ch8(buf, pos, 2));
    w[2] = fom_lab_v2_to_lab_v4(ch8(buf, pos, 3));
    adv(pos, 4)
}

/// C: `UnrollLabV2_16` (src/cmspack.c): Lab V2, 16-bit words, converted to V4 words.
pub fn unroll_lab_v2_16(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = fom_lab_v2_to_lab_v4(word(buf, pos, 0));
    w[1] = fom_lab_v2_to_lab_v4(word(buf, pos, 2));
    w[2] = fom_lab_v2_to_lab_v4(word(buf, pos, 4));
    adv(pos, 6)
}

/// C: `Unroll2Bytes` (src/cmspack.c): duplex, 8-bit.
pub fn unroll2_bytes(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = ch8(buf, pos, 0);
    w[1] = ch8(buf, pos, 1);
    adv(pos, 2)
}

/// C: `Unroll1Byte` (src/cmspack.c): gray, 8-bit, replicated to three channels.
pub fn unroll1_byte(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = ch8(buf, pos, 0);
    w[1] = w[0];
    w[2] = w[0];
    adv(pos, 1)
}

/// C: `Unroll1ByteSkip1` (src/cmspack.c): gray, 8-bit, one byte skipped after the value.
pub fn unroll1_byte_skip1(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = ch8(buf, pos, 0);
    w[1] = w[0];
    w[2] = w[0];
    adv(pos, 2)
}

/// C: `Unroll1ByteSkip2` (src/cmspack.c): gray, 8-bit, two bytes skipped after the value.
pub fn unroll1_byte_skip2(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = ch8(buf, pos, 0);
    w[1] = w[0];
    w[2] = w[0];
    adv(pos, 3)
}

/// C: `Unroll1ByteReversed` (src/cmspack.c): gray, 8-bit, reversed through the 16-bit flavor helper.
pub fn unroll1_byte_reversed(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = reverse_flavor_16(ch8(buf, pos, 0));
    w[1] = w[0];
    w[2] = w[0];
    adv(pos, 1)
}

// ---------------------------------------------------------------------------------------------------------
// 16-bit fixed orders (native-endian words)
// ---------------------------------------------------------------------------------------------------------

/// C: `Unroll4Words` (src/cmspack.c): CMYK, 16-bit.
pub fn unroll4_words(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = word(buf, pos, 0);
    w[1] = word(buf, pos, 2);
    w[2] = word(buf, pos, 4);
    w[3] = word(buf, pos, 6);
    adv(pos, 8)
}

/// C: `Unroll4WordsReverse` (src/cmspack.c): CMYK, 16-bit, flavor reversed.
pub fn unroll4_words_reverse(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = reverse_flavor_16(word(buf, pos, 0));
    w[1] = reverse_flavor_16(word(buf, pos, 2));
    w[2] = reverse_flavor_16(word(buf, pos, 4));
    w[3] = reverse_flavor_16(word(buf, pos, 6));
    adv(pos, 8)
}

/// C: `Unroll4WordsSwapFirst` (src/cmspack.c): KCMY, 16-bit.
pub fn unroll4_words_swap_first(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[3] = word(buf, pos, 0);
    w[0] = word(buf, pos, 2);
    w[1] = word(buf, pos, 4);
    w[2] = word(buf, pos, 6);
    adv(pos, 8)
}

/// C: `Unroll4WordsSwap` (src/cmspack.c): KYMC, 16-bit.
pub fn unroll4_words_swap(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[3] = word(buf, pos, 0);
    w[2] = word(buf, pos, 2);
    w[1] = word(buf, pos, 4);
    w[0] = word(buf, pos, 6);
    adv(pos, 8)
}

/// C: `Unroll4WordsSwapSwapFirst` (src/cmspack.c): KYMC with the first channel last, 16-bit.
pub fn unroll4_words_swap_swap_first(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[2] = word(buf, pos, 0);
    w[1] = word(buf, pos, 2);
    w[0] = word(buf, pos, 4);
    w[3] = word(buf, pos, 6);
    adv(pos, 8)
}

/// C: `Unroll3Words` (src/cmspack.c): RGB, 16-bit.
pub fn unroll3_words(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = word(buf, pos, 0);
    w[1] = word(buf, pos, 2);
    w[2] = word(buf, pos, 4);
    adv(pos, 6)
}

/// C: `Unroll3WordsSwap` (src/cmspack.c): BGR, 16-bit.
pub fn unroll3_words_swap(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[2] = word(buf, pos, 0);
    w[1] = word(buf, pos, 2);
    w[0] = word(buf, pos, 4);
    adv(pos, 6)
}

/// C: `Unroll3WordsSkip1Swap` (src/cmspack.c): ABGR-style, 16-bit, leading word skipped, BGR order.
pub fn unroll3_words_skip1_swap(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[2] = word(buf, pos, 2);
    w[1] = word(buf, pos, 4);
    w[0] = word(buf, pos, 6);
    adv(pos, 8)
}

/// C: `Unroll3WordsSkip1SwapFirst` (src/cmspack.c): ARGB order, 16-bit, leading word skipped.
pub fn unroll3_words_skip1_swap_first(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = word(buf, pos, 2);
    w[1] = word(buf, pos, 4);
    w[2] = word(buf, pos, 6);
    adv(pos, 8)
}

/// C: `Unroll1Word` (src/cmspack.c): gray, 16-bit, replicated to three channels.
pub fn unroll1_word(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = word(buf, pos, 0);
    w[1] = w[0];
    w[2] = w[0];
    adv(pos, 2)
}

/// C: `Unroll1WordReversed` (src/cmspack.c): gray, 16-bit, flavor reversed, replicated.
pub fn unroll1_word_reversed(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = reverse_flavor_16(word(buf, pos, 0));
    w[1] = w[0];
    w[2] = w[0];
    adv(pos, 2)
}

/// C: `Unroll1WordSkip3` (src/cmspack.c): gray, 16-bit, three words skipped after the value (8-byte pixel).
pub fn unroll1_word_skip3(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = word(buf, pos, 0);
    w[1] = w[0];
    w[2] = w[0];
    adv(pos, 8)
}

/// C: `Unroll2Words` (src/cmspack.c): duplex, 16-bit.
pub fn unroll2_words(
    _info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    pos: usize,
    _stride: u32,
) -> usize {
    w[0] = word(buf, pos, 0);
    w[1] = word(buf, pos, 2);
    adv(pos, 4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::format::PixelFormat;

    fn info(ctx: &Context) -> TransformInfo<'_> {
        TransformInfo { in_fmt: PixelFormat(0), out_fmt: PixelFormat(0), ctx, flags: 0 }
    }

    fn run(
        f: fn(&TransformInfo, &mut [u16; MAX_CHANNELS], &[u8], usize, u32) -> usize,
        buf: &[u8],
        pos: usize,
    ) -> ([u16; MAX_CHANNELS], usize) {
        let ctx = Context::new();
        let mut w = [0xAAAAu16; MAX_CHANNELS];
        let p = f(&info(&ctx), &mut w, buf, pos, 0);
        (w, p)
    }

    #[test]
    fn four_bytes_expand_and_orders() {
        let buf = [0x12u8, 0x34, 0x56, 0x78];
        let (w, p) = run(unroll4_bytes, &buf, 0);
        assert_eq!(&w[..4], &[0x1212, 0x3434, 0x5656, 0x7878]);
        assert_eq!(w[4], 0xAAAA, "channels past the pixel are untouched");
        assert_eq!(p, 4);

        let (w, _) = run(unroll4_bytes_reverse, &buf, 0);
        assert_eq!(&w[..4], &[0xEDED, 0xCBCB, 0xA9A9, 0x8787]);

        let (w, _) = run(unroll4_bytes_swap_first, &buf, 0);
        assert_eq!(&w[..4], &[0x3434, 0x5656, 0x7878, 0x1212]);

        let (w, _) = run(unroll4_bytes_swap, &buf, 0);
        assert_eq!(&w[..4], &[0x7878, 0x5656, 0x3434, 0x1212]);

        let (w, _) = run(unroll4_bytes_swap_swap_first, &buf, 0);
        assert_eq!(&w[..4], &[0x5656, 0x3434, 0x1212, 0x7878]);
    }

    #[test]
    fn three_bytes_and_skips() {
        let buf = [0x10u8, 0x20, 0x30, 0x40];
        let (w, p) = run(unroll3_bytes, &buf, 0);
        assert_eq!(&w[..3], &[0x1010, 0x2020, 0x3030]);
        assert_eq!(p, 3);

        let (w, p) = run(unroll3_bytes_skip1_swap, &buf, 0);
        assert_eq!(&w[..3], &[0x4040, 0x3030, 0x2020]);
        assert_eq!(p, 4);

        let (w, p) = run(unroll3_bytes_skip1_swap_first, &buf, 0);
        assert_eq!(&w[..3], &[0x2020, 0x3030, 0x4040]);
        assert_eq!(p, 4);

        let (w, _) = run(unroll3_bytes_skip1_swap_swap_first, &buf, 0);
        assert_eq!(&w[..3], &[0x3030, 0x2020, 0x1010]);

        let (w, p) = run(unroll3_bytes_swap, &buf, 0);
        assert_eq!(&w[..3], &[0x3030, 0x2020, 0x1010]);
        assert_eq!(p, 3);
    }

    #[test]
    fn position_is_respected() {
        let buf = [0xFFu8, 0xFF, 0x01, 0x02, 0x03];
        let (w, p) = run(unroll3_bytes, &buf, 2);
        assert_eq!(&w[..3], &[0x0101, 0x0202, 0x0303]);
        assert_eq!(p, 5);
    }

    #[test]
    fn lab_v2_words_go_to_v4() {
        // V2 white 0xff/0xff/0xff -> V4 0xffff for L, and a/b 0x80 -> 0x8080 (see fom_lab_v2_to_lab_v4).
        let buf = [0xFFu8, 0x80, 0x80];
        let (w, p) = run(unroll_lab_v2_8, &buf, 0);
        assert_eq!(&w[..3], &[0xFFFF, 0x8080, 0x8080]);
        assert_eq!(p, 3);

        let buf = [0x00u8, 0xFF, 0x80, 0x00, 0x00];
        let (w, p) = run(unroll_alab_v2_8, &buf, 0);
        assert_eq!(&w[..3], &[0xFFFF, 0x8080, 0x0000]);
        assert_eq!(p, 4);

        let v = [0x00u8, 0xFF, 0x00, 0x80, 0x00, 0x00];
        let (w, p) = run(unroll_lab_v2_16, &v, 0);
        assert_eq!(&w[..3], &[fom_lab_v2_to_lab_v4(0xFF00), fom_lab_v2_to_lab_v4(0x8000), 0]);
        assert_eq!(p, 6);
    }

    #[test]
    fn gray_replicates() {
        let (w, p) = run(unroll1_byte, &[0x40u8], 0);
        assert_eq!(&w[..3], &[0x4040, 0x4040, 0x4040]);
        assert_eq!(p, 1);
        let (w, p) = run(unroll1_byte_skip2, &[0x40u8, 9, 9], 0);
        assert_eq!(&w[..3], &[0x4040; 3]);
        assert_eq!(p, 3);
        let (w, _) = run(unroll1_byte_reversed, &[0x40u8], 0);
        assert_eq!(&w[..3], &[0xBFBF, 0xBFBF, 0xBFBF]);
        let (w, p) = run(unroll1_word_skip3, &[1u8, 2, 3, 4, 5, 6, 7, 8], 0);
        assert_eq!(w[0], u16::from_ne_bytes([1, 2]));
        assert_eq!(p, 8);
    }

    #[test]
    fn words_are_native_endian_and_flavor_reversed() {
        let mut buf = [0u8; 8];
        buf[0..2].copy_from_slice(&0x1234u16.to_ne_bytes());
        buf[2..4].copy_from_slice(&0x0001u16.to_ne_bytes());
        buf[4..6].copy_from_slice(&0xFFFEu16.to_ne_bytes());
        buf[6..8].copy_from_slice(&0x8000u16.to_ne_bytes());
        let (w, p) = run(unroll4_words, &buf, 0);
        assert_eq!(&w[..4], &[0x1234, 0x0001, 0xFFFE, 0x8000]);
        assert_eq!(p, 8);
        let (w, _) = run(unroll4_words_reverse, &buf, 0);
        assert_eq!(&w[..4], &[0xEDCB, 0xFFFE, 0x0001, 0x7FFF]);
        let (w, _) = run(unroll3_words_skip1_swap_first, &buf, 0);
        assert_eq!(&w[..3], &[0x0001, 0xFFFE, 0x8000]);
    }

    #[test]
    fn reads_past_the_end_give_zero() {
        // Short buffers: C would read out of bounds (UB). Rust reads 0 (DIVERGENCE(unroll16-fixed)).
        let (w, p) = run(unroll4_bytes, &[0xAB], 0);
        assert_eq!(&w[..4], &[0xABAB, 0, 0, 0]);
        assert_eq!(p, 4);
        let (w, _) = run(unroll2_words, &[0x01], usize::MAX);
        assert_eq!(&w[..2], &[0, 0]);
    }
}
