//! Fixed-layout 16-bit working values -> 8/16-bit pixel packers of `cmspack.c` for the 4-channel (CMYK),
//! 6-channel (CMYKcm) and Lab V2 layouts (unit `pack16-4ch-6ch-lab`).
//!
//! Ported: `Pack6Bytes`, `Pack6BytesSwap`, `Pack6Words`, `Pack6WordsSwap`, `Pack4Bytes`, `Pack4BytesReverse`,
//! `Pack4BytesSwapFirst`, `Pack4BytesSwap`, `Pack4BytesSwapSwapFirst`, `Pack4Words`, `Pack4WordsReverse`,
//! `Pack4WordsSwap`, `Pack4WordsBigEndian`, `PackLabV2_8`, `PackALabV2_8`, `PackLabV2_16`.
//!
//! All follow the `Pack16` convention of `crate::format`: `(info, w, buf, pos, stride) -> new pos`. `stride` is
//! ignored, as in C (these layouts are never planar). Words are stored in native byte order, like the C casts
//! `*(cmsUInt16Number*) output`.
//!
//! Stores are bounds-checked: a byte past the end of `buf` is dropped instead of written
//! (DIVERGENCE(pack16-4ch-6ch-lab)). For buffers that hold the whole pixel the output is identical to C.

use crate::fixed::from_16_to_8;
use crate::format::TransformInfo;
use crate::pack::helpers::{change_endian, fom_lab_v4_to_lab_v2, reverse_flavor_16, reverse_flavor_8};
use crate::types::MAX_CHANNELS;

/// Stores `bytes` at `pos`, one byte at a time. Bytes past the end of `buf` are dropped
/// C writes past the buffer there, which is undefined behaviour.
// DIVERGENCE(pack16-4ch-6ch-lab): out-of-range bytes are dropped instead of written. See port/DIVERGENCES.md.
#[inline]
fn store(buf: &mut [u8], pos: usize, bytes: &[u8]) {
    for (k, &b) in bytes.iter().enumerate() {
        if let Some(d) = buf.get_mut(pos.saturating_add(k)) {
            *d = b;
        }
    }
}

/// Stores each word in native byte order, back to back from `pos` (C: `*(cmsUInt16Number*) output = w; output += 2`).
#[inline]
fn store_words(buf: &mut [u8], pos: usize, words: &[u16]) {
    for (i, &w) in words.iter().enumerate() {
        store(buf, pos.saturating_add(2 * i), &w.to_ne_bytes());
    }
}

/// C: `Pack6Bytes` (src/cmspack.c): CMYKcm, 8-bit, in channel order.
pub fn pack6_bytes(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [
        from_16_to_8(w[0]),
        from_16_to_8(w[1]),
        from_16_to_8(w[2]),
        from_16_to_8(w[3]),
        from_16_to_8(w[4]),
        from_16_to_8(w[5]),
    ];
    store(buf, pos, &out);
    pos.saturating_add(6)
}

/// C: `Pack6BytesSwap` (src/cmspack.c): KCMYcm, 8-bit, reversed channel order.
pub fn pack6_bytes_swap(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [
        from_16_to_8(w[5]),
        from_16_to_8(w[4]),
        from_16_to_8(w[3]),
        from_16_to_8(w[2]),
        from_16_to_8(w[1]),
        from_16_to_8(w[0]),
    ];
    store(buf, pos, &out);
    pos.saturating_add(6)
}

/// C: `Pack6Words` (src/cmspack.c): CMYKcm, 16-bit words, in channel order.
pub fn pack6_words(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    store_words(buf, pos, &[w[0], w[1], w[2], w[3], w[4], w[5]]);
    pos.saturating_add(12)
}

/// C: `Pack6WordsSwap` (src/cmspack.c): KCMYcm, 16-bit words, reversed channel order.
pub fn pack6_words_swap(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    store_words(buf, pos, &[w[5], w[4], w[3], w[2], w[1], w[0]]);
    pos.saturating_add(12)
}

/// C: `Pack4Bytes` (src/cmspack.c): CMYK, 8-bit, in channel order.
pub fn pack4_bytes(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [from_16_to_8(w[0]), from_16_to_8(w[1]), from_16_to_8(w[2]), from_16_to_8(w[3])];
    store(buf, pos, &out);
    pos.saturating_add(4)
}

/// C: `Pack4BytesReverse` (src/cmspack.c): CMYK, 8-bit, inverted. The reverse is applied in the 8-bit domain,
/// after `FROM_16_TO_8`: `REVERSE_FLAVOR_8(FROM_16_TO_8(w))`. Do not "simplify" it to a 16-bit reverse, because
/// the two round differently.
pub fn pack4_bytes_reverse(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [
        reverse_flavor_8(from_16_to_8(w[0])),
        reverse_flavor_8(from_16_to_8(w[1])),
        reverse_flavor_8(from_16_to_8(w[2])),
        reverse_flavor_8(from_16_to_8(w[3])),
    ];
    store(buf, pos, &out);
    pos.saturating_add(4)
}

/// C: `Pack4BytesSwapFirst` (src/cmspack.c): CMYK with the alpha-like channel first, 8-bit: `[w3, w0, w1, w2]`.
pub fn pack4_bytes_swap_first(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [from_16_to_8(w[3]), from_16_to_8(w[0]), from_16_to_8(w[1]), from_16_to_8(w[2])];
    store(buf, pos, &out);
    pos.saturating_add(4)
}

/// C: `Pack4BytesSwap` (src/cmspack.c): ABGR, 8-bit: `[w3, w2, w1, w0]`.
pub fn pack4_bytes_swap(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [from_16_to_8(w[3]), from_16_to_8(w[2]), from_16_to_8(w[1]), from_16_to_8(w[0])];
    store(buf, pos, &out);
    pos.saturating_add(4)
}

/// C: `Pack4BytesSwapSwapFirst` (src/cmspack.c): 8-bit, `[w2, w1, w0, w3]`.
pub fn pack4_bytes_swap_swap_first(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [from_16_to_8(w[2]), from_16_to_8(w[1]), from_16_to_8(w[0]), from_16_to_8(w[3])];
    store(buf, pos, &out);
    pos.saturating_add(4)
}

/// C: `Pack4Words` (src/cmspack.c): CMYK, 16-bit words, in channel order.
pub fn pack4_words(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    store_words(buf, pos, &[w[0], w[1], w[2], w[3]]);
    pos.saturating_add(8)
}

/// C: `Pack4WordsReverse` (src/cmspack.c): CMYK, 16-bit words, inverted with `REVERSE_FLAVOR_16`.
pub fn pack4_words_reverse(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    store_words(
        buf,
        pos,
        &[reverse_flavor_16(w[0]), reverse_flavor_16(w[1]), reverse_flavor_16(w[2]), reverse_flavor_16(w[3])],
    );
    pos.saturating_add(8)
}

/// C: `Pack4WordsSwap` (src/cmspack.c): ABGR, 16-bit words, `[w3, w2, w1, w0]`.
pub fn pack4_words_swap(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    store_words(buf, pos, &[w[3], w[2], w[1], w[0]]);
    pos.saturating_add(8)
}

/// C: `Pack4WordsBigEndian` (src/cmspack.c): CMYK, 16-bit words, each byte-swapped with `CHANGE_ENDIAN`.
pub fn pack4_words_big_endian(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    store_words(
        buf,
        pos,
        &[change_endian(w[0]), change_endian(w[1]), change_endian(w[2]), change_endian(w[3])],
    );
    pos.saturating_add(8)
}

/// C: `PackLabV2_8` (src/cmspack.c): Lab V2, 8-bit: `FROM_16_TO_8(FomLabV4ToLabV2(w))` per channel.
pub fn pack_lab_v2_8(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [
        from_16_to_8(fom_lab_v4_to_lab_v2(w[0])),
        from_16_to_8(fom_lab_v4_to_lab_v2(w[1])),
        from_16_to_8(fom_lab_v4_to_lab_v2(w[2])),
    ];
    store(buf, pos, &out);
    pos.saturating_add(3)
}

/// C: `PackALabV2_8` (src/cmspack.c): Lab V2 8-bit with one leading byte skipped (alpha first). The skipped
/// byte is left untouched.
pub fn pack_alab_v2_8(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    let out = [
        from_16_to_8(fom_lab_v4_to_lab_v2(w[0])),
        from_16_to_8(fom_lab_v4_to_lab_v2(w[1])),
        from_16_to_8(fom_lab_v4_to_lab_v2(w[2])),
    ];
    store(buf, pos.saturating_add(1), &out);
    pos.saturating_add(4)
}

/// C: `PackLabV2_16` (src/cmspack.c): Lab V2, 16-bit native-endian words `FomLabV4ToLabV2(w)`.
pub fn pack_lab_v2_16(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    store_words(
        buf,
        pos,
        &[fom_lab_v4_to_lab_v2(w[0]), fom_lab_v4_to_lab_v2(w[1]), fom_lab_v4_to_lab_v2(w[2])],
    );
    pos.saturating_add(6)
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
    fn bytes_are_rescaled_and_ordered() {
        let ctx = Context::new();
        let i = info(&ctx);
        // 0x8080 and 0x0101 are exact multiples of 257, so FROM_16_TO_8 returns 0x80 and 0x01.
        let w = [0x8080u16, 0x0101, 0xffff, 0x0000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut buf = [0xeeu8; 8];
        assert_eq!(pack4_bytes(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(&buf[..4], &[0x80, 0x01, 0xff, 0x00]);
        assert_eq!(&buf[4..], &[0xee; 4]);

        assert_eq!(pack4_bytes_reverse(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(&buf[..4], &[0x7f, 0xfe, 0x00, 0xff]);

        assert_eq!(pack4_bytes_swap_first(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(&buf[..4], &[0x00, 0x80, 0x01, 0xff]);

        assert_eq!(pack4_bytes_swap(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(&buf[..4], &[0x00, 0xff, 0x01, 0x80]);

        assert_eq!(pack4_bytes_swap_swap_first(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(&buf[..4], &[0xff, 0x01, 0x80, 0x00]);
    }

    #[test]
    fn six_channel_orders() {
        let ctx = Context::new();
        let i = info(&ctx);
        let w = [0x0101u16, 0x0202, 0x0303, 0x0404, 0x0505, 0x0606, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut buf = [0u8; 6];
        assert_eq!(pack6_bytes(&i, &w, &mut buf, 0, 0), 6);
        assert_eq!(buf, [1, 2, 3, 4, 5, 6]);
        assert_eq!(pack6_bytes_swap(&i, &w, &mut buf, 0, 0), 6);
        assert_eq!(buf, [6, 5, 4, 3, 2, 1]);

        let mut words = [0u8; 12];
        assert_eq!(pack6_words(&i, &w, &mut words, 0, 0), 12);
        assert_eq!(words[0..2], 0x0101u16.to_ne_bytes());
        assert_eq!(words[10..12], 0x0606u16.to_ne_bytes());
        assert_eq!(pack6_words_swap(&i, &w, &mut words, 0, 0), 12);
        assert_eq!(words[0..2], 0x0606u16.to_ne_bytes());
        assert_eq!(words[10..12], 0x0101u16.to_ne_bytes());
    }

    #[test]
    fn word_packers_and_big_endian() {
        let ctx = Context::new();
        let i = info(&ctx);
        let w = [0x1234u16, 0xabcd, 0, 0xffff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut buf = [0u8; 8];
        assert_eq!(pack4_words(&i, &w, &mut buf, 0, 0), 8);
        assert_eq!(buf[0..2], 0x1234u16.to_ne_bytes());
        assert_eq!(pack4_words_reverse(&i, &w, &mut buf, 0, 0), 8);
        assert_eq!(buf[0..2], 0xedcbu16.to_ne_bytes());
        assert_eq!(pack4_words_swap(&i, &w, &mut buf, 0, 0), 8);
        assert_eq!(buf[0..2], 0xffffu16.to_ne_bytes());
        assert_eq!(pack4_words_big_endian(&i, &w, &mut buf, 0, 0), 8);
        assert_eq!(buf[0..2], 0x3412u16.to_ne_bytes());
        assert_eq!(buf[2..4], 0xcdabu16.to_ne_bytes());
    }

    #[test]
    fn lab_v2_packers_skip_and_position() {
        let ctx = Context::new();
        let i = info(&ctx);
        let w = [0xffffu16, 0x8080, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        // V4 white maps to V2 0xff00, which packs to 0xfe as 8-bit.
        let mut buf = [0x55u8; 8];
        assert_eq!(pack_lab_v2_8(&i, &w, &mut buf, 0, 0), 3);
        assert_eq!(buf[0], 0xfe);
        let mut buf = [0x55u8; 8];
        assert_eq!(pack_alab_v2_8(&i, &w, &mut buf, 2, 0), 6);
        assert_eq!(buf[2], 0x55, "leading alpha byte must be left untouched");
        assert_eq!(buf[3], 0xfe);
        let mut buf = [0u8; 8];
        assert_eq!(pack_lab_v2_16(&i, &w, &mut buf, 0, 0), 6);
        assert_eq!(buf[0..2], 0xff00u16.to_ne_bytes());
    }

    #[test]
    fn stores_past_the_end_are_dropped() {
        let ctx = Context::new();
        let i = info(&ctx);
        let w = [0x0101u16; MAX_CHANNELS];
        let mut buf = [0u8; 2];
        // The return value still advances as in C; only the out-of-range bytes are dropped.
        assert_eq!(pack6_words(&i, &w, &mut buf, 0, 0), 12);
        assert_eq!(buf, [0x01, 0x01]);
        let mut buf: [u8; 0] = [];
        assert_eq!(pack4_bytes(&i, &w, &mut buf, usize::MAX, 0), usize::MAX);
    }
}
