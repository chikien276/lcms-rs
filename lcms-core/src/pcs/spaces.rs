//! Colour-space signature utilities and default CLUT grid sizes. Unit: pcs-colorspace-tables.
//!
//! Source: `src/cmspcs.c` lines 659-955. Pure tables and matches, no state, no allocation, no math.
//!
//! Signatures are `ColorSpaceSig` newtypes, not enums, so unknown ICC values round-trip to "unknown" like
//! the C `default:` branches. `PT_*` codes are the `u32` consts of `format`, and the C `int` return values
//! are `i32`.

// C names (`PT_YCbCr`, `PT_Lab`, `PT_Yxy`) are kept on purpose for grep-ability, as in `format.rs`.
#![allow(non_upper_case_globals)]

use crate::format::{
    PT_Lab, PT_LabV2, PT_YCbCr, PT_Yxy, PT_CMY, PT_CMYK, PT_GRAY, PT_HLS, PT_HSV, PT_MCH1, PT_MCH10,
    PT_MCH11, PT_MCH12, PT_MCH13, PT_MCH14, PT_MCH15, PT_MCH2, PT_MCH3, PT_MCH4, PT_MCH5, PT_MCH6, PT_MCH7,
    PT_MCH8, PT_MCH9, PT_RGB, PT_XYZ, PT_YUV, PT_YUVK,
};
use crate::sig::{ColorSpaceSig, FLAGS_HIGHRESPRECALC, FLAGS_LOWRESPRECALC};

/// White and black endpoints of a device space (encoded u16 values, `_cmsEndPointsBySpace`).
///
/// Only the first `n_outputs` entries are meaningful. The rest are zero, as in the C tables.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndPoints {
    pub white: &'static [u16; 4],
    pub black: &'static [u16; 4],
    pub n_outputs: u32,
}

// C: static tables inside `_cmsEndPointsBySpace` (src/cmspcs.c). Entries past `n_outputs` are zero.
static GRAY_BLACK: [u16; 4] = [0, 0, 0, 0];
static GRAY_WHITE: [u16; 4] = [0xffff, 0, 0, 0];
static RGB_BLACK: [u16; 4] = [0, 0, 0, 0];
static RGB_WHITE: [u16; 4] = [0xffff, 0xffff, 0xffff, 0];
static CMYK_BLACK: [u16; 4] = [0xffff, 0xffff, 0xffff, 0xffff]; // 400% of ink
static CMYK_WHITE: [u16; 4] = [0, 0, 0, 0];
static LAB_BLACK: [u16; 4] = [0, 0x8080, 0x8080, 0]; // V4 Lab encoding
static LAB_WHITE: [u16; 4] = [0xFFFF, 0x8080, 0x8080, 0];
static CMY_BLACK: [u16; 4] = [0xffff, 0xffff, 0xffff, 0];
static CMY_WHITE: [u16; 4] = [0, 0, 0, 0];

/// C: `_cmsEndPointsBySpace` (src/cmspcs.c). Returns `None` where C returns FALSE, for the spaces other
/// than Gray, RGB, Lab, CMYK and CMY. The C out-parameters are returned by value.
pub fn end_points_by_space(space: ColorSpaceSig) -> Option<EndPoints> {
    match space {
        ColorSpaceSig::GRAY => Some(EndPoints { white: &GRAY_WHITE, black: &GRAY_BLACK, n_outputs: 1 }),
        ColorSpaceSig::RGB => Some(EndPoints { white: &RGB_WHITE, black: &RGB_BLACK, n_outputs: 3 }),
        ColorSpaceSig::LAB => Some(EndPoints { white: &LAB_WHITE, black: &LAB_BLACK, n_outputs: 3 }),
        ColorSpaceSig::CMYK => Some(EndPoints { white: &CMYK_WHITE, black: &CMYK_BLACK, n_outputs: 4 }),
        ColorSpaceSig::CMY => Some(EndPoints { white: &CMY_WHITE, black: &CMY_BLACK, n_outputs: 3 }),
        _ => None,
    }
}

/// C: `_cmsICCcolorSpace` (src/cmspcs.c). Translates an LCMS `PT_*` code to its ICC signature.
///
/// The legacy codes `1` (gray) and `2` (RGB) are accepted. Unknown codes give `ColorSpaceSig(0)`.
/// Negative inputs also give 0, because `as u32` maps them above every code in the table.
pub fn icc_color_space(our_notation: i32) -> ColorSpaceSig {
    match our_notation as u32 {
        1 | PT_GRAY => ColorSpaceSig::GRAY,
        2 | PT_RGB => ColorSpaceSig::RGB,
        PT_CMY => ColorSpaceSig::CMY,
        PT_CMYK => ColorSpaceSig::CMYK,
        PT_YCbCr => ColorSpaceSig::YCBCR,
        PT_YUV => ColorSpaceSig::LUV,
        PT_XYZ => ColorSpaceSig::XYZ,
        PT_LabV2 | PT_Lab => ColorSpaceSig::LAB,
        PT_YUVK => ColorSpaceSig::LUV_K,
        PT_HSV => ColorSpaceSig::HSV,
        PT_HLS => ColorSpaceSig::HLS,
        PT_Yxy => ColorSpaceSig::YXY,
        PT_MCH1 => ColorSpaceSig::MCH1,
        PT_MCH2 => ColorSpaceSig::MCH2,
        PT_MCH3 => ColorSpaceSig::MCH3,
        PT_MCH4 => ColorSpaceSig::MCH4,
        PT_MCH5 => ColorSpaceSig::MCH5,
        PT_MCH6 => ColorSpaceSig::MCH6,
        PT_MCH7 => ColorSpaceSig::MCH7,
        PT_MCH8 => ColorSpaceSig::MCH8,
        PT_MCH9 => ColorSpaceSig::MCH9,
        PT_MCH10 => ColorSpaceSig::MCHA,
        PT_MCH11 => ColorSpaceSig::MCHB,
        PT_MCH12 => ColorSpaceSig::MCHC,
        PT_MCH13 => ColorSpaceSig::MCHD,
        PT_MCH14 => ColorSpaceSig::MCHE,
        PT_MCH15 => ColorSpaceSig::MCHF,
        _ => ColorSpaceSig(0),
    }
}

/// C: `_cmsLCMScolorSpace` (src/cmspcs.c). Translates an ICC colour-space signature to the LCMS `PT_*`
/// code. Returns 0 (`PT_ANY`) for unknown signatures. The `cmsSig1colorData`..`cmsSig15colorData` aliases
/// map to the same codes as the `cmsSigMCH*Data` signatures.
pub fn lcms_color_space(profile_space: ColorSpaceSig) -> i32 {
    match profile_space {
        ColorSpaceSig::GRAY => PT_GRAY as i32,
        ColorSpaceSig::RGB => PT_RGB as i32,
        ColorSpaceSig::CMY => PT_CMY as i32,
        ColorSpaceSig::CMYK => PT_CMYK as i32,
        ColorSpaceSig::YCBCR => PT_YCbCr as i32,
        ColorSpaceSig::LUV => PT_YUV as i32,
        ColorSpaceSig::XYZ => PT_XYZ as i32,
        ColorSpaceSig::LAB => PT_Lab as i32,
        ColorSpaceSig::LUV_K => PT_YUVK as i32,
        ColorSpaceSig::HSV => PT_HSV as i32,
        ColorSpaceSig::HLS => PT_HLS as i32,
        ColorSpaceSig::YXY => PT_Yxy as i32,

        ColorSpaceSig::COLOR_1 | ColorSpaceSig::MCH1 => PT_MCH1 as i32,
        ColorSpaceSig::COLOR_2 | ColorSpaceSig::MCH2 => PT_MCH2 as i32,
        ColorSpaceSig::COLOR_3 | ColorSpaceSig::MCH3 => PT_MCH3 as i32,
        ColorSpaceSig::COLOR_4 | ColorSpaceSig::MCH4 => PT_MCH4 as i32,
        ColorSpaceSig::COLOR_5 | ColorSpaceSig::MCH5 => PT_MCH5 as i32,
        ColorSpaceSig::COLOR_6 | ColorSpaceSig::MCH6 => PT_MCH6 as i32,
        ColorSpaceSig::MCH7 | ColorSpaceSig::COLOR_7 => PT_MCH7 as i32,
        ColorSpaceSig::MCH8 | ColorSpaceSig::COLOR_8 => PT_MCH8 as i32,
        ColorSpaceSig::MCH9 | ColorSpaceSig::COLOR_9 => PT_MCH9 as i32,
        ColorSpaceSig::MCHA | ColorSpaceSig::COLOR_10 => PT_MCH10 as i32,
        ColorSpaceSig::MCHB | ColorSpaceSig::COLOR_11 => PT_MCH11 as i32,
        ColorSpaceSig::MCHC | ColorSpaceSig::COLOR_12 => PT_MCH12 as i32,
        ColorSpaceSig::MCHD | ColorSpaceSig::COLOR_13 => PT_MCH13 as i32,
        ColorSpaceSig::MCHE | ColorSpaceSig::COLOR_14 => PT_MCH14 as i32,
        ColorSpaceSig::MCHF | ColorSpaceSig::COLOR_15 => PT_MCH15 as i32,

        _ => 0,
    }
}

/// C: `cmsChannelsOfColorSpace` (src/cmspcs.c). Number of colour channels, or -1 for unknown signatures.
pub fn channels_of_color_space(color_space: ColorSpaceSig) -> i32 {
    match color_space {
        ColorSpaceSig::MCH1 | ColorSpaceSig::COLOR_1 | ColorSpaceSig::GRAY => 1,

        ColorSpaceSig::MCH2 | ColorSpaceSig::COLOR_2 => 2,

        ColorSpaceSig::XYZ
        | ColorSpaceSig::LAB
        | ColorSpaceSig::LUV
        | ColorSpaceSig::YCBCR
        | ColorSpaceSig::YXY
        | ColorSpaceSig::RGB
        | ColorSpaceSig::HSV
        | ColorSpaceSig::HLS
        | ColorSpaceSig::CMY
        | ColorSpaceSig::MCH3
        | ColorSpaceSig::COLOR_3 => 3,

        ColorSpaceSig::LUV_K | ColorSpaceSig::CMYK | ColorSpaceSig::MCH4 | ColorSpaceSig::COLOR_4 => 4,

        ColorSpaceSig::MCH5 | ColorSpaceSig::COLOR_5 => 5,
        ColorSpaceSig::MCH6 | ColorSpaceSig::COLOR_6 => 6,
        ColorSpaceSig::MCH7 | ColorSpaceSig::COLOR_7 => 7,
        ColorSpaceSig::MCH8 | ColorSpaceSig::COLOR_8 => 8,
        ColorSpaceSig::MCH9 | ColorSpaceSig::COLOR_9 => 9,
        ColorSpaceSig::MCHA | ColorSpaceSig::COLOR_10 => 10,
        ColorSpaceSig::MCHB | ColorSpaceSig::COLOR_11 => 11,
        ColorSpaceSig::MCHC | ColorSpaceSig::COLOR_12 => 12,
        ColorSpaceSig::MCHD | ColorSpaceSig::COLOR_13 => 13,
        ColorSpaceSig::MCHE | ColorSpaceSig::COLOR_14 => 14,
        ColorSpaceSig::MCHF | ColorSpaceSig::COLOR_15 => 15,

        _ => -1,
    }
}

/// C: `cmsChannelsOf` (src/cmspcs.c). Deprecated wrapper of [`channels_of_color_space`]: 3 for unknown.
pub fn channels_of(color_space: ColorSpaceSig) -> u32 {
    let n = channels_of_color_space(color_space);
    if n < 0 {
        3
    } else {
        n as u32
    }
}

/// C: `_cmsReasonableGridpointsByColorspace` (src/cmspcs.c). Default CLUT grid points per dimension.
///
/// An explicit grid byte in flags bits 16..23 wins. Then HIGHRESPRECALC is tested before LOWRESPRECALC.
pub fn reasonable_gridpoints_by_colorspace(color_space: ColorSpaceSig, flags: u32) -> u32 {
    // Already specified?
    if flags & 0x00FF_0000 != 0 {
        return (flags >> 16) & 0xFF;
    }

    let n_channels = channels_of(color_space);

    // HighResPrecalc is maximum resolution
    if flags & FLAGS_HIGHRESPRECALC != 0 {
        if n_channels > 4 {
            return 7; // 7 for Hifi
        }
        if n_channels == 4 {
            return 23; // 23 for CMYK
        }
        return 49; // 49 for RGB and others
    }

    // LowResPrecal is lower resolution
    if flags & FLAGS_LOWRESPRECALC != 0 {
        if n_channels > 4 {
            return 6; // 6 for more than 4 channels
        }
        if n_channels == 1 {
            return 33; // For monochrome
        }
        return 17; // 17 for remaining
    }

    // Default values
    if n_channels > 4 {
        return 7; // 7 for Hifi
    }
    if n_channels == 4 {
        return 17; // 17 for CMYK
    }
    33 // 33 for RGB
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn end_points_table() {
        let g = end_points_by_space(ColorSpaceSig::GRAY).unwrap();
        assert_eq!((g.white, g.black, g.n_outputs), (&[0xffff, 0, 0, 0], &[0; 4], 1));
        let l = end_points_by_space(ColorSpaceSig::LAB).unwrap();
        assert_eq!(l.black, &[0, 0x8080, 0x8080, 0]);
        assert_eq!(l.white, &[0xffff, 0x8080, 0x8080, 0]);
        assert_eq!(l.n_outputs, 3);
        let k = end_points_by_space(ColorSpaceSig::CMYK).unwrap();
        assert_eq!(k.black, &[0xffff; 4]);
        assert_eq!(k.n_outputs, 4);
        assert!(end_points_by_space(ColorSpaceSig::XYZ).is_none());
        assert!(end_points_by_space(ColorSpaceSig(0)).is_none());
    }

    #[test]
    fn icc_and_lcms_codes_known_values() {
        assert_eq!(icc_color_space(PT_GRAY as i32), ColorSpaceSig::GRAY);
        assert_eq!(icc_color_space(1), ColorSpaceSig::GRAY);
        assert_eq!(icc_color_space(2), ColorSpaceSig::RGB);
        assert_eq!(icc_color_space(PT_LabV2 as i32), ColorSpaceSig::LAB);
        assert_eq!(icc_color_space(PT_MCH10 as i32), ColorSpaceSig::MCHA);
        assert_eq!(icc_color_space(PT_MCH15 as i32), ColorSpaceSig::MCHF);
        assert_eq!(icc_color_space(0), ColorSpaceSig(0));
        assert_eq!(icc_color_space(-1), ColorSpaceSig(0));
        assert_eq!(icc_color_space(i32::MIN), ColorSpaceSig(0));
        assert_eq!(lcms_color_space(ColorSpaceSig::COLOR_10), PT_MCH10 as i32);
        assert_eq!(lcms_color_space(ColorSpaceSig::MCHA), PT_MCH10 as i32);
        assert_eq!(lcms_color_space(ColorSpaceSig(0x12345678)), 0);
    }

    #[test]
    fn channels() {
        assert_eq!(channels_of_color_space(ColorSpaceSig::RGB), 3);
        assert_eq!(channels_of_color_space(ColorSpaceSig::CMYK), 4);
        assert_eq!(channels_of_color_space(ColorSpaceSig::COLOR_15), 15);
        assert_eq!(channels_of_color_space(ColorSpaceSig(0)), -1);
        assert_eq!(channels_of(ColorSpaceSig(0)), 3);
        assert_eq!(channels_of(ColorSpaceSig::MCH1), 1);
    }

    #[test]
    fn gridpoints() {
        assert_eq!(reasonable_gridpoints_by_colorspace(ColorSpaceSig::RGB, 0), 33);
        assert_eq!(reasonable_gridpoints_by_colorspace(ColorSpaceSig::CMYK, 0), 17);
        assert_eq!(reasonable_gridpoints_by_colorspace(ColorSpaceSig::COLOR_5, 0), 7);
        assert_eq!(reasonable_gridpoints_by_colorspace(ColorSpaceSig::RGB, FLAGS_HIGHRESPRECALC), 49);
        assert_eq!(reasonable_gridpoints_by_colorspace(ColorSpaceSig::CMYK, FLAGS_HIGHRESPRECALC), 23);
        assert_eq!(reasonable_gridpoints_by_colorspace(ColorSpaceSig::GRAY, FLAGS_LOWRESPRECALC), 33);
        assert_eq!(reasonable_gridpoints_by_colorspace(ColorSpaceSig::RGB, FLAGS_LOWRESPRECALC), 17);
        assert_eq!(reasonable_gridpoints_by_colorspace(ColorSpaceSig::COLOR_6, FLAGS_LOWRESPRECALC), 6);
        // HIGHRES wins over LOWRES when both are set.
        assert_eq!(
            reasonable_gridpoints_by_colorspace(
                ColorSpaceSig::RGB,
                FLAGS_HIGHRESPRECALC | FLAGS_LOWRESPRECALC
            ),
            49
        );
        // Explicit grid byte wins over everything and is masked to 8 bits.
        assert_eq!(
            reasonable_gridpoints_by_colorspace(ColorSpaceSig::RGB, 0x0012_0000 | FLAGS_HIGHRESPRECALC),
            0x12
        );
    }
}
