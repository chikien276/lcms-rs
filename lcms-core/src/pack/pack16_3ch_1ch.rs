//! Fixed-layout 3-channel and 1-channel 16-bit working values -> 8/16-bit pixel packers of `cmspack.c`
//! (unit `pack16-3ch-1ch`).
//!
//! Ported: `Pack3Bytes`, `Pack3BytesOptimized`, `Pack3BytesSwap`, `Pack3BytesSwapOptimized`, `Pack3Words`,
//! `Pack3WordsSwap`, `Pack3WordsBigEndian`, `Pack1Byte`, `Pack1ByteReversed`, `Pack1ByteSkip1`,
//! `Pack1ByteSkip1SwapFirst`, `Pack1Word`, `Pack1WordReversed`, `Pack1WordBigEndian`, `Pack1WordSkip1`,
//! `Pack1WordSkip1SwapFirst`.
//!
//! All follow the `Pack16` convention of `crate::format`: `(info, w, buf, pos, stride) -> new pos`. `stride` is
//! ignored, as in C (these layouts are never planar). Words are stored in native byte order, like the C casts
//! `*(cmsUInt16Number*) output`. Skipped padding bytes are never written, so they keep their previous value.
//!
//! Stores are bounds-checked: a byte past the end of `buf` is dropped instead of written
//! (DIVERGENCE(pack16-3ch-1ch)). The returned position still advances by the full pixel size, as in C. For
//! buffers that hold the whole pixel the output is identical to C.

use crate::fixed::from_16_to_8;
use crate::format::TransformInfo;
use crate::types::MAX_CHANNELS;

use super::helpers::{change_endian, reverse_flavor_16};

/// Stores `bytes` at `pos`. The fast path copies the whole run when it fits. Otherwise the bytes are written one
/// at a time and the ones past the end of `buf` are dropped (DIVERGENCE(pack16-3ch-1ch): C writes past the buffer
/// there, which is undefined behaviour).
#[inline]
fn put(buf: &mut [u8], pos: usize, bytes: &[u8]) {
    let end = pos.saturating_add(bytes.len());
    if let Some(dst) = buf.get_mut(pos..end) {
        dst.copy_from_slice(bytes);
        return;
    }
    for (k, &b) in bytes.iter().enumerate() {
        if let Some(d) = buf.get_mut(pos.saturating_add(k)) {
            *d = b;
        }
    }
}

/// C: `(cmsUInt8Number)(wOut[i] & 0xFFU)`: the low byte of a word, without rescaling. Used by the `*Optimized`
/// packers.
#[inline]
fn low_byte(w: u16) -> u8 {
    (w & 0xFF) as u8
}

/// C: `Pack3Bytes` (src/cmspack.c): RGB-like, 8-bit, in channel order: `FROM_16_TO_8` of each channel.
pub fn pack3_bytes(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [from_16_to_8(w[0]), from_16_to_8(w[1]), from_16_to_8(w[2])];
    put(buf, pos, &out);
    pos.saturating_add(3)
}

/// C: `Pack3BytesOptimized` (src/cmspack.c): 8-bit, channel order, `wOut[i] & 0xFF` (no rescale). Its table row
/// carries `OPTIMIZED_SH(1)`, so the stock getter never selects it (see cmspack-b notes 4.9).
pub fn pack3_bytes_optimized(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [low_byte(w[0]), low_byte(w[1]), low_byte(w[2])];
    put(buf, pos, &out);
    pos.saturating_add(3)
}

/// C: `Pack3BytesSwap` (src/cmspack.c): 8-bit, reversed channel order `[w2, w1, w0]`, `FROM_16_TO_8`.
pub fn pack3_bytes_swap(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [from_16_to_8(w[2]), from_16_to_8(w[1]), from_16_to_8(w[0])];
    put(buf, pos, &out);
    pos.saturating_add(3)
}

/// C: `Pack3BytesSwapOptimized` (src/cmspack.c): reversed order `[w2, w1, w0]`, each `& 0xFF`. Dead table row,
/// like `Pack3BytesOptimized`.
pub fn pack3_bytes_swap_optimized(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [low_byte(w[2]), low_byte(w[1]), low_byte(w[0])];
    put(buf, pos, &out);
    pos.saturating_add(3)
}

/// C: `Pack3Words` (src/cmspack.c): three native-endian 16-bit words in channel order.
pub fn pack3_words(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos, &w[0].to_ne_bytes());
    put(buf, pos.saturating_add(2), &w[1].to_ne_bytes());
    put(buf, pos.saturating_add(4), &w[2].to_ne_bytes());
    pos.saturating_add(6)
}

/// C: `Pack3WordsSwap` (src/cmspack.c): three native-endian words in reversed order `[w2, w1, w0]`.
pub fn pack3_words_swap(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos, &w[2].to_ne_bytes());
    put(buf, pos.saturating_add(2), &w[1].to_ne_bytes());
    put(buf, pos.saturating_add(4), &w[0].to_ne_bytes());
    pos.saturating_add(6)
}

/// C: `Pack3WordsBigEndian` (src/cmspack.c): three 16-bit words, each byte-swapped with `CHANGE_ENDIAN`.
pub fn pack3_words_big_endian(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos, &change_endian(w[0]).to_ne_bytes());
    put(buf, pos.saturating_add(2), &change_endian(w[1]).to_ne_bytes());
    put(buf, pos.saturating_add(4), &change_endian(w[2]).to_ne_bytes());
    pos.saturating_add(6)
}

/// C: `Pack1Byte` (src/cmspack.c): one 8-bit channel, `FROM_16_TO_8(wOut[0])`.
pub fn pack1_byte(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos, &[from_16_to_8(w[0])]);
    pos.saturating_add(1)
}

/// C: `Pack1ByteReversed` (src/cmspack.c): `FROM_16_TO_8(REVERSE_FLAVOR_16(wOut[0]))`. The reverse is applied in the
/// 16-bit domain, before the rescale. This differs from `Pack4BytesReverse`, which reverses in the 8-bit domain.
pub fn pack1_byte_reversed(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos, &[from_16_to_8(reverse_flavor_16(w[0]))]);
    pos.saturating_add(1)
}

/// C: `Pack1ByteSkip1` (src/cmspack.c): one 8-bit channel, then one padding byte that is left untouched.
pub fn pack1_byte_skip1(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos, &[from_16_to_8(w[0])]);
    pos.saturating_add(2)
}

/// C: `Pack1ByteSkip1SwapFirst` (src/cmspack.c): one padding byte (left untouched), then one 8-bit channel.
pub fn pack1_byte_skip1_swap_first(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos.saturating_add(1), &[from_16_to_8(w[0])]);
    pos.saturating_add(2)
}

/// C: `Pack1Word` (src/cmspack.c): one native-endian 16-bit channel.
pub fn pack1_word(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos, &w[0].to_ne_bytes());
    pos.saturating_add(2)
}

/// C: `Pack1WordReversed` (src/cmspack.c): one native-endian word, `REVERSE_FLAVOR_16(wOut[0])`.
pub fn pack1_word_reversed(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos, &reverse_flavor_16(w[0]).to_ne_bytes());
    pos.saturating_add(2)
}

/// C: `Pack1WordBigEndian` (src/cmspack.c): one word, `CHANGE_ENDIAN(wOut[0])`.
pub fn pack1_word_big_endian(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos, &change_endian(w[0]).to_ne_bytes());
    pos.saturating_add(2)
}

/// C: `Pack1WordSkip1` (src/cmspack.c): one native-endian word, then a 2-byte gap that is left untouched.
pub fn pack1_word_skip1(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos, &w[0].to_ne_bytes());
    pos.saturating_add(4)
}

/// C: `Pack1WordSkip1SwapFirst` (src/cmspack.c): a 2-byte gap (left untouched), then one native-endian word.
pub fn pack1_word_skip1_swap_first(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    put(buf, pos.saturating_add(2), &w[0].to_ne_bytes());
    pos.saturating_add(4)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use crate::format::PixelFormat;

    fn info(ctx: &Context) -> TransformInfo<'_> {
        TransformInfo { in_fmt: PixelFormat(0), out_fmt: PixelFormat(0), ctx, flags: 0 }
    }

    #[test]
    fn three_byte_packers_rescale_and_order() {
        let ctx = Context::new();
        let i = info(&ctx);
        // 0x8080 -> 0x80, 0x0101 -> 0x01, 0xffff -> 0xff (exact multiples of 257 and the full-scale value).
        let w = [0x8080u16, 0x0101, 0xffff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut buf = [0xeeu8; 5];
        assert_eq!(pack3_bytes(&i, &w, &mut buf, 0, 0), 3);
        assert_eq!(&buf, &[0x80, 0x01, 0xff, 0xee, 0xee]);
        assert_eq!(pack3_bytes_swap(&i, &w, &mut buf, 0, 0), 3);
        assert_eq!(&buf, &[0xff, 0x01, 0x80, 0xee, 0xee]);
    }

    #[test]
    fn three_byte_optimized_takes_low_byte_without_rescale() {
        let ctx = Context::new();
        let i = info(&ctx);
        // 0x1234 has low byte 0x34, while FROM_16_TO_8(0x1234) is 0x12. The Optimized packers must give 0x34.
        let w = [0x1234u16, 0xabcd, 0x00ff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut buf = [0u8; 3];
        assert_eq!(pack3_bytes_optimized(&i, &w, &mut buf, 0, 0), 3);
        assert_eq!(buf, [0x34, 0xcd, 0xff]);
        assert_eq!(pack3_bytes_swap_optimized(&i, &w, &mut buf, 0, 0), 3);
        assert_eq!(buf, [0xff, 0xcd, 0x34]);
    }

    #[test]
    fn three_word_packers_order_and_endianness() {
        let ctx = Context::new();
        let i = info(&ctx);
        let w = [0x1234u16, 0xabcd, 0x0102, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut buf = [0u8; 6];
        assert_eq!(pack3_words(&i, &w, &mut buf, 0, 0), 6);
        assert_eq!(buf[0..2], 0x1234u16.to_ne_bytes());
        assert_eq!(buf[2..4], 0xabcdu16.to_ne_bytes());
        assert_eq!(buf[4..6], 0x0102u16.to_ne_bytes());

        assert_eq!(pack3_words_swap(&i, &w, &mut buf, 0, 0), 6);
        assert_eq!(buf[0..2], 0x0102u16.to_ne_bytes());
        assert_eq!(buf[4..6], 0x1234u16.to_ne_bytes());

        assert_eq!(pack3_words_big_endian(&i, &w, &mut buf, 0, 0), 6);
        assert_eq!(buf[0..2], 0x3412u16.to_ne_bytes());
        assert_eq!(buf[2..4], 0xcdabu16.to_ne_bytes());
        assert_eq!(buf[4..6], 0x0201u16.to_ne_bytes());
    }

    #[test]
    fn one_channel_packers_positions_and_skips() {
        let ctx = Context::new();
        let i = info(&ctx);
        let w = [0x1234u16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

        let mut buf = [0x55u8; 6];
        assert_eq!(pack1_byte(&i, &w, &mut buf, 0, 0), 1);
        assert_eq!(buf[0], 0x12);
        assert_eq!(pack1_byte_reversed(&i, &w, &mut buf, 1, 0), 2);
        // 0xffff - 0x1234 = 0xedcb, FROM_16_TO_8 gives 0xed.
        assert_eq!(buf[1], 0xed);

        let mut buf = [0x55u8; 6];
        assert_eq!(pack1_byte_skip1(&i, &w, &mut buf, 0, 0), 2);
        assert_eq!(buf, [0x12, 0x55, 0x55, 0x55, 0x55, 0x55]);
        let mut buf = [0x55u8; 6];
        assert_eq!(pack1_byte_skip1_swap_first(&i, &w, &mut buf, 2, 0), 4);
        assert_eq!(buf, [0x55, 0x55, 0x55, 0x12, 0x55, 0x55]);
    }

    #[test]
    fn one_channel_word_packers_positions_and_skips() {
        let ctx = Context::new();
        let i = info(&ctx);
        let w = [0x1234u16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

        let mut buf = [0x55u8; 8];
        assert_eq!(pack1_word(&i, &w, &mut buf, 0, 0), 2);
        assert_eq!(buf[0..2], 0x1234u16.to_ne_bytes());
        assert_eq!(pack1_word_reversed(&i, &w, &mut buf, 0, 0), 2);
        assert_eq!(buf[0..2], 0xedcbu16.to_ne_bytes());
        assert_eq!(pack1_word_big_endian(&i, &w, &mut buf, 0, 0), 2);
        assert_eq!(buf[0..2], 0x3412u16.to_ne_bytes());

        let mut buf = [0x55u8; 8];
        assert_eq!(pack1_word_skip1(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(buf[0..2], 0x1234u16.to_ne_bytes());
        assert_eq!(buf[2..8], [0x55; 6]);
        let mut buf = [0x55u8; 8];
        assert_eq!(pack1_word_skip1_swap_first(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(buf[0..2], [0x55; 2]);
        assert_eq!(buf[2..4], 0x1234u16.to_ne_bytes());
        assert_eq!(buf[4..8], [0x55; 4]);
    }

    #[test]
    fn stores_past_the_end_are_dropped_but_position_advances() {
        let ctx = Context::new();
        let i = info(&ctx);
        let w = [0x0101u16; MAX_CHANNELS];
        let mut buf = [0u8; 2];
        assert_eq!(pack3_words(&i, &w, &mut buf, 0, 0), 6);
        assert_eq!(buf, [0x01, 0x01]);
        let mut buf: [u8; 0] = [];
        assert_eq!(pack1_word_skip1(&i, &w, &mut buf, usize::MAX, 0), usize::MAX);
        assert_eq!(pack3_bytes(&i, &w, &mut buf, 0, 0), 3);
    }
}
