//! Type list of `CheckFormattersFloat` (testbed/testcms2.c 4229-4277), shared with the diff test.
use lcms_core::format::*;

/// The type list of `CheckFormattersFloat`, order and duplicates kept.
pub const FORMATS_FLOAT: &[(PixelFormat, &str)] = &[
    (TYPE_XYZ_FLT, "TYPE_XYZ_FLT"),
    (TYPE_Lab_FLT, "TYPE_Lab_FLT"),
    (TYPE_GRAY_FLT, "TYPE_GRAY_FLT"),
    (TYPE_RGB_FLT, "TYPE_RGB_FLT"),
    (TYPE_BGR_FLT, "TYPE_BGR_FLT"),
    (TYPE_CMYK_FLT, "TYPE_CMYK_FLT"),
    (TYPE_LabA_FLT, "TYPE_LabA_FLT"),
    (TYPE_RGBA_FLT, "TYPE_RGBA_FLT"),
    (TYPE_ARGB_FLT, "TYPE_ARGB_FLT"),
    (TYPE_BGRA_FLT, "TYPE_BGRA_FLT"),
    (TYPE_ABGR_FLT, "TYPE_ABGR_FLT"),
    (TYPE_XYZ_DBL, "TYPE_XYZ_DBL"),
    (TYPE_Lab_DBL, "TYPE_Lab_DBL"),
    (TYPE_GRAY_DBL, "TYPE_GRAY_DBL"),
    (TYPE_RGB_DBL, "TYPE_RGB_DBL"),
    (TYPE_BGR_DBL, "TYPE_BGR_DBL"),
    (TYPE_CMYK_DBL, "TYPE_CMYK_DBL"),
    (TYPE_XYZ_FLT, "TYPE_XYZ_FLT"),
    (TYPE_GRAY_HALF_FLT, "TYPE_GRAY_HALF_FLT"),
    (TYPE_RGB_HALF_FLT, "TYPE_RGB_HALF_FLT"),
    (TYPE_CMYK_HALF_FLT, "TYPE_CMYK_HALF_FLT"),
    (TYPE_RGBA_HALF_FLT, "TYPE_RGBA_HALF_FLT"),
    (TYPE_RGBA_HALF_FLT, "TYPE_RGBA_HALF_FLT"),
    (TYPE_ARGB_HALF_FLT, "TYPE_ARGB_HALF_FLT"),
    (TYPE_BGR_HALF_FLT, "TYPE_BGR_HALF_FLT"),
    (TYPE_BGRA_HALF_FLT, "TYPE_BGRA_HALF_FLT"),
    (TYPE_ABGR_HALF_FLT, "TYPE_ABGR_HALF_FLT"),
];

