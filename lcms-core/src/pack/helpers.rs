//! File-local helpers of `cmspack.c` shared by the unrollers and packers (unit `pack-helpers`).
//!
//! Contents: the endian swap, flavor reversal, Lab V2 <-> V4 word conversions, the ink-space test, the
//! `PixelSize` byte count, and a decoded view of a pixel format word (`FormatInfo`). The formatter function
//! types and the cursor convention (`fn(&TransformInfo, w, buf, pos, stride) -> new pos`) live in
//! `crate::format` (unit core-pixel-format) and are re-exported here for the pack units.
//!
//! The FROM_8_TO_16 / FROM_16_TO_8 / quick-saturate helpers are not duplicated here: they come from
//! `crate::fixed` (PLAN 4.1).

use crate::format::{PixelFormat, PT_CMY, PT_CMYK, PT_MCH15, PT_MCH5};

pub use crate::format::{Pack16, PackF, Unroll16, UnrollF};

/// C: `CHANGE_ENDIAN(w)` (cmspack.c): byte swap of a 16-bit word, `(w << 8) | (w >> 8)`.
#[inline]
pub fn change_endian(w: u16) -> u16 {
    w.swap_bytes()
}

/// C: `REVERSE_FLAVOR_8(x)` (cmspack.c): `0xff - x` on 8-bit values. Never underflows.
#[inline]
pub fn reverse_flavor_8(x: u8) -> u8 {
    0xffu8 - x
}

/// C: `REVERSE_FLAVOR_16(x)` (cmspack.c): `0xffff - x` on 16-bit values. Never underflows.
#[inline]
pub fn reverse_flavor_16(x: u16) -> u16 {
    0xffffu16 - x
}

/// C: `FomLabV2ToLabV4` (cmspack.c): Lab V2 16-bit word to V4 word, `(x * 257) >> 8`, scaled by
/// 0xffff / 0xff00. The saturation test is dead code in C (the result never exceeds 0xffff), kept for fidelity.
#[inline]
pub fn fom_lab_v2_to_lab_v4(x: u16) -> u16 {
    let a = (((x as u32) << 8) | (x as u32)) >> 8; // * 257 / 256
    if a > 0xffff {
        return 0xffff;
    }
    a as u16
}

/// C: `FomLabV4ToLabV2` (cmspack.c): Lab V4 16-bit word to V2 word, `((x << 8) + 0x80) / 257`.
#[inline]
pub fn fom_lab_v4_to_lab_v2(x: u16) -> u16 {
    ((((x as u32) << 8) + 0x80) / 257) as u16
}

/// C: `IsInkSpace` (cmspack.c): true for CMY, CMYK and MCH5..MCH15. Ink values are percentages (0..100),
/// so the float and 16-bit scaling differs from the other colour spaces.
#[inline]
pub fn is_ink_space(fmt: PixelFormat) -> bool {
    matches!(fmt.colorspace(), PT_CMY | PT_CMYK | PT_MCH5..=PT_MCH15)
}

/// C: `PixelSize` (cmspack.c): bytes per sample. `T_BYTES == 0` means an 8-byte double.
#[inline]
pub fn pixel_size(fmt: PixelFormat) -> u32 {
    fmt.bytes_per_sample()
}

/// Decoded view of a format word, decoded once per formatter selection (PLAN 3.4, cmspack-a notes).
///
/// Field names follow the `T_*` accessors of `lcms2.h`. The integer fields are `u32` because the C code
/// does its index arithmetic in `cmsUInt32Number`. `raw` keeps the original word, which table matching
/// needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatInfo {
    /// The original format word.
    pub raw: PixelFormat,
    /// C: `T_CHANNELS` (0..=15).
    pub nchan: u32,
    /// C: `T_EXTRA` (0..=7).
    pub extra: u32,
    /// C: `T_BYTES`, raw. 0 means an 8-byte double.
    pub bytes: u32,
    /// C: `T_COLORSPACE` (0..=31).
    pub colorspace: u32,
    /// C: `T_PLANAR`.
    pub planar: bool,
    /// C: `T_DOSWAP`.
    pub do_swap: bool,
    /// C: `T_SWAPFIRST`.
    pub swap_first: bool,
    /// C: `T_FLAVOR` (reverse / negative).
    pub flavor: bool,
    /// C: `T_ENDIAN16` (non-native 16-bit byte order).
    pub endian16: bool,
    /// C: `T_PREMUL`.
    pub premul: bool,
    /// C: `T_FLOAT`.
    pub float: bool,
}

impl FormatInfo {
    /// Decodes a format word. C: the `T_*` reads at the top of each unroller and packer.
    #[inline]
    pub fn decode(fmt: PixelFormat) -> Self {
        FormatInfo {
            raw: fmt,
            nchan: fmt.channels(),
            extra: fmt.extra(),
            bytes: fmt.bytes(),
            colorspace: fmt.colorspace(),
            planar: fmt.planar(),
            do_swap: fmt.doswap(),
            swap_first: fmt.swapfirst(),
            flavor: fmt.flavor(),
            endian16: fmt.endian16(),
            premul: fmt.premul(),
            float: fmt.is_float(),
        }
    }

    /// C: `ExtraFirst = DoSwap ^ SwapFirst` (cmspack.c, every unroller and packer).
    #[inline]
    pub fn extra_first(&self) -> bool {
        self.do_swap ^ self.swap_first
    }

    /// C: `PixelSize(fmt)`: bytes per sample (8 for double).
    #[inline]
    pub fn pixel_size(&self) -> u32 {
        if self.bytes == 0 {
            8
        } else {
            self.bytes
        }
    }

    /// C: `IsInkSpace(fmt)`.
    #[inline]
    pub fn is_ink(&self) -> bool {
        matches!(self.colorspace, PT_CMY | PT_CMYK | PT_MCH5..=PT_MCH15)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::*;

    #[test]
    fn change_endian_swaps() {
        assert_eq!(change_endian(0x1234), 0x3412);
        assert_eq!(change_endian(0x00ff), 0xff00);
        assert_eq!(change_endian(0), 0);
        assert_eq!(change_endian(0xffff), 0xffff);
    }

    #[test]
    fn reverse_flavor() {
        assert_eq!(reverse_flavor_8(0), 0xff);
        assert_eq!(reverse_flavor_8(0xff), 0);
        assert_eq!(reverse_flavor_8(0x80), 0x7f);
        assert_eq!(reverse_flavor_16(0), 0xffff);
        assert_eq!(reverse_flavor_16(0xffff), 0);
        assert_eq!(reverse_flavor_16(0x1234), 0xedcb);
    }

    #[test]
    fn lab_v2_v4_known_values() {
        // V2 white 0xff00 maps to V4 0xffff; V2 0 maps to 0.
        assert_eq!(fom_lab_v2_to_lab_v4(0), 0);
        assert_eq!(fom_lab_v2_to_lab_v4(0xff00), 0xffff);
        assert_eq!(fom_lab_v2_to_lab_v4(0xffff), 0xffff);
        // 0x80 * 257 / 256 = 0x80 + 0x80/256 = 0x80 (integer), i.e. 0x0080 * 257 = 0x8080, >> 8 = 0x80.
        assert_eq!(fom_lab_v2_to_lab_v4(0x80), 0x80);
        assert_eq!(fom_lab_v2_to_lab_v4(0x80), fom_lab_v2_to_lab_v2_ref(0x80));
        // V4 white 0xffff maps to V2 0xff00.
        assert_eq!(fom_lab_v4_to_lab_v2(0xffff), 0xff00);
        assert_eq!(fom_lab_v4_to_lab_v2(0), 0);
    }

    // Independent restatement of the C expression, used to check the helper above.
    fn fom_lab_v2_to_lab_v2_ref(x: u16) -> u16 {
        let a = (x as i32 * 257) >> 8;
        a.min(0xffff) as u16
    }

    #[test]
    fn ink_space_classes() {
        assert!(is_ink_space(TYPE_CMYK_8));
        assert!(is_ink_space(PixelFormat(colorspace_sh(PT_CMY) | channels_sh(3) | bytes_sh(1))));
        assert!(is_ink_space(PixelFormat(colorspace_sh(PT_MCH5) | channels_sh(5) | bytes_sh(1))));
        assert!(is_ink_space(PixelFormat(colorspace_sh(PT_MCH15) | channels_sh(15) | bytes_sh(1))));
        assert!(!is_ink_space(TYPE_RGB_8));
        assert!(!is_ink_space(TYPE_GRAY_8));
        assert!(!is_ink_space(TYPE_Lab_8));
        assert!(!is_ink_space(PixelFormat(colorspace_sh(PT_MCH4) | channels_sh(4) | bytes_sh(1))));
        assert!(!is_ink_space(PixelFormat(colorspace_sh(PT_LabV2) | channels_sh(3) | bytes_sh(1))));
    }

    #[test]
    fn pixel_size_zero_is_double() {
        assert_eq!(pixel_size(TYPE_RGB_8), 1);
        assert_eq!(pixel_size(TYPE_RGB_16), 2);
        assert_eq!(pixel_size(TYPE_RGB_FLT), 4);
        assert_eq!(pixel_size(TYPE_RGB_DBL), 8);
    }

    #[test]
    fn format_info_decodes_fields() {
        let fi = FormatInfo::decode(TYPE_BGRA_8);
        assert_eq!(fi.nchan, 3);
        assert_eq!(fi.extra, 1);
        assert_eq!(fi.bytes, 1);
        assert_eq!(fi.colorspace, PT_RGB);
        // TYPE_BGRA_8 = ... | DOSWAP_SH(1) | SWAPFIRST_SH(1): DoSwap ^ SwapFirst = 0, alpha is last.
        assert!(fi.do_swap);
        assert!(fi.swap_first);
        assert!(!fi.extra_first());
        assert_eq!(fi.pixel_size(), 1);
        assert!(!fi.is_ink());

        let d = FormatInfo::decode(TYPE_RGB_DBL);
        assert_eq!(d.bytes, 0);
        assert_eq!(d.pixel_size(), 8);
        assert!(d.float);
        assert!(!d.extra_first());

        let c = FormatInfo::decode(TYPE_CMYK_16_REV);
        assert!(c.flavor);
        assert_eq!(c.nchan, 4);
        assert!(c.is_ink());
    }
}
