//! Alpha sample converters and the 6x6 formatter table. Unit alpha-convert.
//! C: `src/cmsalpha.c` (converters, `FormatterPos`, `_cmsGetFormatterAlpha`, `copy*`).
//!
//! Each converter converts ONE sample. `dst` and `src` are byte slices that start at the sample.
//! A converter reads and writes exactly the width of its formats, in native byte order, as the C
//! code does with its `void*` casts. A slice shorter than the sample width leaves `dst` untouched.
//! C would read or write past the buffer there. See the DIVERGENCE note above the sample helpers.
//!
//! The float, half and double to 8/16-bit quantizers are owned by unit alpha-quantize-extra and are
//! declared in `alpha` (see the STUB there). This file references them from the table.

use crate::alpha::{
    from_dbl_to_16, from_dbl_to_16se, from_dbl_to_8, from_flt_to_16, from_flt_to_16se, from_flt_to_8,
    from_hlf_to_16, from_hlf_to_16se, from_hlf_to_8,
};
use crate::context::Context;
use crate::error::{signal_error, Error, ErrorCode};
use crate::fixed::{from_16_to_8, from_8_to_16};
use crate::format::PixelFormat;
use crate::half::{float_to_half, half_to_float};

/// C: `cmsFormatterAlphaFn` (src/cmsalpha.c). Converts one sample from `src` into `dst`.
pub type FormatterAlphaFn = fn(dst: &mut [u8], src: &[u8]);

// DIVERGENCE(alpha-convert): a slice shorter than the sample width is a no-op. C reads or writes past the
// buffer there (undefined behaviour). Callers always pass full samples, so valid input is unchanged (PLAN 4.2).
// Native-order sample access. C stores host-endian values through `void*` casts; `from_ne_bytes` and
// `to_ne_bytes` keep that semantics without unaligned references.

#[inline]
fn load_u8(s: &[u8]) -> Option<u8> {
    s.first().copied()
}

#[inline]
fn load_u16(s: &[u8]) -> Option<u16> {
    s.first_chunk::<2>().map(|b| u16::from_ne_bytes(*b))
}

#[inline]
fn load_f32(s: &[u8]) -> Option<f32> {
    s.first_chunk::<4>().map(|b| f32::from_ne_bytes(*b))
}

#[inline]
fn load_f64(s: &[u8]) -> Option<f64> {
    s.first_chunk::<8>().map(|b| f64::from_ne_bytes(*b))
}

#[inline]
fn store_u8(d: &mut [u8], v: u8) {
    if let Some(x) = d.first_mut() {
        *x = v;
    }
}

#[inline]
fn store_u16(d: &mut [u8], v: u16) {
    if let Some(b) = d.first_chunk_mut::<2>() {
        *b = v.to_ne_bytes();
    }
}

#[inline]
fn store_f32(d: &mut [u8], v: f32) {
    if let Some(b) = d.first_chunk_mut::<4>() {
        *b = v.to_ne_bytes();
    }
}

#[inline]
fn store_f64(d: &mut [u8], v: f64) {
    if let Some(b) = d.first_chunk_mut::<8>() {
        *b = v.to_ne_bytes();
    }
}

/// C: `memmove(dst, src, N)` for the copy8/copy16/copy32/copy64 converters.
#[inline]
fn copy_n<const N: usize>(dst: &mut [u8], src: &[u8]) {
    if let (Some(d), Some(s)) = (dst.first_chunk_mut::<N>(), src.first_chunk::<N>()) {
        *d = *s;
    }
}

// From 8 bit

/// C: `copy8` (src/cmsalpha.c)
pub fn copy8(dst: &mut [u8], src: &[u8]) {
    copy_n::<1>(dst, src)
}

/// C: `from8to16` (src/cmsalpha.c). `FROM_8_TO_16`, n * 257.
pub fn from8_to_16(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u8(src) {
        store_u16(dst, from_8_to_16(n));
    }
}

/// C: `from8to16SE` (src/cmsalpha.c). `CHANGE_ENDIAN(FROM_8_TO_16(n))`.
pub fn from8_to_16se(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u8(src) {
        store_u16(dst, from_8_to_16(n).swap_bytes());
    }
}

/// C: `from8toFLT` (src/cmsalpha.c). `(float)n / 255.0f`, f32 division.
pub fn from8_to_flt(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u8(src) {
        store_f32(dst, (n as f32) / 255.0f32);
    }
}

/// C: `from8toDBL` (src/cmsalpha.c). `(double)n / 255.0`, f64 division.
pub fn from8_to_dbl(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u8(src) {
        store_f64(dst, (n as f64) / 255.0);
    }
}

/// C: `from8toHLF` (src/cmsalpha.c). f32 `n / 255.0f`, then `_cmsFloat2Half`.
pub fn from8_to_hlf(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u8(src) {
        let f: f32 = (n as f32) / 255.0f32;
        store_u16(dst, float_to_half(f));
    }
}

// From 16 bit

/// C: `from16to8` (src/cmsalpha.c). `FROM_16_TO_8`.
pub fn from16_to_8(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u16(src) {
        store_u8(dst, from_16_to_8(n));
    }
}

/// C: `from16SEto8` (src/cmsalpha.c). `FROM_16_TO_8(CHANGE_ENDIAN(n))`.
pub fn from16se_to_8(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u16(src) {
        store_u8(dst, from_16_to_8(n.swap_bytes()));
    }
}

/// C: `copy16` (src/cmsalpha.c). Used for 16 to 16, 16SE to 16SE and HLF to HLF.
pub fn copy16(dst: &mut [u8], src: &[u8]) {
    copy_n::<2>(dst, src)
}

/// C: `from16to16` (src/cmsalpha.c). `CHANGE_ENDIAN(n)`: converts between 16 and 16SE.
pub fn from16_to_16(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u16(src) {
        store_u16(dst, n.swap_bytes());
    }
}

/// C: `from16toFLT` (src/cmsalpha.c). `n / 65535.0f`, f32 division.
pub fn from16_to_flt(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u16(src) {
        store_f32(dst, (n as f32) / 65535.0f32);
    }
}

/// C: `from16SEtoFLT` (src/cmsalpha.c). `CHANGE_ENDIAN(n) / 65535.0f`.
pub fn from16se_to_flt(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u16(src) {
        store_f32(dst, (n.swap_bytes() as f32) / 65535.0f32);
    }
}

/// C: `from16toDBL` (src/cmsalpha.c). `(double)n / 65535.0`.
pub fn from16_to_dbl(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u16(src) {
        store_f64(dst, (n as f64) / 65535.0);
    }
}

/// C: `from16SEtoDBL` (src/cmsalpha.c). `(double)CHANGE_ENDIAN(n) / 65535.0`.
pub fn from16se_to_dbl(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u16(src) {
        store_f64(dst, (n.swap_bytes() as f64) / 65535.0);
    }
}

/// C: `from16toHLF` (src/cmsalpha.c). f32 `n / 65535.0f`, then `_cmsFloat2Half`.
pub fn from16_to_hlf(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u16(src) {
        let f: f32 = (n as f32) / 65535.0f32;
        store_u16(dst, float_to_half(f));
    }
}

/// C: `from16SEtoHLF` (src/cmsalpha.c). f32 `CHANGE_ENDIAN(n) / 65535.0f`, then `_cmsFloat2Half`.
pub fn from16se_to_hlf(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_u16(src) {
        let f: f32 = (n.swap_bytes() as f32) / 65535.0f32;
        store_u16(dst, float_to_half(f));
    }
}

// From float

/// C: `copy32` (src/cmsalpha.c). Used for FLT to FLT.
pub fn copy32(dst: &mut [u8], src: &[u8]) {
    copy_n::<4>(dst, src)
}

/// C: `fromFLTtoDBL` (src/cmsalpha.c). Exact widening.
pub fn from_flt_to_dbl(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_f32(src) {
        store_f64(dst, n as f64);
    }
}

/// C: `fromFLTtoHLF` (src/cmsalpha.c). `_cmsFloat2Half`.
pub fn from_flt_to_hlf(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_f32(src) {
        store_u16(dst, float_to_half(n));
    }
}

// From half

/// C: `fromHLFtoFLT` (src/cmsalpha.c). `_cmsHalf2Float`.
pub fn from_hlf_to_flt(dst: &mut [u8], src: &[u8]) {
    if let Some(h) = load_u16(src) {
        store_f32(dst, half_to_float(h));
    }
}

/// C: `fromHLFtoDBL` (src/cmsalpha.c). `(double)_cmsHalf2Float(h)`.
pub fn from_hlf_to_dbl(dst: &mut [u8], src: &[u8]) {
    if let Some(h) = load_u16(src) {
        store_f64(dst, half_to_float(h) as f64);
    }
}

// From double

/// C: `copy64` (src/cmsalpha.c). Used for DBL to DBL.
pub fn copy64(dst: &mut [u8], src: &[u8]) {
    copy_n::<8>(dst, src)
}

/// C: `fromDBLtoFLT` (src/cmsalpha.c). `(float)n`, round to nearest.
pub fn from_dbl_to_flt(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_f64(src) {
        store_f32(dst, n as f32);
    }
}

/// C: `fromDBLtoHLF` (src/cmsalpha.c). `(float)n`, then `_cmsFloat2Half`.
pub fn from_dbl_to_hlf(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_f64(src) {
        let f: f32 = n as f32;
        store_u16(dst, float_to_half(f));
    }
}

/// C: `FormatterPos` (src/cmsalpha.c). Row or column of the formatter table for a sample format:
/// 0 = 8 bit, 1 = 16, 2 = 16SE, 3 = half, 4 = float, 5 = double. `None` is C's -1.
/// The half branch is enabled, as in the reference build (`CMS_NO_HALF_SUPPORT` undefined).
pub fn formatter_pos(frm: PixelFormat) -> Option<usize> {
    let b = frm.bytes();
    let float = frm.is_float();
    if b == 0 && float {
        return Some(5); // DBL
    }
    if b == 2 && float {
        return Some(3); // HLF
    }
    if b == 4 && float {
        return Some(4); // FLT
    }
    if b == 2 && !float {
        return Some(if frm.endian16() { 2 } else { 1 }); // 16SE / 16
    }
    if b == 1 && !float {
        return Some(0); // 8
    }
    None
}

/// C: `FormattersAlpha` (src/cmsalpha.c), indexed `[from][to]` by `formatter_pos`.
static FORMATTERS_ALPHA: [[FormatterAlphaFn; 6]; 6] = [
    /* from 8 */ [copy8, from8_to_16, from8_to_16se, from8_to_hlf, from8_to_flt, from8_to_dbl],
    /* from 16 */ [from16_to_8, copy16, from16_to_16, from16_to_hlf, from16_to_flt, from16_to_dbl],
    /* from 16SE */
    [from16se_to_8, from16_to_16, copy16, from16se_to_hlf, from16se_to_flt, from16se_to_dbl],
    /* from HLF */
    [from_hlf_to_8, from_hlf_to_16, from_hlf_to_16se, copy16, from_hlf_to_flt, from_hlf_to_dbl],
    /* from FLT */
    [from_flt_to_8, from_flt_to_16, from_flt_to_16se, from_flt_to_hlf, copy32, from_flt_to_dbl],
    /* from DBL */
    [from_dbl_to_8, from_dbl_to_16, from_dbl_to_16se, from_dbl_to_hlf, from_dbl_to_flt, copy64],
];

/// C: `_cmsGetFormatterAlpha` (src/cmsalpha.c). Returns the converter from `in_fmt` samples to
/// `out_fmt` samples. An unrecognised width signals `UnknownExtension` and returns `Err`.
pub fn get_formatter_alpha(
    ctx: &Context,
    in_fmt: PixelFormat,
    out_fmt: PixelFormat,
) -> Result<FormatterAlphaFn, Error> {
    match (formatter_pos(in_fmt), formatter_pos(out_fmt)) {
        (Some(i), Some(o)) => Ok(FORMATTERS_ALPHA[i][o]),
        _ => Err(signal_error(ctx, ErrorCode::UnknownExtension, "Unrecognized alpha channel width")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{bytes_sh, channels_sh, colorspace_sh, endian16_sh, float_sh, PT_RGB};

    fn fmt(bytes: u32, float: u32, endian16: u32) -> PixelFormat {
        PixelFormat(
            colorspace_sh(PT_RGB)
                | channels_sh(1)
                | bytes_sh(bytes)
                | float_sh(float)
                | endian16_sh(endian16),
        )
    }

    #[test]
    fn formatter_pos_table() {
        assert_eq!(formatter_pos(fmt(1, 0, 0)), Some(0));
        assert_eq!(formatter_pos(fmt(2, 0, 0)), Some(1));
        assert_eq!(formatter_pos(fmt(2, 0, 1)), Some(2));
        assert_eq!(formatter_pos(fmt(2, 1, 0)), Some(3));
        assert_eq!(formatter_pos(fmt(4, 1, 0)), Some(4));
        assert_eq!(formatter_pos(fmt(0, 1, 0)), Some(5));
        // Unrecognised: 3 bytes, 4-byte integer, 1-byte float, 8-byte integer.
        assert_eq!(formatter_pos(fmt(3, 0, 0)), None);
        assert_eq!(formatter_pos(fmt(4, 0, 0)), None);
        assert_eq!(formatter_pos(fmt(1, 1, 0)), None);
        assert_eq!(formatter_pos(fmt(0, 0, 0)), None);
    }

    #[test]
    fn get_formatter_alpha_rejects_unknown_width() {
        let ctx = Context::new();
        assert!(get_formatter_alpha(&ctx, fmt(3, 0, 0), fmt(1, 0, 0)).is_err());
        assert!(get_formatter_alpha(&ctx, fmt(1, 0, 0), fmt(4, 0, 0)).is_err());
        let e = get_formatter_alpha(&ctx, fmt(1, 0, 0), fmt(3, 0, 0)).unwrap_err();
        assert_eq!(e.code, ErrorCode::UnknownExtension);
    }

    #[test]
    fn copy_writes_only_its_width() {
        let mut d = [0xAAu8; 8];
        copy16(&mut d, &[1, 2, 3, 4]);
        assert_eq!(d, [1, 2, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA, 0xAA]);
        let mut d = [0xAAu8; 8];
        copy64(&mut d, &[9; 8]);
        assert_eq!(d, [9; 8]);
    }

    #[test]
    fn short_slices_are_no_ops() {
        let mut d = [0xAAu8; 2];
        from8_to_16(&mut d, &[]);
        assert_eq!(d, [0xAA, 0xAA]);
        let mut d = [0xAAu8; 1];
        from16_to_16(&mut d, &[1, 2]);
        assert_eq!(d, [0xAA]);
        from_dbl_to_flt(&mut d, &[0; 8]);
        assert_eq!(d, [0xAA]);
    }

    #[test]
    fn eight_and_sixteen_bit_known_values() {
        let mut d = [0u8; 8];
        from8_to_16(&mut d, &[0xAB]);
        assert_eq!(&d[..2], &0xABABu16.to_ne_bytes());
        // 16SE stores the opposite byte order of the 16-bit value.
        from8_to_16se(&mut d, &[0x12]);
        assert_eq!(&d[..2], &0x1212u16.swap_bytes().to_ne_bytes());
        from16_to_16(&mut d, &0x1234u16.to_ne_bytes());
        assert_eq!(&d[..2], &0x3412u16.to_ne_bytes());
        from16_to_8(&mut d, &0x8000u16.to_ne_bytes());
        assert_eq!(d[0], 128);
        from16_to_8(&mut d, &0xFFFFu16.to_ne_bytes());
        assert_eq!(d[0], 255);
        from16se_to_8(&mut d, &0x0080u16.to_ne_bytes());
        assert_eq!(d[0], 128);
    }

    #[test]
    fn float_and_double_known_values() {
        let mut d = [0u8; 8];
        from8_to_flt(&mut d, &[255]);
        assert_eq!(f32::from_ne_bytes(d[..4].try_into().unwrap()), 1.0);
        from8_to_dbl(&mut d, &[51]);
        assert_eq!(f64::from_ne_bytes(d), 0.2);
        from16_to_flt(&mut d, &0xFFFFu16.to_ne_bytes());
        assert_eq!(f32::from_ne_bytes(d[..4].try_into().unwrap()), 1.0);
        from_flt_to_dbl(&mut d, &0.5f32.to_ne_bytes());
        assert_eq!(f64::from_ne_bytes(d), 0.5);
        from_dbl_to_flt(&mut d, &0.25f64.to_ne_bytes());
        assert_eq!(f32::from_ne_bytes(d[..4].try_into().unwrap()), 0.25);
    }

    #[test]
    fn half_known_values() {
        let mut d = [0u8; 8];
        from8_to_hlf(&mut d, &[255]);
        assert_eq!(u16::from_ne_bytes([d[0], d[1]]), 0x3C00);
        from_flt_to_hlf(&mut d, &1.0f32.to_ne_bytes());
        assert_eq!(u16::from_ne_bytes([d[0], d[1]]), 0x3C00);
        from_hlf_to_flt(&mut d, &0x3C00u16.to_ne_bytes());
        assert_eq!(f32::from_ne_bytes(d[..4].try_into().unwrap()), 1.0);
        from_hlf_to_dbl(&mut d, &0x3C00u16.to_ne_bytes());
        assert_eq!(f64::from_ne_bytes(d), 1.0);
    }

    #[test]
    fn table_dispatch_is_consistent_with_formats() {
        // 8 to 16 through the table gives FROM_8_TO_16.
        let ctx = Context::new();
        let f = get_formatter_alpha(&ctx, fmt(1, 0, 0), fmt(2, 0, 0)).unwrap();
        let mut d = [0u8; 8];
        f(&mut d, &[0x7F]);
        assert_eq!(u16::from_ne_bytes([d[0], d[1]]), 0x7F7F);
        // Same width to same width is a plain copy.
        let f = get_formatter_alpha(&ctx, fmt(4, 1, 0), fmt(4, 1, 0)).unwrap();
        let mut d = [0u8; 8];
        f(&mut d, &1.5f32.to_ne_bytes());
        assert_eq!(f32::from_ne_bytes(d[..4].try_into().unwrap()), 1.5);
    }
}
