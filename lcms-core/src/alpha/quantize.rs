//! Float, half and double to 8/16-bit alpha quantizers. Unit alpha-quantize-extra.
//! C: `src/cmsalpha.c` (`_cmsQuickSaturateByte`, `fromFLTto8/16/16SE`, `fromHLFto8/16/16SE`, `fromDBLto8/16/16SE`).
//!
//! Same conventions as `convert`: one sample per call, native byte order, a slice shorter than the sample
//! width is a no-op (see DIVERGENCE(alpha-convert)). The float multiplies are done in f64, as the C
//! promotion rules give (`n * 255.0` with `n` f32 is a double multiply).

use crate::fixed::{quick_floor_word, quick_saturate_word};
use crate::half::half_to_float;

/// C: `_cmsQuickSaturateByte` (src/cmsalpha.c). Floor to byte, taking care of saturation.
#[inline]
pub fn quick_saturate_byte(d: f64) -> u8 {
    let d = d + 0.5;
    if d <= 0.0 {
        return 0;
    }
    if d >= 255.0 {
        return 255;
    }
    quick_floor_word(d) as u8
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

/// C: `fromFLTto8` (src/cmsalpha.c)
pub fn from_flt_to_8(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_f32(src) {
        store_u8(dst, quick_saturate_byte(n as f64 * 255.0));
    }
}

/// C: `fromFLTto16` (src/cmsalpha.c)
pub fn from_flt_to_16(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_f32(src) {
        store_u16(dst, quick_saturate_word(n as f64 * 65535.0));
    }
}

/// C: `fromFLTto16SE` (src/cmsalpha.c)
pub fn from_flt_to_16se(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_f32(src) {
        store_u16(dst, quick_saturate_word(n as f64 * 65535.0).swap_bytes());
    }
}

/// C: `fromHLFto8` (src/cmsalpha.c)
pub fn from_hlf_to_8(dst: &mut [u8], src: &[u8]) {
    if let Some(h) = load_u16(src) {
        let n: f32 = half_to_float(h);
        store_u8(dst, quick_saturate_byte(n as f64 * 255.0));
    }
}

/// C: `fromHLFto16` (src/cmsalpha.c)
pub fn from_hlf_to_16(dst: &mut [u8], src: &[u8]) {
    if let Some(h) = load_u16(src) {
        let n: f32 = half_to_float(h);
        store_u16(dst, quick_saturate_word(n as f64 * 65535.0));
    }
}

/// C: `fromHLFto16SE` (src/cmsalpha.c)
pub fn from_hlf_to_16se(dst: &mut [u8], src: &[u8]) {
    if let Some(h) = load_u16(src) {
        let n: f32 = half_to_float(h);
        store_u16(dst, quick_saturate_word(n as f64 * 65535.0).swap_bytes());
    }
}

/// C: `fromDBLto8` (src/cmsalpha.c)
pub fn from_dbl_to_8(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_f64(src) {
        store_u8(dst, quick_saturate_byte(n * 255.0));
    }
}

/// C: `fromDBLto16` (src/cmsalpha.c). C multiplies by the float literal `65535.0f`, exactly 65535.0.
pub fn from_dbl_to_16(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_f64(src) {
        store_u16(dst, quick_saturate_word(n * 65535.0));
    }
}

/// C: `fromDBLto16SE` (src/cmsalpha.c)
pub fn from_dbl_to_16se(dst: &mut [u8], src: &[u8]) {
    if let Some(n) = load_f64(src) {
        store_u16(dst, quick_saturate_word(n * 65535.0).swap_bytes());
    }
}
