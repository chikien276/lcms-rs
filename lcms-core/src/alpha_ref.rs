//! Premultiplied-alpha conversions of `testbed/alpha_test.c` (unit test-alpha-fixed). Doc-hidden: these are
//! testbed prototypes, not part of the library API. The C source has no production premul path in
//! `src/cmsalpha.c`, so the fixed-point versions live here and are differentially tested against the C
//! functions (`lcms-diff/tests/alpha_fixed.rs`).
//!
//! Float versions: `*_float`, computed in f64 with `libm::round` (the C `round`, exact).
//! Fixed versions: `to_premul*` / `from_premul*`, integer only, built on `fixed::to_fixed_domain`.

use crate::fixed::{from_8_to_16, to_fixed_domain};

/// C: `to_premul8_float` (testbed/alpha_test.c)
pub fn to_premul8_float(rgb8: u8, a8: u8) -> u8 {
    if a8 == 0 {
        return rgb8;
    }
    let alpha_factor = a8 as f64 / 255.0;
    let rgb = rgb8 as f64 * alpha_factor;
    libm::round(rgb) as u8
}

/// C: `from_premul8_float` (testbed/alpha_test.c)
pub fn from_premul8_float(rgb8: u8, a8: u8) -> u8 {
    if a8 == 0 {
        return rgb8;
    }
    let alpha_factor = 255.0 / a8 as f64;
    let mut rgb = rgb8 as f64 * alpha_factor;
    if rgb > 255.0 {
        rgb = 255.0;
    }
    libm::round(rgb) as u8
}

/// C: `to_premul16_float` (testbed/alpha_test.c)
pub fn to_premul16_float(rgb16: u16, a16: u16) -> u16 {
    if a16 == 0 {
        return rgb16;
    }
    let alpha_factor = a16 as f64 / 65535.0;
    let rgb = rgb16 as f64 * alpha_factor;
    libm::round(rgb) as u16
}

/// C: `from_premul16_float` (testbed/alpha_test.c)
pub fn from_premul16_float(rgb16: u16, a16: u16) -> u16 {
    if a16 == 0 {
        return rgb16;
    }
    let alpha_factor = 65535.0 / a16 as f64;
    let mut rgb = rgb16 as f64 * alpha_factor;
    if rgb > 65535.0 {
        rgb = 65535.0;
    }
    libm::round(rgb) as u16
}

/// C: `to_premul16` (testbed/alpha_test.c). `rgb = (rgb16 * alpha_factor + 0x8000) >> 16`, all in u32.
pub fn to_premul16(rgb16: u16, a16: u16) -> u16 {
    if a16 == 0 {
        return rgb16;
    }
    let alpha_factor = to_fixed_domain(a16 as i32) as u32;
    let rgb = (rgb16 as u32).wrapping_mul(alpha_factor).wrapping_add(0x8000) >> 16;
    rgb as u16
}

/// C: `from_premul16` (testbed/alpha_test.c). Truncating division, no rounding, clamped to 0xffff.
pub fn from_premul16(rgb16: u16, a16: u16) -> u16 {
    if a16 == 0 {
        return rgb16;
    }
    let alpha_factor = to_fixed_domain(a16 as i32) as u32;
    // a16 != 0 implies alpha_factor >= 1 (to_fixed_domain(1) == 1).
    debug_assert!(alpha_factor != 0);
    let rgb = ((rgb16 as u32) << 16) / alpha_factor;
    rgb.min(0xffff) as u16
}

/// C: `to_premul8` (testbed/alpha_test.c). Alpha is widened with `FROM_8_TO_16` first.
pub fn to_premul8(rgb8: u8, a8: u8) -> u8 {
    if a8 == 0 {
        return rgb8;
    }
    let alpha_factor = to_fixed_domain(from_8_to_16(a8) as i32) as u32;
    let rgb = (rgb8 as u32).wrapping_mul(alpha_factor).wrapping_add(0x8000) >> 16;
    rgb as u8
}

/// C: `from_premul8` (testbed/alpha_test.c)
pub fn from_premul8(rgb8: u8, a8: u8) -> u8 {
    if a8 == 0 {
        return rgb8;
    }
    let alpha_factor = to_fixed_domain(from_8_to_16(a8) as i32) as u32;
    debug_assert!(alpha_factor != 0);
    let rgb = ((rgb8 as u32) << 16) / alpha_factor;
    rgb.min(0xff) as u8
}
