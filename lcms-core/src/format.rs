//! Pixel formats and formatter plumbing (PLAN 3.4). Unit: core-pixel-format fills the `TYPE_*` constants.
#![allow(non_upper_case_globals)] // C names (`TYPE_Lab_8`, `PT_LabV2`) are kept on purpose for grep-ability.
use crate::context::Context;
use crate::types::MAX_CHANNELS;
use alloc::sync::Arc;

/// Bit layout identical to the C `cmsUInt32Number` format word (D20).
///
/// Layout (lcms2.h): bit 23 PREMUL, 22 FLOAT, 21 OPTIMIZED, 20..16 COLORSPACE(5), 14 SWAPFIRST,
/// 13 FLAVOR, 12 PLANAR, 11 ENDIAN16, 10 DOSWAP, 9..7 EXTRA(3), 6..3 CHANNELS(4), 2..0 BYTES(3).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(transparent)]
pub struct PixelFormat(pub u32);

impl PixelFormat {
    /// C: `T_BYTES` (include/lcms2.h). Raw 3-bit field: 0 means 8-byte double (see `bytes_per_sample`).
    pub const fn bytes(self) -> u32 {
        self.0 & 7
    }
    /// Bytes per sample with the `BYTES_SH(0)` == 8 special case of the C header.
    pub const fn bytes_per_sample(self) -> u32 {
        match self.bytes() {
            0 => 8,
            b => b,
        }
    }
    /// C: `T_CHANNELS` (include/lcms2.h)
    pub const fn channels(self) -> u32 {
        (self.0 >> 3) & 15
    }
    /// C: `T_EXTRA` (include/lcms2.h)
    pub const fn extra(self) -> u32 {
        (self.0 >> 7) & 7
    }
    /// C: `T_COLORSPACE` (include/lcms2.h)
    pub const fn colorspace(self) -> u32 {
        (self.0 >> 16) & 31
    }
    /// C: `T_FLOAT` (include/lcms2.h)
    pub const fn is_float(self) -> bool {
        (self.0 >> 22) & 1 != 0
    }
    /// C: `T_PREMUL` (include/lcms2.h)
    pub const fn premul(self) -> bool {
        (self.0 >> 23) & 1 != 0
    }
    /// C: `T_OPTIMIZED` (include/lcms2.h)
    pub const fn optimized(self) -> bool {
        (self.0 >> 21) & 1 != 0
    }
    /// C: `T_SWAPFIRST` (include/lcms2.h)
    pub const fn swapfirst(self) -> bool {
        (self.0 >> 14) & 1 != 0
    }
    /// C: `T_FLAVOR` (include/lcms2.h)
    pub const fn flavor(self) -> bool {
        (self.0 >> 13) & 1 != 0
    }
    /// C: `T_PLANAR` (include/lcms2.h)
    pub const fn planar(self) -> bool {
        (self.0 >> 12) & 1 != 0
    }
    /// C: `T_ENDIAN16` (include/lcms2.h)
    pub const fn endian16(self) -> bool {
        (self.0 >> 11) & 1 != 0
    }
    /// C: `T_DOSWAP` (include/lcms2.h)
    pub const fn doswap(self) -> bool {
        (self.0 >> 10) & 1 != 0
    }
}

// Field builders (lcms2.h `*_SH` macros). Each returns the raw format word.
/// C: `PREMUL_SH` (include/lcms2.h)
pub const fn premul_sh(m: u32) -> u32 {
    m << 23
}
/// C: `FLOAT_SH` (include/lcms2.h)
pub const fn float_sh(a: u32) -> u32 {
    a << 22
}
/// C: `OPTIMIZED_SH` (include/lcms2.h)
pub const fn optimized_sh(s: u32) -> u32 {
    s << 21
}
/// C: `COLORSPACE_SH` (include/lcms2.h)
pub const fn colorspace_sh(s: u32) -> u32 {
    s << 16
}
/// C: `SWAPFIRST_SH` (include/lcms2.h)
pub const fn swapfirst_sh(s: u32) -> u32 {
    s << 14
}
/// C: `FLAVOR_SH` (include/lcms2.h)
pub const fn flavor_sh(s: u32) -> u32 {
    s << 13
}
/// C: `PLANAR_SH` (include/lcms2.h)
pub const fn planar_sh(p: u32) -> u32 {
    p << 12
}
/// C: `ENDIAN16_SH` (include/lcms2.h)
pub const fn endian16_sh(e: u32) -> u32 {
    e << 11
}
/// C: `DOSWAP_SH` (include/lcms2.h)
pub const fn doswap_sh(e: u32) -> u32 {
    e << 10
}
/// C: `EXTRA_SH` (include/lcms2.h)
pub const fn extra_sh(e: u32) -> u32 {
    e << 7
}
/// C: `CHANNELS_SH` (include/lcms2.h)
pub const fn channels_sh(c: u32) -> u32 {
    c << 3
}
/// C: `BYTES_SH` (include/lcms2.h). Note `BYTES_SH(0)` is the 8-byte double encoding.
pub const fn bytes_sh(b: u32) -> u32 {
    b
}

/// Colour-space codes for the `COLORSPACE_SH` field, `PT_*` (include/lcms2.h).
/// C: `PT_ANY` (include/lcms2.h)
pub const PT_ANY: u32 = 0;
/// C: `PT_GRAY` (include/lcms2.h)
pub const PT_GRAY: u32 = 3;
/// C: `PT_RGB` (include/lcms2.h)
pub const PT_RGB: u32 = 4;
/// C: `PT_CMY` (include/lcms2.h)
pub const PT_CMY: u32 = 5;
/// C: `PT_CMYK` (include/lcms2.h)
pub const PT_CMYK: u32 = 6;
/// C: `PT_YCbCr` (include/lcms2.h)
pub const PT_YCbCr: u32 = 7;
/// C: `PT_YUV` (include/lcms2.h)
pub const PT_YUV: u32 = 8;
/// C: `PT_XYZ` (include/lcms2.h)
pub const PT_XYZ: u32 = 9;
/// C: `PT_Lab` (include/lcms2.h)
pub const PT_Lab: u32 = 10;
/// C: `PT_YUVK` (include/lcms2.h)
pub const PT_YUVK: u32 = 11;
/// C: `PT_HSV` (include/lcms2.h)
pub const PT_HSV: u32 = 12;
/// C: `PT_HLS` (include/lcms2.h)
pub const PT_HLS: u32 = 13;
/// C: `PT_Yxy` (include/lcms2.h)
pub const PT_Yxy: u32 = 14;
/// C: `PT_MCH1` (include/lcms2.h)
pub const PT_MCH1: u32 = 15;
/// C: `PT_MCH2` (include/lcms2.h)
pub const PT_MCH2: u32 = 16;
/// C: `PT_MCH3` (include/lcms2.h)
pub const PT_MCH3: u32 = 17;
/// C: `PT_MCH4` (include/lcms2.h)
pub const PT_MCH4: u32 = 18;
/// C: `PT_MCH5` (include/lcms2.h)
pub const PT_MCH5: u32 = 19;
/// C: `PT_MCH6` (include/lcms2.h)
pub const PT_MCH6: u32 = 20;
/// C: `PT_MCH7` (include/lcms2.h)
pub const PT_MCH7: u32 = 21;
/// C: `PT_MCH8` (include/lcms2.h)
pub const PT_MCH8: u32 = 22;
/// C: `PT_MCH9` (include/lcms2.h)
pub const PT_MCH9: u32 = 23;
/// C: `PT_MCH10` (include/lcms2.h)
pub const PT_MCH10: u32 = 24;
/// C: `PT_MCH11` (include/lcms2.h)
pub const PT_MCH11: u32 = 25;
/// C: `PT_MCH12` (include/lcms2.h)
pub const PT_MCH12: u32 = 26;
/// C: `PT_MCH13` (include/lcms2.h)
pub const PT_MCH13: u32 = 27;
/// C: `PT_MCH14` (include/lcms2.h)
pub const PT_MCH14: u32 = 28;
/// C: `PT_MCH15` (include/lcms2.h)
pub const PT_MCH15: u32 = 29;
/// C: `PT_LabV2` (include/lcms2.h)
pub const PT_LabV2: u32 = 30;

/// C: `TYPE_*` pixel-format constants (include/lcms2.h). Generated from the header by script and checked
/// against C values in the `c_header_values` unit test.
/// C: `TYPE_GRAY_8` (include/lcms2.h)
pub const TYPE_GRAY_8: PixelFormat = PixelFormat(colorspace_sh(PT_GRAY) | channels_sh(1) | bytes_sh(1));
/// C: `TYPE_GRAY_8_REV` (include/lcms2.h)
pub const TYPE_GRAY_8_REV: PixelFormat =
    PixelFormat(colorspace_sh(PT_GRAY) | channels_sh(1) | bytes_sh(1) | flavor_sh(1));
/// C: `TYPE_GRAY_16` (include/lcms2.h)
pub const TYPE_GRAY_16: PixelFormat = PixelFormat(colorspace_sh(PT_GRAY) | channels_sh(1) | bytes_sh(2));
/// C: `TYPE_GRAY_16_REV` (include/lcms2.h)
pub const TYPE_GRAY_16_REV: PixelFormat =
    PixelFormat(colorspace_sh(PT_GRAY) | channels_sh(1) | bytes_sh(2) | flavor_sh(1));
/// C: `TYPE_GRAY_16_SE` (include/lcms2.h)
pub const TYPE_GRAY_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_GRAY) | channels_sh(1) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_GRAYA_8` (include/lcms2.h)
pub const TYPE_GRAYA_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_GRAY) | extra_sh(1) | channels_sh(1) | bytes_sh(1));
/// C: `TYPE_GRAYA_8_PREMUL` (include/lcms2.h)
pub const TYPE_GRAYA_8_PREMUL: PixelFormat =
    PixelFormat(colorspace_sh(PT_GRAY) | extra_sh(1) | channels_sh(1) | bytes_sh(1) | premul_sh(1));
/// C: `TYPE_GRAYA_16` (include/lcms2.h)
pub const TYPE_GRAYA_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_GRAY) | extra_sh(1) | channels_sh(1) | bytes_sh(2));
/// C: `TYPE_GRAYA_16_PREMUL` (include/lcms2.h)
pub const TYPE_GRAYA_16_PREMUL: PixelFormat =
    PixelFormat(colorspace_sh(PT_GRAY) | extra_sh(1) | channels_sh(1) | bytes_sh(2) | premul_sh(1));
/// C: `TYPE_GRAYA_16_SE` (include/lcms2.h)
pub const TYPE_GRAYA_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_GRAY) | extra_sh(1) | channels_sh(1) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_GRAYA_8_PLANAR` (include/lcms2.h)
pub const TYPE_GRAYA_8_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_GRAY) | extra_sh(1) | channels_sh(1) | bytes_sh(1) | planar_sh(1));
/// C: `TYPE_GRAYA_16_PLANAR` (include/lcms2.h)
pub const TYPE_GRAYA_16_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_GRAY) | extra_sh(1) | channels_sh(1) | bytes_sh(2) | planar_sh(1));
/// C: `TYPE_RGB_8` (include/lcms2.h)
pub const TYPE_RGB_8: PixelFormat = PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(1));
/// C: `TYPE_RGB_8_PLANAR` (include/lcms2.h)
pub const TYPE_RGB_8_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(1) | planar_sh(1));
/// C: `TYPE_BGR_8` (include/lcms2.h)
pub const TYPE_BGR_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(1) | doswap_sh(1));
/// C: `TYPE_BGR_8_PLANAR` (include/lcms2.h)
pub const TYPE_BGR_8_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(1) | doswap_sh(1) | planar_sh(1));
/// C: `TYPE_RGB_16` (include/lcms2.h)
pub const TYPE_RGB_16: PixelFormat = PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_RGB_16_PLANAR` (include/lcms2.h)
pub const TYPE_RGB_16_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(2) | planar_sh(1));
/// C: `TYPE_RGB_16_SE` (include/lcms2.h)
pub const TYPE_RGB_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_BGR_16` (include/lcms2.h)
pub const TYPE_BGR_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(2) | doswap_sh(1));
/// C: `TYPE_BGR_16_PLANAR` (include/lcms2.h)
pub const TYPE_BGR_16_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(2) | doswap_sh(1) | planar_sh(1));
/// C: `TYPE_BGR_16_SE` (include/lcms2.h)
pub const TYPE_BGR_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(2) | doswap_sh(1) | endian16_sh(1));
/// C: `TYPE_RGBA_8` (include/lcms2.h)
pub const TYPE_RGBA_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(1));
/// C: `TYPE_RGBA_8_PREMUL` (include/lcms2.h)
pub const TYPE_RGBA_8_PREMUL: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(1) | premul_sh(1));
/// C: `TYPE_RGBA_8_PLANAR` (include/lcms2.h)
pub const TYPE_RGBA_8_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(1) | planar_sh(1));
/// C: `TYPE_RGBA_16` (include/lcms2.h)
pub const TYPE_RGBA_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_RGBA_16_PREMUL` (include/lcms2.h)
pub const TYPE_RGBA_16_PREMUL: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2) | premul_sh(1));
/// C: `TYPE_RGBA_16_PLANAR` (include/lcms2.h)
pub const TYPE_RGBA_16_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2) | planar_sh(1));
/// C: `TYPE_RGBA_16_SE` (include/lcms2.h)
pub const TYPE_RGBA_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_ARGB_8` (include/lcms2.h)
pub const TYPE_ARGB_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(1) | swapfirst_sh(1));
/// C: `TYPE_ARGB_8_PREMUL` (include/lcms2.h)
pub const TYPE_ARGB_8_PREMUL: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(1) | swapfirst_sh(1) | premul_sh(1),
);
/// C: `TYPE_ARGB_8_PLANAR` (include/lcms2.h)
pub const TYPE_ARGB_8_PLANAR: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(1) | swapfirst_sh(1) | planar_sh(1),
);
/// C: `TYPE_ARGB_16` (include/lcms2.h)
pub const TYPE_ARGB_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2) | swapfirst_sh(1));
/// C: `TYPE_ARGB_16_PREMUL` (include/lcms2.h)
pub const TYPE_ARGB_16_PREMUL: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2) | swapfirst_sh(1) | premul_sh(1),
);
/// C: `TYPE_ABGR_8` (include/lcms2.h)
pub const TYPE_ABGR_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(1) | doswap_sh(1));
/// C: `TYPE_ABGR_8_PREMUL` (include/lcms2.h)
pub const TYPE_ABGR_8_PREMUL: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(1) | doswap_sh(1) | premul_sh(1),
);
/// C: `TYPE_ABGR_8_PLANAR` (include/lcms2.h)
pub const TYPE_ABGR_8_PLANAR: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(1) | doswap_sh(1) | planar_sh(1),
);
/// C: `TYPE_ABGR_16` (include/lcms2.h)
pub const TYPE_ABGR_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2) | doswap_sh(1));
/// C: `TYPE_ABGR_16_PREMUL` (include/lcms2.h)
pub const TYPE_ABGR_16_PREMUL: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2) | doswap_sh(1) | premul_sh(1),
);
/// C: `TYPE_ABGR_16_PLANAR` (include/lcms2.h)
pub const TYPE_ABGR_16_PLANAR: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2) | doswap_sh(1) | planar_sh(1),
);
/// C: `TYPE_ABGR_16_SE` (include/lcms2.h)
pub const TYPE_ABGR_16_SE: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2) | doswap_sh(1) | endian16_sh(1),
);
/// C: `TYPE_BGRA_8` (include/lcms2.h)
pub const TYPE_BGRA_8: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(1) | doswap_sh(1) | swapfirst_sh(1),
);
/// C: `TYPE_BGRA_8_PREMUL` (include/lcms2.h)
pub const TYPE_BGRA_8_PREMUL: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB)
        | extra_sh(1)
        | channels_sh(3)
        | bytes_sh(1)
        | doswap_sh(1)
        | swapfirst_sh(1)
        | premul_sh(1),
);
/// C: `TYPE_BGRA_8_PLANAR` (include/lcms2.h)
pub const TYPE_BGRA_8_PLANAR: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB)
        | extra_sh(1)
        | channels_sh(3)
        | bytes_sh(1)
        | doswap_sh(1)
        | swapfirst_sh(1)
        | planar_sh(1),
);
/// C: `TYPE_BGRA_16` (include/lcms2.h)
pub const TYPE_BGRA_16: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2) | doswap_sh(1) | swapfirst_sh(1),
);
/// C: `TYPE_BGRA_16_PREMUL` (include/lcms2.h)
pub const TYPE_BGRA_16_PREMUL: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB)
        | extra_sh(1)
        | channels_sh(3)
        | bytes_sh(2)
        | doswap_sh(1)
        | swapfirst_sh(1)
        | premul_sh(1),
);
/// C: `TYPE_BGRA_16_SE` (include/lcms2.h)
pub const TYPE_BGRA_16_SE: PixelFormat = PixelFormat(
    colorspace_sh(PT_RGB)
        | extra_sh(1)
        | channels_sh(3)
        | bytes_sh(2)
        | endian16_sh(1)
        | doswap_sh(1)
        | swapfirst_sh(1),
);
/// C: `TYPE_CMY_8` (include/lcms2.h)
pub const TYPE_CMY_8: PixelFormat = PixelFormat(colorspace_sh(PT_CMY) | channels_sh(3) | bytes_sh(1));
/// C: `TYPE_CMY_8_PLANAR` (include/lcms2.h)
pub const TYPE_CMY_8_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMY) | channels_sh(3) | bytes_sh(1) | planar_sh(1));
/// C: `TYPE_CMY_16` (include/lcms2.h)
pub const TYPE_CMY_16: PixelFormat = PixelFormat(colorspace_sh(PT_CMY) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_CMY_16_PLANAR` (include/lcms2.h)
pub const TYPE_CMY_16_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMY) | channels_sh(3) | bytes_sh(2) | planar_sh(1));
/// C: `TYPE_CMY_16_SE` (include/lcms2.h)
pub const TYPE_CMY_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMY) | channels_sh(3) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_CMYK_8` (include/lcms2.h)
pub const TYPE_CMYK_8: PixelFormat = PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(1));
/// C: `TYPE_CMYKA_8` (include/lcms2.h)
pub const TYPE_CMYKA_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | extra_sh(1) | channels_sh(4) | bytes_sh(1));
/// C: `TYPE_CMYK_8_REV` (include/lcms2.h)
pub const TYPE_CMYK_8_REV: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(1) | flavor_sh(1));
/// C: `TYPE_YUVK_8` (include/lcms2.h)
pub const TYPE_YUVK_8: PixelFormat = TYPE_CMYK_8_REV;
/// C: `TYPE_CMYK_8_PLANAR` (include/lcms2.h)
pub const TYPE_CMYK_8_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(1) | planar_sh(1));
/// C: `TYPE_CMYK_16` (include/lcms2.h)
pub const TYPE_CMYK_16: PixelFormat = PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(2));
/// C: `TYPE_CMYK_16_REV` (include/lcms2.h)
pub const TYPE_CMYK_16_REV: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(2) | flavor_sh(1));
/// C: `TYPE_YUVK_16` (include/lcms2.h)
pub const TYPE_YUVK_16: PixelFormat = TYPE_CMYK_16_REV;
/// C: `TYPE_CMYK_16_PLANAR` (include/lcms2.h)
pub const TYPE_CMYK_16_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(2) | planar_sh(1));
/// C: `TYPE_CMYK_16_SE` (include/lcms2.h)
pub const TYPE_CMYK_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_KYMC_8` (include/lcms2.h)
pub const TYPE_KYMC_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(1) | doswap_sh(1));
/// C: `TYPE_KYMC_16` (include/lcms2.h)
pub const TYPE_KYMC_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(2) | doswap_sh(1));
/// C: `TYPE_KYMC_16_SE` (include/lcms2.h)
pub const TYPE_KYMC_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(2) | doswap_sh(1) | endian16_sh(1));
/// C: `TYPE_KCMY_8` (include/lcms2.h)
pub const TYPE_KCMY_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(1) | swapfirst_sh(1));
/// C: `TYPE_KCMY_8_REV` (include/lcms2.h)
pub const TYPE_KCMY_8_REV: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(1) | flavor_sh(1) | swapfirst_sh(1));
/// C: `TYPE_KCMY_16` (include/lcms2.h)
pub const TYPE_KCMY_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(2) | swapfirst_sh(1));
/// C: `TYPE_KCMY_16_REV` (include/lcms2.h)
pub const TYPE_KCMY_16_REV: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(2) | flavor_sh(1) | swapfirst_sh(1));
/// C: `TYPE_KCMY_16_SE` (include/lcms2.h)
pub const TYPE_KCMY_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(2) | endian16_sh(1) | swapfirst_sh(1));
/// C: `TYPE_CMYK5_8` (include/lcms2.h)
pub const TYPE_CMYK5_8: PixelFormat = PixelFormat(colorspace_sh(PT_MCH5) | channels_sh(5) | bytes_sh(1));
/// C: `TYPE_CMYK5_16` (include/lcms2.h)
pub const TYPE_CMYK5_16: PixelFormat = PixelFormat(colorspace_sh(PT_MCH5) | channels_sh(5) | bytes_sh(2));
/// C: `TYPE_CMYK5_16_SE` (include/lcms2.h)
pub const TYPE_CMYK5_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH5) | channels_sh(5) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_KYMC5_8` (include/lcms2.h)
pub const TYPE_KYMC5_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH5) | channels_sh(5) | bytes_sh(1) | doswap_sh(1));
/// C: `TYPE_KYMC5_16` (include/lcms2.h)
pub const TYPE_KYMC5_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH5) | channels_sh(5) | bytes_sh(2) | doswap_sh(1));
/// C: `TYPE_KYMC5_16_SE` (include/lcms2.h)
pub const TYPE_KYMC5_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH5) | channels_sh(5) | bytes_sh(2) | doswap_sh(1) | endian16_sh(1));
/// C: `TYPE_CMYK6_8` (include/lcms2.h)
pub const TYPE_CMYK6_8: PixelFormat = PixelFormat(colorspace_sh(PT_MCH6) | channels_sh(6) | bytes_sh(1));
/// C: `TYPE_CMYK6_8_PLANAR` (include/lcms2.h)
pub const TYPE_CMYK6_8_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH6) | channels_sh(6) | bytes_sh(1) | planar_sh(1));
/// C: `TYPE_CMYK6_16` (include/lcms2.h)
pub const TYPE_CMYK6_16: PixelFormat = PixelFormat(colorspace_sh(PT_MCH6) | channels_sh(6) | bytes_sh(2));
/// C: `TYPE_CMYK6_16_PLANAR` (include/lcms2.h)
pub const TYPE_CMYK6_16_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH6) | channels_sh(6) | bytes_sh(2) | planar_sh(1));
/// C: `TYPE_CMYK6_16_SE` (include/lcms2.h)
pub const TYPE_CMYK6_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH6) | channels_sh(6) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_CMYK7_8` (include/lcms2.h)
pub const TYPE_CMYK7_8: PixelFormat = PixelFormat(colorspace_sh(PT_MCH7) | channels_sh(7) | bytes_sh(1));
/// C: `TYPE_CMYK7_16` (include/lcms2.h)
pub const TYPE_CMYK7_16: PixelFormat = PixelFormat(colorspace_sh(PT_MCH7) | channels_sh(7) | bytes_sh(2));
/// C: `TYPE_CMYK7_16_SE` (include/lcms2.h)
pub const TYPE_CMYK7_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH7) | channels_sh(7) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_KYMC7_8` (include/lcms2.h)
pub const TYPE_KYMC7_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH7) | channels_sh(7) | bytes_sh(1) | doswap_sh(1));
/// C: `TYPE_KYMC7_16` (include/lcms2.h)
pub const TYPE_KYMC7_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH7) | channels_sh(7) | bytes_sh(2) | doswap_sh(1));
/// C: `TYPE_KYMC7_16_SE` (include/lcms2.h)
pub const TYPE_KYMC7_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH7) | channels_sh(7) | bytes_sh(2) | doswap_sh(1) | endian16_sh(1));
/// C: `TYPE_CMYK8_8` (include/lcms2.h)
pub const TYPE_CMYK8_8: PixelFormat = PixelFormat(colorspace_sh(PT_MCH8) | channels_sh(8) | bytes_sh(1));
/// C: `TYPE_CMYK8_16` (include/lcms2.h)
pub const TYPE_CMYK8_16: PixelFormat = PixelFormat(colorspace_sh(PT_MCH8) | channels_sh(8) | bytes_sh(2));
/// C: `TYPE_CMYK8_16_SE` (include/lcms2.h)
pub const TYPE_CMYK8_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH8) | channels_sh(8) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_KYMC8_8` (include/lcms2.h)
pub const TYPE_KYMC8_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH8) | channels_sh(8) | bytes_sh(1) | doswap_sh(1));
/// C: `TYPE_KYMC8_16` (include/lcms2.h)
pub const TYPE_KYMC8_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH8) | channels_sh(8) | bytes_sh(2) | doswap_sh(1));
/// C: `TYPE_KYMC8_16_SE` (include/lcms2.h)
pub const TYPE_KYMC8_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH8) | channels_sh(8) | bytes_sh(2) | doswap_sh(1) | endian16_sh(1));
/// C: `TYPE_CMYK9_8` (include/lcms2.h)
pub const TYPE_CMYK9_8: PixelFormat = PixelFormat(colorspace_sh(PT_MCH9) | channels_sh(9) | bytes_sh(1));
/// C: `TYPE_CMYK9_16` (include/lcms2.h)
pub const TYPE_CMYK9_16: PixelFormat = PixelFormat(colorspace_sh(PT_MCH9) | channels_sh(9) | bytes_sh(2));
/// C: `TYPE_CMYK9_16_SE` (include/lcms2.h)
pub const TYPE_CMYK9_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH9) | channels_sh(9) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_KYMC9_8` (include/lcms2.h)
pub const TYPE_KYMC9_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH9) | channels_sh(9) | bytes_sh(1) | doswap_sh(1));
/// C: `TYPE_KYMC9_16` (include/lcms2.h)
pub const TYPE_KYMC9_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH9) | channels_sh(9) | bytes_sh(2) | doswap_sh(1));
/// C: `TYPE_KYMC9_16_SE` (include/lcms2.h)
pub const TYPE_KYMC9_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH9) | channels_sh(9) | bytes_sh(2) | doswap_sh(1) | endian16_sh(1));
/// C: `TYPE_CMYK10_8` (include/lcms2.h)
pub const TYPE_CMYK10_8: PixelFormat = PixelFormat(colorspace_sh(PT_MCH10) | channels_sh(10) | bytes_sh(1));
/// C: `TYPE_CMYK10_16` (include/lcms2.h)
pub const TYPE_CMYK10_16: PixelFormat = PixelFormat(colorspace_sh(PT_MCH10) | channels_sh(10) | bytes_sh(2));
/// C: `TYPE_CMYK10_16_SE` (include/lcms2.h)
pub const TYPE_CMYK10_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH10) | channels_sh(10) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_KYMC10_8` (include/lcms2.h)
pub const TYPE_KYMC10_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH10) | channels_sh(10) | bytes_sh(1) | doswap_sh(1));
/// C: `TYPE_KYMC10_16` (include/lcms2.h)
pub const TYPE_KYMC10_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH10) | channels_sh(10) | bytes_sh(2) | doswap_sh(1));
/// C: `TYPE_KYMC10_16_SE` (include/lcms2.h)
pub const TYPE_KYMC10_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH10) | channels_sh(10) | bytes_sh(2) | doswap_sh(1) | endian16_sh(1));
/// C: `TYPE_CMYK11_8` (include/lcms2.h)
pub const TYPE_CMYK11_8: PixelFormat = PixelFormat(colorspace_sh(PT_MCH11) | channels_sh(11) | bytes_sh(1));
/// C: `TYPE_CMYK11_16` (include/lcms2.h)
pub const TYPE_CMYK11_16: PixelFormat = PixelFormat(colorspace_sh(PT_MCH11) | channels_sh(11) | bytes_sh(2));
/// C: `TYPE_CMYK11_16_SE` (include/lcms2.h)
pub const TYPE_CMYK11_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH11) | channels_sh(11) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_KYMC11_8` (include/lcms2.h)
pub const TYPE_KYMC11_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH11) | channels_sh(11) | bytes_sh(1) | doswap_sh(1));
/// C: `TYPE_KYMC11_16` (include/lcms2.h)
pub const TYPE_KYMC11_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH11) | channels_sh(11) | bytes_sh(2) | doswap_sh(1));
/// C: `TYPE_KYMC11_16_SE` (include/lcms2.h)
pub const TYPE_KYMC11_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH11) | channels_sh(11) | bytes_sh(2) | doswap_sh(1) | endian16_sh(1));
/// C: `TYPE_CMYK12_8` (include/lcms2.h)
pub const TYPE_CMYK12_8: PixelFormat = PixelFormat(colorspace_sh(PT_MCH12) | channels_sh(12) | bytes_sh(1));
/// C: `TYPE_CMYK12_16` (include/lcms2.h)
pub const TYPE_CMYK12_16: PixelFormat = PixelFormat(colorspace_sh(PT_MCH12) | channels_sh(12) | bytes_sh(2));
/// C: `TYPE_CMYK12_16_SE` (include/lcms2.h)
pub const TYPE_CMYK12_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH12) | channels_sh(12) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_KYMC12_8` (include/lcms2.h)
pub const TYPE_KYMC12_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH12) | channels_sh(12) | bytes_sh(1) | doswap_sh(1));
/// C: `TYPE_KYMC12_16` (include/lcms2.h)
pub const TYPE_KYMC12_16: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH12) | channels_sh(12) | bytes_sh(2) | doswap_sh(1));
/// C: `TYPE_KYMC12_16_SE` (include/lcms2.h)
pub const TYPE_KYMC12_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_MCH12) | channels_sh(12) | bytes_sh(2) | doswap_sh(1) | endian16_sh(1));
/// C: `TYPE_XYZ_16` (include/lcms2.h)
pub const TYPE_XYZ_16: PixelFormat = PixelFormat(colorspace_sh(PT_XYZ) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_Lab_8` (include/lcms2.h)
pub const TYPE_Lab_8: PixelFormat = PixelFormat(colorspace_sh(PT_Lab) | channels_sh(3) | bytes_sh(1));
/// C: `TYPE_LabV2_8` (include/lcms2.h)
pub const TYPE_LabV2_8: PixelFormat = PixelFormat(colorspace_sh(PT_LabV2) | channels_sh(3) | bytes_sh(1));
/// C: `TYPE_ALab_8` (include/lcms2.h)
pub const TYPE_ALab_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_Lab) | channels_sh(3) | bytes_sh(1) | extra_sh(1) | swapfirst_sh(1));
/// C: `TYPE_ALabV2_8` (include/lcms2.h)
pub const TYPE_ALabV2_8: PixelFormat =
    PixelFormat(colorspace_sh(PT_LabV2) | channels_sh(3) | bytes_sh(1) | extra_sh(1) | swapfirst_sh(1));
/// C: `TYPE_Lab_16` (include/lcms2.h)
pub const TYPE_Lab_16: PixelFormat = PixelFormat(colorspace_sh(PT_Lab) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_LabV2_16` (include/lcms2.h)
pub const TYPE_LabV2_16: PixelFormat = PixelFormat(colorspace_sh(PT_LabV2) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_Yxy_16` (include/lcms2.h)
pub const TYPE_Yxy_16: PixelFormat = PixelFormat(colorspace_sh(PT_Yxy) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_YCbCr_8` (include/lcms2.h)
pub const TYPE_YCbCr_8: PixelFormat = PixelFormat(colorspace_sh(PT_YCbCr) | channels_sh(3) | bytes_sh(1));
/// C: `TYPE_YCbCr_8_PLANAR` (include/lcms2.h)
pub const TYPE_YCbCr_8_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_YCbCr) | channels_sh(3) | bytes_sh(1) | planar_sh(1));
/// C: `TYPE_YCbCr_16` (include/lcms2.h)
pub const TYPE_YCbCr_16: PixelFormat = PixelFormat(colorspace_sh(PT_YCbCr) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_YCbCr_16_PLANAR` (include/lcms2.h)
pub const TYPE_YCbCr_16_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_YCbCr) | channels_sh(3) | bytes_sh(2) | planar_sh(1));
/// C: `TYPE_YCbCr_16_SE` (include/lcms2.h)
pub const TYPE_YCbCr_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_YCbCr) | channels_sh(3) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_YUV_8` (include/lcms2.h)
pub const TYPE_YUV_8: PixelFormat = PixelFormat(colorspace_sh(PT_YUV) | channels_sh(3) | bytes_sh(1));
/// C: `TYPE_YUV_8_PLANAR` (include/lcms2.h)
pub const TYPE_YUV_8_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_YUV) | channels_sh(3) | bytes_sh(1) | planar_sh(1));
/// C: `TYPE_YUV_16` (include/lcms2.h)
pub const TYPE_YUV_16: PixelFormat = PixelFormat(colorspace_sh(PT_YUV) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_YUV_16_PLANAR` (include/lcms2.h)
pub const TYPE_YUV_16_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_YUV) | channels_sh(3) | bytes_sh(2) | planar_sh(1));
/// C: `TYPE_YUV_16_SE` (include/lcms2.h)
pub const TYPE_YUV_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_YUV) | channels_sh(3) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_HLS_8` (include/lcms2.h)
pub const TYPE_HLS_8: PixelFormat = PixelFormat(colorspace_sh(PT_HLS) | channels_sh(3) | bytes_sh(1));
/// C: `TYPE_HLS_8_PLANAR` (include/lcms2.h)
pub const TYPE_HLS_8_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_HLS) | channels_sh(3) | bytes_sh(1) | planar_sh(1));
/// C: `TYPE_HLS_16` (include/lcms2.h)
pub const TYPE_HLS_16: PixelFormat = PixelFormat(colorspace_sh(PT_HLS) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_HLS_16_PLANAR` (include/lcms2.h)
pub const TYPE_HLS_16_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_HLS) | channels_sh(3) | bytes_sh(2) | planar_sh(1));
/// C: `TYPE_HLS_16_SE` (include/lcms2.h)
pub const TYPE_HLS_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_HLS) | channels_sh(3) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_HSV_8` (include/lcms2.h)
pub const TYPE_HSV_8: PixelFormat = PixelFormat(colorspace_sh(PT_HSV) | channels_sh(3) | bytes_sh(1));
/// C: `TYPE_HSV_8_PLANAR` (include/lcms2.h)
pub const TYPE_HSV_8_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_HSV) | channels_sh(3) | bytes_sh(1) | planar_sh(1));
/// C: `TYPE_HSV_16` (include/lcms2.h)
pub const TYPE_HSV_16: PixelFormat = PixelFormat(colorspace_sh(PT_HSV) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_HSV_16_PLANAR` (include/lcms2.h)
pub const TYPE_HSV_16_PLANAR: PixelFormat =
    PixelFormat(colorspace_sh(PT_HSV) | channels_sh(3) | bytes_sh(2) | planar_sh(1));
/// C: `TYPE_HSV_16_SE` (include/lcms2.h)
pub const TYPE_HSV_16_SE: PixelFormat =
    PixelFormat(colorspace_sh(PT_HSV) | channels_sh(3) | bytes_sh(2) | endian16_sh(1));
/// C: `TYPE_NAMED_COLOR_INDEX` (include/lcms2.h)
pub const TYPE_NAMED_COLOR_INDEX: PixelFormat = PixelFormat(channels_sh(1) | bytes_sh(2));
/// C: `TYPE_XYZ_FLT` (include/lcms2.h)
pub const TYPE_XYZ_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_XYZ) | channels_sh(3) | bytes_sh(4));
/// C: `TYPE_Lab_FLT` (include/lcms2.h)
pub const TYPE_Lab_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_Lab) | channels_sh(3) | bytes_sh(4));
/// C: `TYPE_LabA_FLT` (include/lcms2.h)
pub const TYPE_LabA_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_Lab) | extra_sh(1) | channels_sh(3) | bytes_sh(4));
/// C: `TYPE_GRAY_FLT` (include/lcms2.h)
pub const TYPE_GRAY_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_GRAY) | channels_sh(1) | bytes_sh(4));
/// C: `TYPE_GRAYA_FLT` (include/lcms2.h)
pub const TYPE_GRAYA_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_GRAY) | channels_sh(1) | bytes_sh(4) | extra_sh(1));
/// C: `TYPE_GRAYA_FLT_PREMUL` (include/lcms2.h)
pub const TYPE_GRAYA_FLT_PREMUL: PixelFormat = PixelFormat(
    float_sh(1) | colorspace_sh(PT_GRAY) | channels_sh(1) | bytes_sh(4) | extra_sh(1) | premul_sh(1),
);
/// C: `TYPE_RGB_FLT` (include/lcms2.h)
pub const TYPE_RGB_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(4));
/// C: `TYPE_RGBA_FLT` (include/lcms2.h)
pub const TYPE_RGBA_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(4));
/// C: `TYPE_RGBA_FLT_PREMUL` (include/lcms2.h)
pub const TYPE_RGBA_FLT_PREMUL: PixelFormat = PixelFormat(
    float_sh(1) | colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(4) | premul_sh(1),
);
/// C: `TYPE_ARGB_FLT` (include/lcms2.h)
pub const TYPE_ARGB_FLT: PixelFormat = PixelFormat(
    float_sh(1) | colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(4) | swapfirst_sh(1),
);
/// C: `TYPE_ARGB_FLT_PREMUL` (include/lcms2.h)
pub const TYPE_ARGB_FLT_PREMUL: PixelFormat = PixelFormat(
    float_sh(1)
        | colorspace_sh(PT_RGB)
        | extra_sh(1)
        | channels_sh(3)
        | bytes_sh(4)
        | swapfirst_sh(1)
        | premul_sh(1),
);
/// C: `TYPE_BGR_FLT` (include/lcms2.h)
pub const TYPE_BGR_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(4) | doswap_sh(1));
/// C: `TYPE_BGRA_FLT` (include/lcms2.h)
pub const TYPE_BGRA_FLT: PixelFormat = PixelFormat(
    float_sh(1)
        | colorspace_sh(PT_RGB)
        | extra_sh(1)
        | channels_sh(3)
        | bytes_sh(4)
        | doswap_sh(1)
        | swapfirst_sh(1),
);
/// C: `TYPE_BGRA_FLT_PREMUL` (include/lcms2.h)
pub const TYPE_BGRA_FLT_PREMUL: PixelFormat = PixelFormat(
    float_sh(1)
        | colorspace_sh(PT_RGB)
        | extra_sh(1)
        | channels_sh(3)
        | bytes_sh(4)
        | doswap_sh(1)
        | swapfirst_sh(1)
        | premul_sh(1),
);
/// C: `TYPE_ABGR_FLT` (include/lcms2.h)
pub const TYPE_ABGR_FLT: PixelFormat = PixelFormat(
    float_sh(1) | colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(4) | doswap_sh(1),
);
/// C: `TYPE_ABGR_FLT_PREMUL` (include/lcms2.h)
pub const TYPE_ABGR_FLT_PREMUL: PixelFormat = PixelFormat(
    float_sh(1)
        | colorspace_sh(PT_RGB)
        | extra_sh(1)
        | channels_sh(3)
        | bytes_sh(4)
        | doswap_sh(1)
        | premul_sh(1),
);
/// C: `TYPE_CMYK_FLT` (include/lcms2.h)
pub const TYPE_CMYK_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(4));
/// C: `TYPE_XYZ_DBL` (include/lcms2.h)
pub const TYPE_XYZ_DBL: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_XYZ) | channels_sh(3) | bytes_sh(0));
/// C: `TYPE_Lab_DBL` (include/lcms2.h)
pub const TYPE_Lab_DBL: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_Lab) | channels_sh(3) | bytes_sh(0));
/// C: `TYPE_GRAY_DBL` (include/lcms2.h)
pub const TYPE_GRAY_DBL: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_GRAY) | channels_sh(1) | bytes_sh(0));
/// C: `TYPE_RGB_DBL` (include/lcms2.h)
pub const TYPE_RGB_DBL: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(0));
/// C: `TYPE_BGR_DBL` (include/lcms2.h)
pub const TYPE_BGR_DBL: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(0) | doswap_sh(1));
/// C: `TYPE_CMYK_DBL` (include/lcms2.h)
pub const TYPE_CMYK_DBL: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(0));
/// C: `TYPE_OKLAB_DBL` (include/lcms2.h)
pub const TYPE_OKLAB_DBL: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_MCH3) | channels_sh(3) | bytes_sh(0));
/// C: `TYPE_GRAY_HALF_FLT` (include/lcms2.h)
pub const TYPE_GRAY_HALF_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_GRAY) | channels_sh(1) | bytes_sh(2));
/// C: `TYPE_RGB_HALF_FLT` (include/lcms2.h)
pub const TYPE_RGB_HALF_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_CMYK_HALF_FLT` (include/lcms2.h)
pub const TYPE_CMYK_HALF_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_CMYK) | channels_sh(4) | bytes_sh(2));
/// C: `TYPE_RGBA_HALF_FLT` (include/lcms2.h)
pub const TYPE_RGBA_HALF_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2));
/// C: `TYPE_ARGB_HALF_FLT` (include/lcms2.h)
pub const TYPE_ARGB_HALF_FLT: PixelFormat = PixelFormat(
    float_sh(1) | colorspace_sh(PT_RGB) | extra_sh(1) | channels_sh(3) | bytes_sh(2) | swapfirst_sh(1),
);
/// C: `TYPE_BGR_HALF_FLT` (include/lcms2.h)
pub const TYPE_BGR_HALF_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(2) | doswap_sh(1));
/// C: `TYPE_BGRA_HALF_FLT` (include/lcms2.h)
pub const TYPE_BGRA_HALF_FLT: PixelFormat = PixelFormat(
    float_sh(1)
        | colorspace_sh(PT_RGB)
        | extra_sh(1)
        | channels_sh(3)
        | bytes_sh(2)
        | doswap_sh(1)
        | swapfirst_sh(1),
);
/// C: `TYPE_ABGR_HALF_FLT` (include/lcms2.h)
pub const TYPE_ABGR_HALF_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(2) | doswap_sh(1));

/// `_cmsTRANSFORM` view handed to formatters (C passes the transform pointer).
pub struct TransformInfo<'a> {
    pub in_fmt: PixelFormat,
    pub out_fmt: PixelFormat,
    pub ctx: &'a Context,
    pub flags: u32,
}

/// Unroll: reads one pixel at `pos`, fills `w`, returns the position of the next pixel.
pub type Unroll16 =
    fn(info: &TransformInfo, w: &mut [u16; MAX_CHANNELS], buf: &[u8], pos: usize, stride: u32) -> usize;
pub type Pack16 =
    fn(info: &TransformInfo, w: &[u16; MAX_CHANNELS], buf: &mut [u8], pos: usize, stride: u32) -> usize;
pub type UnrollF =
    fn(info: &TransformInfo, w: &mut [f32; MAX_CHANNELS], buf: &[u8], pos: usize, stride: u32) -> usize;
pub type PackF =
    fn(info: &TransformInfo, w: &[f32; MAX_CHANNELS], buf: &mut [u8], pos: usize, stride: u32) -> usize;

pub type DynUnroll16 =
    Arc<dyn Fn(&TransformInfo, &mut [u16; MAX_CHANNELS], &[u8], usize, u32) -> usize + Send + Sync>;
pub type DynPack16 =
    Arc<dyn Fn(&TransformInfo, &[u16; MAX_CHANNELS], &mut [u8], usize, u32) -> usize + Send + Sync>;
pub type DynUnrollF =
    Arc<dyn Fn(&TransformInfo, &mut [f32; MAX_CHANNELS], &[u8], usize, u32) -> usize + Send + Sync>;
pub type DynPackF =
    Arc<dyn Fn(&TransformInfo, &[f32; MAX_CHANNELS], &mut [u8], usize, u32) -> usize + Send + Sync>;

#[derive(Clone)]
pub enum Formatter {
    In16(Unroll16),
    InFloat(UnrollF),
    Out16(Pack16),
    OutFloat(PackF),
    Dyn16In(DynUnroll16),
    DynFloatIn(DynUnrollF),
    Dyn16Out(DynPack16),
    DynFloatOut(DynPackF),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Input,
    Output,
}

pub trait FormatterFactory: Send + Sync {
    fn get(&self, ty: PixelFormat, dir: Direction, flags: u32) -> Option<Formatter>;
}

/// Byte strides of a transform call (C `cmsStride`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stride {
    pub bytes_per_line_in: u32,
    pub bytes_per_line_out: u32,
    pub bytes_per_plane_in: u32,
    pub bytes_per_plane_out: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessors() {
        // TYPE_RGB_8 = COLORSPACE_SH(PT_RGB=4)|CHANNELS_SH(3)|BYTES_SH(1)
        let f = PixelFormat((4 << 16) | (3 << 3) | 1);
        assert_eq!((f.colorspace(), f.channels(), f.bytes(), f.extra()), (4, 3, 1, 0));
        assert!(!f.is_float());
    }

    #[test]
    fn builders_match_fields() {
        let f = PixelFormat(
            premul_sh(1)
                | float_sh(1)
                | optimized_sh(1)
                | colorspace_sh(31)
                | swapfirst_sh(1)
                | flavor_sh(1)
                | planar_sh(1)
                | endian16_sh(1)
                | doswap_sh(1)
                | extra_sh(7)
                | channels_sh(15)
                | bytes_sh(7),
        );
        assert!(f.premul() && f.is_float() && f.optimized() && f.swapfirst() && f.flavor());
        assert!(f.planar() && f.endian16() && f.doswap());
        assert_eq!((f.colorspace(), f.extra(), f.channels(), f.bytes()), (31, 7, 15, 7));
    }

    #[test]
    fn zero_bytes_is_double() {
        assert_eq!(TYPE_RGB_DBL.bytes(), 0);
        assert_eq!(TYPE_RGB_DBL.bytes_per_sample(), 8);
        assert_eq!(TYPE_RGB_8.bytes_per_sample(), 1);
        assert!(TYPE_RGB_DBL.is_float());
    }

    #[test]
    fn spot_checks() {
        assert!(TYPE_BGR_8.doswap());
        assert!(TYPE_ARGB_8.swapfirst());
        assert!(TYPE_GRAY_8_REV.flavor());
        assert!(TYPE_RGBA_8_PREMUL.premul());
        assert!(TYPE_RGB_8_PLANAR.planar());
        assert!(TYPE_RGB_16_SE.endian16());
        assert_eq!(TYPE_RGBA_8.extra(), 1);
        assert_eq!(TYPE_YUVK_8, TYPE_CMYK_8_REV);
        assert_eq!(TYPE_NAMED_COLOR_INDEX.0, (1 << 3) | 2);
    }

    #[test]
    fn c_header_values() {
        assert_eq!(PT_ANY, 0, "PT_ANY");
        assert_eq!(PT_GRAY, 3, "PT_GRAY");
        assert_eq!(PT_RGB, 4, "PT_RGB");
        assert_eq!(PT_CMY, 5, "PT_CMY");
        assert_eq!(PT_CMYK, 6, "PT_CMYK");
        assert_eq!(PT_YCbCr, 7, "PT_YCbCr");
        assert_eq!(PT_YUV, 8, "PT_YUV");
        assert_eq!(PT_XYZ, 9, "PT_XYZ");
        assert_eq!(PT_Lab, 10, "PT_Lab");
        assert_eq!(PT_YUVK, 11, "PT_YUVK");
        assert_eq!(PT_HSV, 12, "PT_HSV");
        assert_eq!(PT_HLS, 13, "PT_HLS");
        assert_eq!(PT_Yxy, 14, "PT_Yxy");
        assert_eq!(PT_MCH1, 15, "PT_MCH1");
        assert_eq!(PT_MCH2, 16, "PT_MCH2");
        assert_eq!(PT_MCH3, 17, "PT_MCH3");
        assert_eq!(PT_MCH4, 18, "PT_MCH4");
        assert_eq!(PT_MCH5, 19, "PT_MCH5");
        assert_eq!(PT_MCH6, 20, "PT_MCH6");
        assert_eq!(PT_MCH7, 21, "PT_MCH7");
        assert_eq!(PT_MCH8, 22, "PT_MCH8");
        assert_eq!(PT_MCH9, 23, "PT_MCH9");
        assert_eq!(PT_MCH10, 24, "PT_MCH10");
        assert_eq!(PT_MCH11, 25, "PT_MCH11");
        assert_eq!(PT_MCH12, 26, "PT_MCH12");
        assert_eq!(PT_MCH13, 27, "PT_MCH13");
        assert_eq!(PT_MCH14, 28, "PT_MCH14");
        assert_eq!(PT_MCH15, 29, "PT_MCH15");
        assert_eq!(PT_LabV2, 30, "PT_LabV2");
        assert_eq!(TYPE_GRAY_8.0, 196617, "TYPE_GRAY_8");
        assert_eq!(TYPE_GRAY_8_REV.0, 204809, "TYPE_GRAY_8_REV");
        assert_eq!(TYPE_GRAY_16.0, 196618, "TYPE_GRAY_16");
        assert_eq!(TYPE_GRAY_16_REV.0, 204810, "TYPE_GRAY_16_REV");
        assert_eq!(TYPE_GRAY_16_SE.0, 198666, "TYPE_GRAY_16_SE");
        assert_eq!(TYPE_GRAYA_8.0, 196745, "TYPE_GRAYA_8");
        assert_eq!(TYPE_GRAYA_8_PREMUL.0, 8585353, "TYPE_GRAYA_8_PREMUL");
        assert_eq!(TYPE_GRAYA_16.0, 196746, "TYPE_GRAYA_16");
        assert_eq!(TYPE_GRAYA_16_PREMUL.0, 8585354, "TYPE_GRAYA_16_PREMUL");
        assert_eq!(TYPE_GRAYA_16_SE.0, 198794, "TYPE_GRAYA_16_SE");
        assert_eq!(TYPE_GRAYA_8_PLANAR.0, 200841, "TYPE_GRAYA_8_PLANAR");
        assert_eq!(TYPE_GRAYA_16_PLANAR.0, 200842, "TYPE_GRAYA_16_PLANAR");
        assert_eq!(TYPE_RGB_8.0, 262169, "TYPE_RGB_8");
        assert_eq!(TYPE_RGB_8_PLANAR.0, 266265, "TYPE_RGB_8_PLANAR");
        assert_eq!(TYPE_BGR_8.0, 263193, "TYPE_BGR_8");
        assert_eq!(TYPE_BGR_8_PLANAR.0, 267289, "TYPE_BGR_8_PLANAR");
        assert_eq!(TYPE_RGB_16.0, 262170, "TYPE_RGB_16");
        assert_eq!(TYPE_RGB_16_PLANAR.0, 266266, "TYPE_RGB_16_PLANAR");
        assert_eq!(TYPE_RGB_16_SE.0, 264218, "TYPE_RGB_16_SE");
        assert_eq!(TYPE_BGR_16.0, 263194, "TYPE_BGR_16");
        assert_eq!(TYPE_BGR_16_PLANAR.0, 267290, "TYPE_BGR_16_PLANAR");
        assert_eq!(TYPE_BGR_16_SE.0, 265242, "TYPE_BGR_16_SE");
        assert_eq!(TYPE_RGBA_8.0, 262297, "TYPE_RGBA_8");
        assert_eq!(TYPE_RGBA_8_PREMUL.0, 8650905, "TYPE_RGBA_8_PREMUL");
        assert_eq!(TYPE_RGBA_8_PLANAR.0, 266393, "TYPE_RGBA_8_PLANAR");
        assert_eq!(TYPE_RGBA_16.0, 262298, "TYPE_RGBA_16");
        assert_eq!(TYPE_RGBA_16_PREMUL.0, 8650906, "TYPE_RGBA_16_PREMUL");
        assert_eq!(TYPE_RGBA_16_PLANAR.0, 266394, "TYPE_RGBA_16_PLANAR");
        assert_eq!(TYPE_RGBA_16_SE.0, 264346, "TYPE_RGBA_16_SE");
        assert_eq!(TYPE_ARGB_8.0, 278681, "TYPE_ARGB_8");
        assert_eq!(TYPE_ARGB_8_PREMUL.0, 8667289, "TYPE_ARGB_8_PREMUL");
        assert_eq!(TYPE_ARGB_8_PLANAR.0, 282777, "TYPE_ARGB_8_PLANAR");
        assert_eq!(TYPE_ARGB_16.0, 278682, "TYPE_ARGB_16");
        assert_eq!(TYPE_ARGB_16_PREMUL.0, 8667290, "TYPE_ARGB_16_PREMUL");
        assert_eq!(TYPE_ABGR_8.0, 263321, "TYPE_ABGR_8");
        assert_eq!(TYPE_ABGR_8_PREMUL.0, 8651929, "TYPE_ABGR_8_PREMUL");
        assert_eq!(TYPE_ABGR_8_PLANAR.0, 267417, "TYPE_ABGR_8_PLANAR");
        assert_eq!(TYPE_ABGR_16.0, 263322, "TYPE_ABGR_16");
        assert_eq!(TYPE_ABGR_16_PREMUL.0, 8651930, "TYPE_ABGR_16_PREMUL");
        assert_eq!(TYPE_ABGR_16_PLANAR.0, 267418, "TYPE_ABGR_16_PLANAR");
        assert_eq!(TYPE_ABGR_16_SE.0, 265370, "TYPE_ABGR_16_SE");
        assert_eq!(TYPE_BGRA_8.0, 279705, "TYPE_BGRA_8");
        assert_eq!(TYPE_BGRA_8_PREMUL.0, 8668313, "TYPE_BGRA_8_PREMUL");
        assert_eq!(TYPE_BGRA_8_PLANAR.0, 283801, "TYPE_BGRA_8_PLANAR");
        assert_eq!(TYPE_BGRA_16.0, 279706, "TYPE_BGRA_16");
        assert_eq!(TYPE_BGRA_16_PREMUL.0, 8668314, "TYPE_BGRA_16_PREMUL");
        assert_eq!(TYPE_BGRA_16_SE.0, 281754, "TYPE_BGRA_16_SE");
        assert_eq!(TYPE_CMY_8.0, 327705, "TYPE_CMY_8");
        assert_eq!(TYPE_CMY_8_PLANAR.0, 331801, "TYPE_CMY_8_PLANAR");
        assert_eq!(TYPE_CMY_16.0, 327706, "TYPE_CMY_16");
        assert_eq!(TYPE_CMY_16_PLANAR.0, 331802, "TYPE_CMY_16_PLANAR");
        assert_eq!(TYPE_CMY_16_SE.0, 329754, "TYPE_CMY_16_SE");
        assert_eq!(TYPE_CMYK_8.0, 393249, "TYPE_CMYK_8");
        assert_eq!(TYPE_CMYKA_8.0, 393377, "TYPE_CMYKA_8");
        assert_eq!(TYPE_CMYK_8_REV.0, 401441, "TYPE_CMYK_8_REV");
        assert_eq!(TYPE_YUVK_8.0, 401441, "TYPE_YUVK_8");
        assert_eq!(TYPE_CMYK_8_PLANAR.0, 397345, "TYPE_CMYK_8_PLANAR");
        assert_eq!(TYPE_CMYK_16.0, 393250, "TYPE_CMYK_16");
        assert_eq!(TYPE_CMYK_16_REV.0, 401442, "TYPE_CMYK_16_REV");
        assert_eq!(TYPE_YUVK_16.0, 401442, "TYPE_YUVK_16");
        assert_eq!(TYPE_CMYK_16_PLANAR.0, 397346, "TYPE_CMYK_16_PLANAR");
        assert_eq!(TYPE_CMYK_16_SE.0, 395298, "TYPE_CMYK_16_SE");
        assert_eq!(TYPE_KYMC_8.0, 394273, "TYPE_KYMC_8");
        assert_eq!(TYPE_KYMC_16.0, 394274, "TYPE_KYMC_16");
        assert_eq!(TYPE_KYMC_16_SE.0, 396322, "TYPE_KYMC_16_SE");
        assert_eq!(TYPE_KCMY_8.0, 409633, "TYPE_KCMY_8");
        assert_eq!(TYPE_KCMY_8_REV.0, 417825, "TYPE_KCMY_8_REV");
        assert_eq!(TYPE_KCMY_16.0, 409634, "TYPE_KCMY_16");
        assert_eq!(TYPE_KCMY_16_REV.0, 417826, "TYPE_KCMY_16_REV");
        assert_eq!(TYPE_KCMY_16_SE.0, 411682, "TYPE_KCMY_16_SE");
        assert_eq!(TYPE_CMYK5_8.0, 1245225, "TYPE_CMYK5_8");
        assert_eq!(TYPE_CMYK5_16.0, 1245226, "TYPE_CMYK5_16");
        assert_eq!(TYPE_CMYK5_16_SE.0, 1247274, "TYPE_CMYK5_16_SE");
        assert_eq!(TYPE_KYMC5_8.0, 1246249, "TYPE_KYMC5_8");
        assert_eq!(TYPE_KYMC5_16.0, 1246250, "TYPE_KYMC5_16");
        assert_eq!(TYPE_KYMC5_16_SE.0, 1248298, "TYPE_KYMC5_16_SE");
        assert_eq!(TYPE_CMYK6_8.0, 1310769, "TYPE_CMYK6_8");
        assert_eq!(TYPE_CMYK6_8_PLANAR.0, 1314865, "TYPE_CMYK6_8_PLANAR");
        assert_eq!(TYPE_CMYK6_16.0, 1310770, "TYPE_CMYK6_16");
        assert_eq!(TYPE_CMYK6_16_PLANAR.0, 1314866, "TYPE_CMYK6_16_PLANAR");
        assert_eq!(TYPE_CMYK6_16_SE.0, 1312818, "TYPE_CMYK6_16_SE");
        assert_eq!(TYPE_CMYK7_8.0, 1376313, "TYPE_CMYK7_8");
        assert_eq!(TYPE_CMYK7_16.0, 1376314, "TYPE_CMYK7_16");
        assert_eq!(TYPE_CMYK7_16_SE.0, 1378362, "TYPE_CMYK7_16_SE");
        assert_eq!(TYPE_KYMC7_8.0, 1377337, "TYPE_KYMC7_8");
        assert_eq!(TYPE_KYMC7_16.0, 1377338, "TYPE_KYMC7_16");
        assert_eq!(TYPE_KYMC7_16_SE.0, 1379386, "TYPE_KYMC7_16_SE");
        assert_eq!(TYPE_CMYK8_8.0, 1441857, "TYPE_CMYK8_8");
        assert_eq!(TYPE_CMYK8_16.0, 1441858, "TYPE_CMYK8_16");
        assert_eq!(TYPE_CMYK8_16_SE.0, 1443906, "TYPE_CMYK8_16_SE");
        assert_eq!(TYPE_KYMC8_8.0, 1442881, "TYPE_KYMC8_8");
        assert_eq!(TYPE_KYMC8_16.0, 1442882, "TYPE_KYMC8_16");
        assert_eq!(TYPE_KYMC8_16_SE.0, 1444930, "TYPE_KYMC8_16_SE");
        assert_eq!(TYPE_CMYK9_8.0, 1507401, "TYPE_CMYK9_8");
        assert_eq!(TYPE_CMYK9_16.0, 1507402, "TYPE_CMYK9_16");
        assert_eq!(TYPE_CMYK9_16_SE.0, 1509450, "TYPE_CMYK9_16_SE");
        assert_eq!(TYPE_KYMC9_8.0, 1508425, "TYPE_KYMC9_8");
        assert_eq!(TYPE_KYMC9_16.0, 1508426, "TYPE_KYMC9_16");
        assert_eq!(TYPE_KYMC9_16_SE.0, 1510474, "TYPE_KYMC9_16_SE");
        assert_eq!(TYPE_CMYK10_8.0, 1572945, "TYPE_CMYK10_8");
        assert_eq!(TYPE_CMYK10_16.0, 1572946, "TYPE_CMYK10_16");
        assert_eq!(TYPE_CMYK10_16_SE.0, 1574994, "TYPE_CMYK10_16_SE");
        assert_eq!(TYPE_KYMC10_8.0, 1573969, "TYPE_KYMC10_8");
        assert_eq!(TYPE_KYMC10_16.0, 1573970, "TYPE_KYMC10_16");
        assert_eq!(TYPE_KYMC10_16_SE.0, 1576018, "TYPE_KYMC10_16_SE");
        assert_eq!(TYPE_CMYK11_8.0, 1638489, "TYPE_CMYK11_8");
        assert_eq!(TYPE_CMYK11_16.0, 1638490, "TYPE_CMYK11_16");
        assert_eq!(TYPE_CMYK11_16_SE.0, 1640538, "TYPE_CMYK11_16_SE");
        assert_eq!(TYPE_KYMC11_8.0, 1639513, "TYPE_KYMC11_8");
        assert_eq!(TYPE_KYMC11_16.0, 1639514, "TYPE_KYMC11_16");
        assert_eq!(TYPE_KYMC11_16_SE.0, 1641562, "TYPE_KYMC11_16_SE");
        assert_eq!(TYPE_CMYK12_8.0, 1704033, "TYPE_CMYK12_8");
        assert_eq!(TYPE_CMYK12_16.0, 1704034, "TYPE_CMYK12_16");
        assert_eq!(TYPE_CMYK12_16_SE.0, 1706082, "TYPE_CMYK12_16_SE");
        assert_eq!(TYPE_KYMC12_8.0, 1705057, "TYPE_KYMC12_8");
        assert_eq!(TYPE_KYMC12_16.0, 1705058, "TYPE_KYMC12_16");
        assert_eq!(TYPE_KYMC12_16_SE.0, 1707106, "TYPE_KYMC12_16_SE");
        assert_eq!(TYPE_XYZ_16.0, 589850, "TYPE_XYZ_16");
        assert_eq!(TYPE_Lab_8.0, 655385, "TYPE_Lab_8");
        assert_eq!(TYPE_LabV2_8.0, 1966105, "TYPE_LabV2_8");
        assert_eq!(TYPE_ALab_8.0, 671897, "TYPE_ALab_8");
        assert_eq!(TYPE_ALabV2_8.0, 1982617, "TYPE_ALabV2_8");
        assert_eq!(TYPE_Lab_16.0, 655386, "TYPE_Lab_16");
        assert_eq!(TYPE_LabV2_16.0, 1966106, "TYPE_LabV2_16");
        assert_eq!(TYPE_Yxy_16.0, 917530, "TYPE_Yxy_16");
        assert_eq!(TYPE_YCbCr_8.0, 458777, "TYPE_YCbCr_8");
        assert_eq!(TYPE_YCbCr_8_PLANAR.0, 462873, "TYPE_YCbCr_8_PLANAR");
        assert_eq!(TYPE_YCbCr_16.0, 458778, "TYPE_YCbCr_16");
        assert_eq!(TYPE_YCbCr_16_PLANAR.0, 462874, "TYPE_YCbCr_16_PLANAR");
        assert_eq!(TYPE_YCbCr_16_SE.0, 460826, "TYPE_YCbCr_16_SE");
        assert_eq!(TYPE_YUV_8.0, 524313, "TYPE_YUV_8");
        assert_eq!(TYPE_YUV_8_PLANAR.0, 528409, "TYPE_YUV_8_PLANAR");
        assert_eq!(TYPE_YUV_16.0, 524314, "TYPE_YUV_16");
        assert_eq!(TYPE_YUV_16_PLANAR.0, 528410, "TYPE_YUV_16_PLANAR");
        assert_eq!(TYPE_YUV_16_SE.0, 526362, "TYPE_YUV_16_SE");
        assert_eq!(TYPE_HLS_8.0, 851993, "TYPE_HLS_8");
        assert_eq!(TYPE_HLS_8_PLANAR.0, 856089, "TYPE_HLS_8_PLANAR");
        assert_eq!(TYPE_HLS_16.0, 851994, "TYPE_HLS_16");
        assert_eq!(TYPE_HLS_16_PLANAR.0, 856090, "TYPE_HLS_16_PLANAR");
        assert_eq!(TYPE_HLS_16_SE.0, 854042, "TYPE_HLS_16_SE");
        assert_eq!(TYPE_HSV_8.0, 786457, "TYPE_HSV_8");
        assert_eq!(TYPE_HSV_8_PLANAR.0, 790553, "TYPE_HSV_8_PLANAR");
        assert_eq!(TYPE_HSV_16.0, 786458, "TYPE_HSV_16");
        assert_eq!(TYPE_HSV_16_PLANAR.0, 790554, "TYPE_HSV_16_PLANAR");
        assert_eq!(TYPE_HSV_16_SE.0, 788506, "TYPE_HSV_16_SE");
        assert_eq!(TYPE_NAMED_COLOR_INDEX.0, 10, "TYPE_NAMED_COLOR_INDEX");
        assert_eq!(TYPE_XYZ_FLT.0, 4784156, "TYPE_XYZ_FLT");
        assert_eq!(TYPE_Lab_FLT.0, 4849692, "TYPE_Lab_FLT");
        assert_eq!(TYPE_LabA_FLT.0, 4849820, "TYPE_LabA_FLT");
        assert_eq!(TYPE_GRAY_FLT.0, 4390924, "TYPE_GRAY_FLT");
        assert_eq!(TYPE_GRAYA_FLT.0, 4391052, "TYPE_GRAYA_FLT");
        assert_eq!(TYPE_GRAYA_FLT_PREMUL.0, 12779660, "TYPE_GRAYA_FLT_PREMUL");
        assert_eq!(TYPE_RGB_FLT.0, 4456476, "TYPE_RGB_FLT");
        assert_eq!(TYPE_RGBA_FLT.0, 4456604, "TYPE_RGBA_FLT");
        assert_eq!(TYPE_RGBA_FLT_PREMUL.0, 12845212, "TYPE_RGBA_FLT_PREMUL");
        assert_eq!(TYPE_ARGB_FLT.0, 4472988, "TYPE_ARGB_FLT");
        assert_eq!(TYPE_ARGB_FLT_PREMUL.0, 12861596, "TYPE_ARGB_FLT_PREMUL");
        assert_eq!(TYPE_BGR_FLT.0, 4457500, "TYPE_BGR_FLT");
        assert_eq!(TYPE_BGRA_FLT.0, 4474012, "TYPE_BGRA_FLT");
        assert_eq!(TYPE_BGRA_FLT_PREMUL.0, 12862620, "TYPE_BGRA_FLT_PREMUL");
        assert_eq!(TYPE_ABGR_FLT.0, 4457628, "TYPE_ABGR_FLT");
        assert_eq!(TYPE_ABGR_FLT_PREMUL.0, 12846236, "TYPE_ABGR_FLT_PREMUL");
        assert_eq!(TYPE_CMYK_FLT.0, 4587556, "TYPE_CMYK_FLT");
        assert_eq!(TYPE_XYZ_DBL.0, 4784152, "TYPE_XYZ_DBL");
        assert_eq!(TYPE_Lab_DBL.0, 4849688, "TYPE_Lab_DBL");
        assert_eq!(TYPE_GRAY_DBL.0, 4390920, "TYPE_GRAY_DBL");
        assert_eq!(TYPE_RGB_DBL.0, 4456472, "TYPE_RGB_DBL");
        assert_eq!(TYPE_BGR_DBL.0, 4457496, "TYPE_BGR_DBL");
        assert_eq!(TYPE_CMYK_DBL.0, 4587552, "TYPE_CMYK_DBL");
        assert_eq!(TYPE_OKLAB_DBL.0, 5308440, "TYPE_OKLAB_DBL");
        assert_eq!(TYPE_GRAY_HALF_FLT.0, 4390922, "TYPE_GRAY_HALF_FLT");
        assert_eq!(TYPE_RGB_HALF_FLT.0, 4456474, "TYPE_RGB_HALF_FLT");
        assert_eq!(TYPE_CMYK_HALF_FLT.0, 4587554, "TYPE_CMYK_HALF_FLT");
        assert_eq!(TYPE_RGBA_HALF_FLT.0, 4456602, "TYPE_RGBA_HALF_FLT");
        assert_eq!(TYPE_ARGB_HALF_FLT.0, 4472986, "TYPE_ARGB_HALF_FLT");
        assert_eq!(TYPE_BGR_HALF_FLT.0, 4457498, "TYPE_BGR_HALF_FLT");
        assert_eq!(TYPE_BGRA_HALF_FLT.0, 4474010, "TYPE_BGRA_HALF_FLT");
        assert_eq!(TYPE_ABGR_HALF_FLT.0, 4457498, "TYPE_ABGR_HALF_FLT");
    }
}
