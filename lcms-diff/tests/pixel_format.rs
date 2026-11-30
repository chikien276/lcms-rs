//! Differential test of TYPE_*/PT_* constants and T_*/*_SH macros vs include/lcms2.h (generated names).
use lcms_core::format::*;
use lcms_diff as _; // links the C reference
use std::ffi::{c_char, CStr};

extern "C" {
    fn ref_const_count() -> u32;
    fn ref_const_name(i: u32) -> *const c_char;
    fn ref_const_value(i: u32) -> u32;
    fn ref_PREMUL_SH(x: u32) -> u32;
    fn ref_T_PREMUL(x: u32) -> u32;
    fn ref_FLOAT_SH(x: u32) -> u32;
    fn ref_T_FLOAT(x: u32) -> u32;
    fn ref_OPTIMIZED_SH(x: u32) -> u32;
    fn ref_T_OPTIMIZED(x: u32) -> u32;
    fn ref_COLORSPACE_SH(x: u32) -> u32;
    fn ref_T_COLORSPACE(x: u32) -> u32;
    fn ref_SWAPFIRST_SH(x: u32) -> u32;
    fn ref_T_SWAPFIRST(x: u32) -> u32;
    fn ref_FLAVOR_SH(x: u32) -> u32;
    fn ref_T_FLAVOR(x: u32) -> u32;
    fn ref_PLANAR_SH(x: u32) -> u32;
    fn ref_T_PLANAR(x: u32) -> u32;
    fn ref_ENDIAN16_SH(x: u32) -> u32;
    fn ref_T_ENDIAN16(x: u32) -> u32;
    fn ref_DOSWAP_SH(x: u32) -> u32;
    fn ref_T_DOSWAP(x: u32) -> u32;
    fn ref_EXTRA_SH(x: u32) -> u32;
    fn ref_T_EXTRA(x: u32) -> u32;
    fn ref_CHANNELS_SH(x: u32) -> u32;
    fn ref_T_CHANNELS(x: u32) -> u32;
    fn ref_BYTES_SH(x: u32) -> u32;
    fn ref_T_BYTES(x: u32) -> u32;
}

fn rust_consts() -> Vec<(&'static str, u32)> {
    vec![
        ("TYPE_ABGR_16", TYPE_ABGR_16.0),
        ("TYPE_ABGR_16_PLANAR", TYPE_ABGR_16_PLANAR.0),
        ("TYPE_ABGR_16_PREMUL", TYPE_ABGR_16_PREMUL.0),
        ("TYPE_ABGR_16_SE", TYPE_ABGR_16_SE.0),
        ("TYPE_ABGR_8", TYPE_ABGR_8.0),
        ("TYPE_ABGR_8_PLANAR", TYPE_ABGR_8_PLANAR.0),
        ("TYPE_ABGR_8_PREMUL", TYPE_ABGR_8_PREMUL.0),
        ("TYPE_ABGR_FLT", TYPE_ABGR_FLT.0),
        ("TYPE_ABGR_FLT_PREMUL", TYPE_ABGR_FLT_PREMUL.0),
        ("TYPE_ABGR_HALF_FLT", TYPE_ABGR_HALF_FLT.0),
        ("TYPE_ALabV2_8", TYPE_ALabV2_8.0),
        ("TYPE_ALab_8", TYPE_ALab_8.0),
        ("TYPE_ARGB_16", TYPE_ARGB_16.0),
        ("TYPE_ARGB_16_PREMUL", TYPE_ARGB_16_PREMUL.0),
        ("TYPE_ARGB_8", TYPE_ARGB_8.0),
        ("TYPE_ARGB_8_PLANAR", TYPE_ARGB_8_PLANAR.0),
        ("TYPE_ARGB_8_PREMUL", TYPE_ARGB_8_PREMUL.0),
        ("TYPE_ARGB_FLT", TYPE_ARGB_FLT.0),
        ("TYPE_ARGB_FLT_PREMUL", TYPE_ARGB_FLT_PREMUL.0),
        ("TYPE_ARGB_HALF_FLT", TYPE_ARGB_HALF_FLT.0),
        ("TYPE_BGRA_16", TYPE_BGRA_16.0),
        ("TYPE_BGRA_16_PREMUL", TYPE_BGRA_16_PREMUL.0),
        ("TYPE_BGRA_16_SE", TYPE_BGRA_16_SE.0),
        ("TYPE_BGRA_8", TYPE_BGRA_8.0),
        ("TYPE_BGRA_8_PLANAR", TYPE_BGRA_8_PLANAR.0),
        ("TYPE_BGRA_8_PREMUL", TYPE_BGRA_8_PREMUL.0),
        ("TYPE_BGRA_FLT", TYPE_BGRA_FLT.0),
        ("TYPE_BGRA_FLT_PREMUL", TYPE_BGRA_FLT_PREMUL.0),
        ("TYPE_BGRA_HALF_FLT", TYPE_BGRA_HALF_FLT.0),
        ("TYPE_BGR_16", TYPE_BGR_16.0),
        ("TYPE_BGR_16_PLANAR", TYPE_BGR_16_PLANAR.0),
        ("TYPE_BGR_16_SE", TYPE_BGR_16_SE.0),
        ("TYPE_BGR_8", TYPE_BGR_8.0),
        ("TYPE_BGR_8_PLANAR", TYPE_BGR_8_PLANAR.0),
        ("TYPE_BGR_DBL", TYPE_BGR_DBL.0),
        ("TYPE_BGR_FLT", TYPE_BGR_FLT.0),
        ("TYPE_BGR_HALF_FLT", TYPE_BGR_HALF_FLT.0),
        ("TYPE_CMYK10_16", TYPE_CMYK10_16.0),
        ("TYPE_CMYK10_16_SE", TYPE_CMYK10_16_SE.0),
        ("TYPE_CMYK10_8", TYPE_CMYK10_8.0),
        ("TYPE_CMYK11_16", TYPE_CMYK11_16.0),
        ("TYPE_CMYK11_16_SE", TYPE_CMYK11_16_SE.0),
        ("TYPE_CMYK11_8", TYPE_CMYK11_8.0),
        ("TYPE_CMYK12_16", TYPE_CMYK12_16.0),
        ("TYPE_CMYK12_16_SE", TYPE_CMYK12_16_SE.0),
        ("TYPE_CMYK12_8", TYPE_CMYK12_8.0),
        ("TYPE_CMYK5_16", TYPE_CMYK5_16.0),
        ("TYPE_CMYK5_16_SE", TYPE_CMYK5_16_SE.0),
        ("TYPE_CMYK5_8", TYPE_CMYK5_8.0),
        ("TYPE_CMYK6_16", TYPE_CMYK6_16.0),
        ("TYPE_CMYK6_16_PLANAR", TYPE_CMYK6_16_PLANAR.0),
        ("TYPE_CMYK6_16_SE", TYPE_CMYK6_16_SE.0),
        ("TYPE_CMYK6_8", TYPE_CMYK6_8.0),
        ("TYPE_CMYK6_8_PLANAR", TYPE_CMYK6_8_PLANAR.0),
        ("TYPE_CMYK7_16", TYPE_CMYK7_16.0),
        ("TYPE_CMYK7_16_SE", TYPE_CMYK7_16_SE.0),
        ("TYPE_CMYK7_8", TYPE_CMYK7_8.0),
        ("TYPE_CMYK8_16", TYPE_CMYK8_16.0),
        ("TYPE_CMYK8_16_SE", TYPE_CMYK8_16_SE.0),
        ("TYPE_CMYK8_8", TYPE_CMYK8_8.0),
        ("TYPE_CMYK9_16", TYPE_CMYK9_16.0),
        ("TYPE_CMYK9_16_SE", TYPE_CMYK9_16_SE.0),
        ("TYPE_CMYK9_8", TYPE_CMYK9_8.0),
        ("TYPE_CMYKA_8", TYPE_CMYKA_8.0),
        ("TYPE_CMYK_16", TYPE_CMYK_16.0),
        ("TYPE_CMYK_16_PLANAR", TYPE_CMYK_16_PLANAR.0),
        ("TYPE_CMYK_16_REV", TYPE_CMYK_16_REV.0),
        ("TYPE_CMYK_16_SE", TYPE_CMYK_16_SE.0),
        ("TYPE_CMYK_8", TYPE_CMYK_8.0),
        ("TYPE_CMYK_8_PLANAR", TYPE_CMYK_8_PLANAR.0),
        ("TYPE_CMYK_8_REV", TYPE_CMYK_8_REV.0),
        ("TYPE_CMYK_DBL", TYPE_CMYK_DBL.0),
        ("TYPE_CMYK_FLT", TYPE_CMYK_FLT.0),
        ("TYPE_CMYK_HALF_FLT", TYPE_CMYK_HALF_FLT.0),
        ("TYPE_CMY_16", TYPE_CMY_16.0),
        ("TYPE_CMY_16_PLANAR", TYPE_CMY_16_PLANAR.0),
        ("TYPE_CMY_16_SE", TYPE_CMY_16_SE.0),
        ("TYPE_CMY_8", TYPE_CMY_8.0),
        ("TYPE_CMY_8_PLANAR", TYPE_CMY_8_PLANAR.0),
        ("TYPE_GRAYA_16", TYPE_GRAYA_16.0),
        ("TYPE_GRAYA_16_PLANAR", TYPE_GRAYA_16_PLANAR.0),
        ("TYPE_GRAYA_16_PREMUL", TYPE_GRAYA_16_PREMUL.0),
        ("TYPE_GRAYA_16_SE", TYPE_GRAYA_16_SE.0),
        ("TYPE_GRAYA_8", TYPE_GRAYA_8.0),
        ("TYPE_GRAYA_8_PLANAR", TYPE_GRAYA_8_PLANAR.0),
        ("TYPE_GRAYA_8_PREMUL", TYPE_GRAYA_8_PREMUL.0),
        ("TYPE_GRAYA_FLT", TYPE_GRAYA_FLT.0),
        ("TYPE_GRAYA_FLT_PREMUL", TYPE_GRAYA_FLT_PREMUL.0),
        ("TYPE_GRAY_16", TYPE_GRAY_16.0),
        ("TYPE_GRAY_16_REV", TYPE_GRAY_16_REV.0),
        ("TYPE_GRAY_16_SE", TYPE_GRAY_16_SE.0),
        ("TYPE_GRAY_8", TYPE_GRAY_8.0),
        ("TYPE_GRAY_8_REV", TYPE_GRAY_8_REV.0),
        ("TYPE_GRAY_DBL", TYPE_GRAY_DBL.0),
        ("TYPE_GRAY_FLT", TYPE_GRAY_FLT.0),
        ("TYPE_GRAY_HALF_FLT", TYPE_GRAY_HALF_FLT.0),
        ("TYPE_HLS_16", TYPE_HLS_16.0),
        ("TYPE_HLS_16_PLANAR", TYPE_HLS_16_PLANAR.0),
        ("TYPE_HLS_16_SE", TYPE_HLS_16_SE.0),
        ("TYPE_HLS_8", TYPE_HLS_8.0),
        ("TYPE_HLS_8_PLANAR", TYPE_HLS_8_PLANAR.0),
        ("TYPE_HSV_16", TYPE_HSV_16.0),
        ("TYPE_HSV_16_PLANAR", TYPE_HSV_16_PLANAR.0),
        ("TYPE_HSV_16_SE", TYPE_HSV_16_SE.0),
        ("TYPE_HSV_8", TYPE_HSV_8.0),
        ("TYPE_HSV_8_PLANAR", TYPE_HSV_8_PLANAR.0),
        ("TYPE_KCMY_16", TYPE_KCMY_16.0),
        ("TYPE_KCMY_16_REV", TYPE_KCMY_16_REV.0),
        ("TYPE_KCMY_16_SE", TYPE_KCMY_16_SE.0),
        ("TYPE_KCMY_8", TYPE_KCMY_8.0),
        ("TYPE_KCMY_8_REV", TYPE_KCMY_8_REV.0),
        ("TYPE_KYMC10_16", TYPE_KYMC10_16.0),
        ("TYPE_KYMC10_16_SE", TYPE_KYMC10_16_SE.0),
        ("TYPE_KYMC10_8", TYPE_KYMC10_8.0),
        ("TYPE_KYMC11_16", TYPE_KYMC11_16.0),
        ("TYPE_KYMC11_16_SE", TYPE_KYMC11_16_SE.0),
        ("TYPE_KYMC11_8", TYPE_KYMC11_8.0),
        ("TYPE_KYMC12_16", TYPE_KYMC12_16.0),
        ("TYPE_KYMC12_16_SE", TYPE_KYMC12_16_SE.0),
        ("TYPE_KYMC12_8", TYPE_KYMC12_8.0),
        ("TYPE_KYMC5_16", TYPE_KYMC5_16.0),
        ("TYPE_KYMC5_16_SE", TYPE_KYMC5_16_SE.0),
        ("TYPE_KYMC5_8", TYPE_KYMC5_8.0),
        ("TYPE_KYMC7_16", TYPE_KYMC7_16.0),
        ("TYPE_KYMC7_16_SE", TYPE_KYMC7_16_SE.0),
        ("TYPE_KYMC7_8", TYPE_KYMC7_8.0),
        ("TYPE_KYMC8_16", TYPE_KYMC8_16.0),
        ("TYPE_KYMC8_16_SE", TYPE_KYMC8_16_SE.0),
        ("TYPE_KYMC8_8", TYPE_KYMC8_8.0),
        ("TYPE_KYMC9_16", TYPE_KYMC9_16.0),
        ("TYPE_KYMC9_16_SE", TYPE_KYMC9_16_SE.0),
        ("TYPE_KYMC9_8", TYPE_KYMC9_8.0),
        ("TYPE_KYMC_16", TYPE_KYMC_16.0),
        ("TYPE_KYMC_16_SE", TYPE_KYMC_16_SE.0),
        ("TYPE_KYMC_8", TYPE_KYMC_8.0),
        ("TYPE_LabA_FLT", TYPE_LabA_FLT.0),
        ("TYPE_LabV2_16", TYPE_LabV2_16.0),
        ("TYPE_LabV2_8", TYPE_LabV2_8.0),
        ("TYPE_Lab_16", TYPE_Lab_16.0),
        ("TYPE_Lab_8", TYPE_Lab_8.0),
        ("TYPE_Lab_DBL", TYPE_Lab_DBL.0),
        ("TYPE_Lab_FLT", TYPE_Lab_FLT.0),
        ("TYPE_NAMED_COLOR_INDEX", TYPE_NAMED_COLOR_INDEX.0),
        ("TYPE_OKLAB_DBL", TYPE_OKLAB_DBL.0),
        ("TYPE_RGBA_16", TYPE_RGBA_16.0),
        ("TYPE_RGBA_16_PLANAR", TYPE_RGBA_16_PLANAR.0),
        ("TYPE_RGBA_16_PREMUL", TYPE_RGBA_16_PREMUL.0),
        ("TYPE_RGBA_16_SE", TYPE_RGBA_16_SE.0),
        ("TYPE_RGBA_8", TYPE_RGBA_8.0),
        ("TYPE_RGBA_8_PLANAR", TYPE_RGBA_8_PLANAR.0),
        ("TYPE_RGBA_8_PREMUL", TYPE_RGBA_8_PREMUL.0),
        ("TYPE_RGBA_FLT", TYPE_RGBA_FLT.0),
        ("TYPE_RGBA_FLT_PREMUL", TYPE_RGBA_FLT_PREMUL.0),
        ("TYPE_RGBA_HALF_FLT", TYPE_RGBA_HALF_FLT.0),
        ("TYPE_RGB_16", TYPE_RGB_16.0),
        ("TYPE_RGB_16_PLANAR", TYPE_RGB_16_PLANAR.0),
        ("TYPE_RGB_16_SE", TYPE_RGB_16_SE.0),
        ("TYPE_RGB_8", TYPE_RGB_8.0),
        ("TYPE_RGB_8_PLANAR", TYPE_RGB_8_PLANAR.0),
        ("TYPE_RGB_DBL", TYPE_RGB_DBL.0),
        ("TYPE_RGB_FLT", TYPE_RGB_FLT.0),
        ("TYPE_RGB_HALF_FLT", TYPE_RGB_HALF_FLT.0),
        ("TYPE_XYZ_16", TYPE_XYZ_16.0),
        ("TYPE_XYZ_DBL", TYPE_XYZ_DBL.0),
        ("TYPE_XYZ_FLT", TYPE_XYZ_FLT.0),
        ("TYPE_YCbCr_16", TYPE_YCbCr_16.0),
        ("TYPE_YCbCr_16_PLANAR", TYPE_YCbCr_16_PLANAR.0),
        ("TYPE_YCbCr_16_SE", TYPE_YCbCr_16_SE.0),
        ("TYPE_YCbCr_8", TYPE_YCbCr_8.0),
        ("TYPE_YCbCr_8_PLANAR", TYPE_YCbCr_8_PLANAR.0),
        ("TYPE_YUVK_16", TYPE_YUVK_16.0),
        ("TYPE_YUVK_8", TYPE_YUVK_8.0),
        ("TYPE_YUV_16", TYPE_YUV_16.0),
        ("TYPE_YUV_16_PLANAR", TYPE_YUV_16_PLANAR.0),
        ("TYPE_YUV_16_SE", TYPE_YUV_16_SE.0),
        ("TYPE_YUV_8", TYPE_YUV_8.0),
        ("TYPE_YUV_8_PLANAR", TYPE_YUV_8_PLANAR.0),
        ("TYPE_Yxy_16", TYPE_Yxy_16.0),
        ("PT_ANY", PT_ANY),
        ("PT_CMY", PT_CMY),
        ("PT_CMYK", PT_CMYK),
        ("PT_GRAY", PT_GRAY),
        ("PT_HLS", PT_HLS),
        ("PT_HSV", PT_HSV),
        ("PT_Lab", PT_Lab),
        ("PT_LabV2", PT_LabV2),
        ("PT_MCH1", PT_MCH1),
        ("PT_MCH10", PT_MCH10),
        ("PT_MCH11", PT_MCH11),
        ("PT_MCH12", PT_MCH12),
        ("PT_MCH13", PT_MCH13),
        ("PT_MCH14", PT_MCH14),
        ("PT_MCH15", PT_MCH15),
        ("PT_MCH2", PT_MCH2),
        ("PT_MCH3", PT_MCH3),
        ("PT_MCH4", PT_MCH4),
        ("PT_MCH5", PT_MCH5),
        ("PT_MCH6", PT_MCH6),
        ("PT_MCH7", PT_MCH7),
        ("PT_MCH8", PT_MCH8),
        ("PT_MCH9", PT_MCH9),
        ("PT_RGB", PT_RGB),
        ("PT_XYZ", PT_XYZ),
        ("PT_YCbCr", PT_YCbCr),
        ("PT_YUV", PT_YUV),
        ("PT_YUVK", PT_YUVK),
        ("PT_Yxy", PT_Yxy),
    ]
}
#[test]
fn constants_match_c_header() {
    let rust = rust_consts();
    let n = unsafe { ref_const_count() };
    assert_eq!(rust.len() as u32, n, "constant count differs (C header vs Rust)");
    for i in 0..n {
        let name = unsafe { CStr::from_ptr(ref_const_name(i)) }.to_str().unwrap();
        let v = unsafe { ref_const_value(i) };
        let (rn, rv) = rust[i as usize];
        assert_eq!(rn, name);
        assert_eq!(rv, v, "{name}: rust {rv:#x} vs C {v:#x}");
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
}

#[test]
fn accessors_and_builders_match_c() {
    let mut r = Rng(0x1234_5678_9abc_def1);
    for it in 0..200_000u32 {
        let x = if it < 64 { 1u32 << (it % 32) } else { r.next() };
        let p = PixelFormat(x);
        unsafe {
            assert_eq!(p.premul() as u32, ref_T_PREMUL(x));
            assert_eq!(p.is_float() as u32, ref_T_FLOAT(x));
            assert_eq!(p.optimized() as u32, ref_T_OPTIMIZED(x));
            assert_eq!(p.colorspace(), ref_T_COLORSPACE(x));
            assert_eq!(p.swapfirst() as u32, ref_T_SWAPFIRST(x));
            assert_eq!(p.flavor() as u32, ref_T_FLAVOR(x));
            assert_eq!(p.planar() as u32, ref_T_PLANAR(x));
            assert_eq!(p.endian16() as u32, ref_T_ENDIAN16(x));
            assert_eq!(p.doswap() as u32, ref_T_DOSWAP(x));
            assert_eq!(p.extra(), ref_T_EXTRA(x));
            assert_eq!(p.channels(), ref_T_CHANNELS(x));
            assert_eq!(p.bytes(), ref_T_BYTES(x));
            // *_SH builders: small arguments only (the C macros shift without masking)
            let a = x & 0xFF;
            assert_eq!(premul_sh(a), ref_PREMUL_SH(a));
            assert_eq!(float_sh(a), ref_FLOAT_SH(a));
            assert_eq!(optimized_sh(a), ref_OPTIMIZED_SH(a));
            assert_eq!(colorspace_sh(a), ref_COLORSPACE_SH(a));
            assert_eq!(swapfirst_sh(a), ref_SWAPFIRST_SH(a));
            assert_eq!(flavor_sh(a), ref_FLAVOR_SH(a));
            assert_eq!(planar_sh(a), ref_PLANAR_SH(a));
            assert_eq!(endian16_sh(a), ref_ENDIAN16_SH(a));
            assert_eq!(doswap_sh(a), ref_DOSWAP_SH(a));
            assert_eq!(extra_sh(a), ref_EXTRA_SH(a));
            assert_eq!(channels_sh(a), ref_CHANNELS_SH(a));
            assert_eq!(bytes_sh(a), ref_BYTES_SH(a));
        }
    }
}
