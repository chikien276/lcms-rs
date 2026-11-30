//! 3-channel packers with one padding byte (or a 2-byte gap for the word layouts) of `cmspack.c`
//! (unit `pack16-3ch-skip1`).
//!
//! Ported: `Pack3BytesAndSkip1`, `Pack3BytesAndSkip1Optimized`, `Pack3BytesAndSkip1SwapFirst`,
//! `Pack3BytesAndSkip1SwapFirstOptimized`, `Pack3BytesAndSkip1Swap`, `Pack3BytesAndSkip1SwapOptimized`,
//! `Pack3BytesAndSkip1SwapSwapFirst`, `Pack3BytesAndSkip1SwapSwapFirstOptimized`, `Pack3WordsAndSkip1`,
//! `Pack3WordsAndSkip1Swap`, `Pack3WordsAndSkip1SwapFirst`, `Pack3WordsAndSkip1SwapSwapFirst`.
//!
//! All follow the `Pack16` convention of `crate::format`: `(info, w, buf, pos, stride) -> new pos`. `stride` is
//! ignored, as in C. The padding bytes are never written: a skipped byte keeps whatever the caller left in the
//! buffer, as in C (`output++` without a store). Words are stored in native byte order, like the C casts
//! `*(cmsUInt16Number*) output`. The `Optimized` variants take `w & 0xFF` instead of `FROM_16_TO_8`.
//!
//! The twelve C functions differ only in the channel order (`SWAP`) and the padding position (`SKIP_FIRST`), so
//! they share two const-generic helpers. The layouts are listed below, with `s` for the padding:
//!
//! | C function                      | layout (bytes or words)      |
//! |---------------------------------|------------------------------|
//! | `...AndSkip1`                   | `w0 w1 w2 s`                 |
//! | `...AndSkip1SwapFirst`          | `s w0 w1 w2`                 |
//! | `...AndSkip1Swap`               | `s w2 w1 w0`                 |
//! | `...AndSkip1SwapSwapFirst`      | `w2 w1 w0 s`                 |
//!
//! DIVERGENCE(pack16-3ch-skip1): C writes past the end of `buf` when it is shorter than the pixel (UB). Here an
//! out-of-range store is dropped and the returned position still advances as in C. For a buffer that holds the
//! whole pixel the output is identical.

use crate::fixed::from_16_to_8;
use crate::format::TransformInfo;
use crate::types::MAX_CHANNELS;

/// Stores `bytes` at `at`, one byte at a time. Bytes past the end of `buf` are dropped
/// (DIVERGENCE(pack16-3ch-skip1)).
#[inline]
fn store(buf: &mut [u8], at: usize, bytes: &[u8]) {
    for (k, &b) in bytes.iter().enumerate() {
        if let Some(d) = buf.get_mut(at.saturating_add(k)) {
            *d = b;
        }
    }
}

/// Byte conversion of one channel: `FROM_16_TO_8` (C `Pack3BytesAndSkip1`) or `w & 0xFF` (C `...Optimized`).
#[inline]
fn byte_of<const OPT: bool>(w: u16) -> u8 {
    if OPT {
        (w & 0xFF) as u8
    } else {
        from_16_to_8(w)
    }
}

/// Shared body of the twelve byte packers. `OPT` selects `w & 0xFF` over `FROM_16_TO_8`, `SWAP` writes the
/// channels as `w2 w1 w0` instead of `w0 w1 w2`, and `SKIP_FIRST` leaves the leading byte untouched. Without
/// `SKIP_FIRST` the trailing byte is the padding.
#[inline]
fn pack3_bytes_skip1<const OPT: bool, const SWAP: bool, const SKIP_FIRST: bool>(
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
) -> usize {
    let mut out = [byte_of::<OPT>(w[0]), byte_of::<OPT>(w[1]), byte_of::<OPT>(w[2])];
    if SWAP {
        out.reverse();
    }
    let at = if SKIP_FIRST { pos.saturating_add(1) } else { pos };
    store(buf, at, &out);
    pos.saturating_add(4)
}

/// Shared body of the four word packers: three native-endian words with a 2-byte gap, before or after them.
/// `SWAP` writes `w2 w1 w0`, `SKIP_FIRST` puts the gap first.
#[inline]
fn pack3_words_skip1<const SWAP: bool, const SKIP_FIRST: bool>(
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
) -> usize {
    let mut words = [w[0], w[1], w[2]];
    if SWAP {
        words.reverse();
    }
    let base = if SKIP_FIRST { pos.saturating_add(2) } else { pos };
    for (i, &v) in words.iter().enumerate() {
        store(buf, base.saturating_add(2 * i), &v.to_ne_bytes());
    }
    pos.saturating_add(8)
}

/// C: `Pack3BytesAndSkip1` (src/cmspack.c): `FROM_16_TO_8` of channels 0..2, then one padding byte left untouched.
pub fn pack3_bytes_and_skip1(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_bytes_skip1::<false, false, false>(w, buf, pos)
}

/// C: `Pack3BytesAndSkip1Optimized` (src/cmspack.c): as `Pack3BytesAndSkip1`, with `w & 0xFF` per channel.
pub fn pack3_bytes_and_skip1_optimized(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_bytes_skip1::<true, false, false>(w, buf, pos)
}

/// C: `Pack3BytesAndSkip1SwapFirst` (src/cmspack.c): one padding byte first, then `FROM_16_TO_8` of channels 0..2.
pub fn pack3_bytes_and_skip1_swap_first(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_bytes_skip1::<false, false, true>(w, buf, pos)
}

/// C: `Pack3BytesAndSkip1SwapFirstOptimized` (src/cmspack.c): as `Pack3BytesAndSkip1SwapFirst`, with `w & 0xFF`.
pub fn pack3_bytes_and_skip1_swap_first_optimized(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_bytes_skip1::<true, false, true>(w, buf, pos)
}

/// C: `Pack3BytesAndSkip1Swap` (src/cmspack.c): one padding byte first, then channels 2, 1, 0 (`FROM_16_TO_8`).
pub fn pack3_bytes_and_skip1_swap(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_bytes_skip1::<false, true, true>(w, buf, pos)
}

/// C: `Pack3BytesAndSkip1SwapOptimized` (src/cmspack.c): as `Pack3BytesAndSkip1Swap`, with `w & 0xFF`.
pub fn pack3_bytes_and_skip1_swap_optimized(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_bytes_skip1::<true, true, true>(w, buf, pos)
}

/// C: `Pack3BytesAndSkip1SwapSwapFirst` (src/cmspack.c): channels 2, 1, 0 (`FROM_16_TO_8`), then one padding byte.
pub fn pack3_bytes_and_skip1_swap_swap_first(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_bytes_skip1::<false, true, false>(w, buf, pos)
}

/// C: `Pack3BytesAndSkip1SwapSwapFirstOptimized` (src/cmspack.c): as `Pack3BytesAndSkip1SwapSwapFirst`, with `w & 0xFF`.
pub fn pack3_bytes_and_skip1_swap_swap_first_optimized(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_bytes_skip1::<true, true, false>(w, buf, pos)
}

/// C: `Pack3WordsAndSkip1` (src/cmspack.c): 16-bit words `w0 w1 w2`, then a 2-byte gap left untouched.
pub fn pack3_words_and_skip1(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_words_skip1::<false, false>(w, buf, pos)
}

/// C: `Pack3WordsAndSkip1Swap` (src/cmspack.c): a 2-byte gap first, then words `w2 w1 w0`.
pub fn pack3_words_and_skip1_swap(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_words_skip1::<true, true>(w, buf, pos)
}

/// C: `Pack3WordsAndSkip1SwapFirst` (src/cmspack.c): a 2-byte gap first, then words `w0 w1 w2`.
pub fn pack3_words_and_skip1_swap_first(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_words_skip1::<false, true>(w, buf, pos)
}

/// C: `Pack3WordsAndSkip1SwapSwapFirst` (src/cmspack.c): words `w2 w1 w0`, then a 2-byte gap.
pub fn pack3_words_and_skip1_swap_swap_first(
    _info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    pos: usize,
    _stride: u32,
) -> usize {
    pack3_words_skip1::<true, false>(w, buf, pos)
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
    fn bytes_layouts_and_padding_positions() {
        let ctx = Context::new();
        let i = info(&ctx);
        // 0x8080 and 0x0101 are exact multiples of 257, so FROM_16_TO_8 gives 0x80 and 0x01. 0xffff gives 0xff.
        let w = [0x8080u16, 0x0101, 0xffff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

        let mut buf = [0xeeu8; 6];
        assert_eq!(pack3_bytes_and_skip1(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(buf, [0x80, 0x01, 0xff, 0xee, 0xee, 0xee], "padding byte at +3 untouched");

        let mut buf = [0xeeu8; 6];
        assert_eq!(pack3_bytes_and_skip1_swap_first(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(buf, [0xee, 0x80, 0x01, 0xff, 0xee, 0xee], "padding byte at +0 untouched");

        let mut buf = [0xeeu8; 6];
        assert_eq!(pack3_bytes_and_skip1_swap(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(buf, [0xee, 0xff, 0x01, 0x80, 0xee, 0xee]);

        let mut buf = [0xeeu8; 6];
        assert_eq!(pack3_bytes_and_skip1_swap_swap_first(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(buf, [0xff, 0x01, 0x80, 0xee, 0xee, 0xee]);
    }

    #[test]
    fn optimized_bytes_take_the_low_byte() {
        let ctx = Context::new();
        let i = info(&ctx);
        // FROM_16_TO_8(0x8081) == 0x80 and FROM_16_TO_8(0xabcd) == 0xab, while the low bytes are 0x81 and 0xcd.
        // The Optimized variants do not rescale.
        let w = [0x8081u16, 0xffff, 0xabcd, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

        let mut buf = [0u8; 4];
        assert_eq!(pack3_bytes_and_skip1(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(buf[..3], [0x80, 0xff, 0xab]);

        let mut buf = [0u8; 4];
        assert_eq!(pack3_bytes_and_skip1_optimized(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(buf[..3], [0x81, 0xff, 0xcd]);

        let mut buf = [0u8; 4];
        assert_eq!(pack3_bytes_and_skip1_swap_optimized(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(buf, [0, 0xcd, 0xff, 0x81]);

        let mut buf = [0u8; 4];
        assert_eq!(pack3_bytes_and_skip1_swap_first_optimized(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(buf, [0, 0x81, 0xff, 0xcd]);

        let mut buf = [0u8; 4];
        assert_eq!(pack3_bytes_and_skip1_swap_swap_first_optimized(&i, &w, &mut buf, 0, 0), 4);
        assert_eq!(buf, [0xcd, 0xff, 0x81, 0]);
    }

    #[test]
    fn word_layouts_and_gaps() {
        let ctx = Context::new();
        let i = info(&ctx);
        let w = [0x1234u16, 0xabcd, 0x0f0f, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let nat = |v: u16| v.to_ne_bytes();

        let mut buf = [0xeeu8; 10];
        assert_eq!(pack3_words_and_skip1(&i, &w, &mut buf, 0, 0), 8);
        assert_eq!(buf[0..2], nat(0x1234));
        assert_eq!(buf[2..4], nat(0xabcd));
        assert_eq!(buf[4..6], nat(0x0f0f));
        assert_eq!(buf[6..10], [0xee; 4], "2-byte gap untouched");

        let mut buf = [0xeeu8; 10];
        assert_eq!(pack3_words_and_skip1_swap(&i, &w, &mut buf, 0, 0), 8);
        assert_eq!(buf[0..2], [0xee; 2], "gap first untouched");
        assert_eq!(buf[2..4], nat(0x0f0f));
        assert_eq!(buf[4..6], nat(0xabcd));
        assert_eq!(buf[6..8], nat(0x1234));
        assert_eq!(buf[8..10], [0xee; 2]);

        let mut buf = [0xeeu8; 10];
        assert_eq!(pack3_words_and_skip1_swap_first(&i, &w, &mut buf, 0, 0), 8);
        assert_eq!(buf[0..2], [0xee; 2]);
        assert_eq!(buf[2..4], nat(0x1234));
        assert_eq!(buf[4..6], nat(0xabcd));
        assert_eq!(buf[6..8], nat(0x0f0f));

        let mut buf = [0xeeu8; 10];
        assert_eq!(pack3_words_and_skip1_swap_swap_first(&i, &w, &mut buf, 0, 0), 8);
        assert_eq!(buf[0..2], nat(0x0f0f));
        assert_eq!(buf[2..4], nat(0xabcd));
        assert_eq!(buf[4..6], nat(0x1234));
        assert_eq!(buf[6..10], [0xee; 4]);
    }

    #[test]
    fn positions_advance_past_the_end_without_writing() {
        let ctx = Context::new();
        let i = info(&ctx);
        let w = [0x0101u16; MAX_CHANNELS];
        let mut buf = [0u8; 2];
        // The return value advances as in C; only the in-range bytes are written.
        assert_eq!(pack3_words_and_skip1(&i, &w, &mut buf, 0, 0), 8);
        assert_eq!(buf, [0x01, 0x01]);
        let mut buf: [u8; 0] = [];
        assert_eq!(pack3_bytes_and_skip1_swap(&i, &w, &mut buf, usize::MAX, 0), usize::MAX);
    }
}
