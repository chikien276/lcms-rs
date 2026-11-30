//! proptest strategies for pixel formats and pixel data.
//!
//! Formats are composed from the bit layout of `cmsUInt32Number` (lcms2.h `COLORSPACE_SH` etc.), independent of the
//! `TYPE_*` constants, so they work before core-pixel-format lands. `named_formats()` lists common TYPE_* values.
use lcms_core::format::PixelFormat;
use proptest::prelude::*;

pub const fn fmt_bits(
    cs: u32,
    ch: u32,
    bytes: u32,
    extra: u32,
    doswap: u32,
    endian16: u32,
    swapfirst: u32,
    flavor: u32,
    planar: u32,
    float: u32,
) -> u32 {
    (float << 22)
        | (cs << 16)
        | (swapfirst << 14)
        | (flavor << 13)
        | (planar << 12)
        | (endian16 << 11)
        | (doswap << 10)
        | (extra << 7)
        | (ch << 3)
        | bytes
}

/// Common formats as raw words: GRAY_8, GRAY_16, RGB_8, RGB_16, BGR_8, RGBA_8, ARGB_8, RGB_16_PLANAR, CMYK_8, CMYK_16,
/// RGB_FLT, RGB_DBL, XYZ_DBL(?), Lab_DBL.
pub fn named_formats() -> Vec<PixelFormat> {
    use fmt_bits as f;
    [
        f(3, 1, 1, 0, 0, 0, 0, 0, 0, 0),
        f(3, 1, 2, 0, 0, 0, 0, 0, 0, 0),
        f(4, 3, 1, 0, 0, 0, 0, 0, 0, 0),
        f(4, 3, 2, 0, 0, 0, 0, 0, 0, 0),
        f(4, 3, 1, 0, 1, 0, 0, 0, 0, 0),
        f(4, 3, 1, 1, 0, 0, 0, 0, 0, 0),
        f(4, 3, 1, 1, 0, 0, 1, 0, 0, 0),
        f(4, 3, 2, 0, 0, 0, 0, 0, 1, 0),
        f(6, 4, 1, 0, 0, 0, 0, 0, 0, 0),
        f(6, 4, 2, 0, 0, 0, 0, 0, 0, 0),
        f(4, 3, 4, 0, 0, 0, 0, 0, 0, 1),
        f(4, 3, 0, 0, 0, 0, 0, 0, 0, 1),
        f(9, 3, 0, 0, 0, 0, 0, 0, 0, 1),
    ]
    .into_iter()
    .map(PixelFormat)
    .collect()
}

/// Valid formats over colourspaces/channels/bytes/extra/flags. Float formats use bytes 4 or 0 (double); integer use 1 or 2.
pub fn fmt_strategy() -> impl Strategy<Value = PixelFormat> {
    (
        prop::sample::select(vec![
            (3u32, 1u32),
            (4, 3),
            (6, 4),
            (9, 3),
            (10, 3),
            (1, 3),
            (2, 3),
            (5, 4),
            (7, 4),
        ]),
        any::<bool>(),
        0u32..3,
        any::<[bool; 5]>(),
        any::<bool>(),
        any::<bool>(),
    )
        .prop_map(|((cs, ch), float, extra, [doswap, endian16, swapfirst, flavor, planar], wide, _)| {
            let bytes = if float {
                if wide {
                    0
                } else {
                    4
                }
            } else if wide {
                2
            } else {
                1
            };
            let e16 = (bytes == 2 && endian16) as u32;
            PixelFormat(fmt_bits(
                cs,
                ch,
                bytes,
                extra,
                doswap as u32,
                e16,
                swapfirst as u32,
                flavor as u32,
                planar as u32,
                float as u32,
            ))
        })
}

/// Number of bytes per pixel for a (non-planar) format: (channels + extra) * bytes, 0 bytes meaning 8.
pub fn pixel_size(fmt: PixelFormat) -> usize {
    let b = if fmt.bytes() == 0 { 8 } else { fmt.bytes() } as usize;
    (fmt.channels() + fmt.extra()) as usize * b
}

/// `n` pixels of random bytes for `fmt` (n * pixel_size). For float formats this yields arbitrary bit patterns, so
/// callers wanting finite values should use [`float_pixels_strategy`].
pub fn pixels_strategy(fmt: PixelFormat, n: usize) -> impl Strategy<Value = Vec<u8>> {
    prop::collection::vec(any::<u8>(), n * pixel_size(fmt))
}

/// Floats biased toward edge values (0, 1, -0, near grid nodes) then arbitrary finite values in [-1, 2].
pub fn edge_f32() -> impl Strategy<Value = f32> {
    prop_oneof![
        Just(0.0f32),
        Just(-0.0f32),
        Just(1.0f32),
        Just(0.5f32),
        Just(f32::from_bits(1.0f32.to_bits() - 1)),
        Just(f32::from_bits(1.0f32.to_bits() + 1)),
        Just(f32::MIN_POSITIVE / 2.0),
        -1.0f32..2.0f32,
    ]
}

/// Finite float pixels laid out as `n * (channels+extra)` f32 values.
pub fn float_pixels_strategy(fmt: PixelFormat, n: usize) -> impl Strategy<Value = Vec<f32>> {
    prop::collection::vec(edge_f32(), n * (fmt.channels() + fmt.extra()) as usize)
}

/// u16 values biased to edges (0, 1, 0x7FFF, 0x8000, 0xFFFE, 0xFFFF).
pub fn edge_u16() -> impl Strategy<Value = u16> {
    prop_oneof![Just(0u16), Just(1), Just(0x7FFF), Just(0x8000), Just(0xFFFE), Just(0xFFFF), any::<u16>()]
}
