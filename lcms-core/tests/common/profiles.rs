//! Test-profile builders of `testbed/testcms2.c` lines 361-730 (unit `test-profile-builders`).
//!
//! C: `Create_AboveRGB`, `Create_Gray22`, `Create_Gray30`, `Create_GrayLab`, `Create_CMYK_DeviceLink`,
//! `Clip`, `ForwardSampler`, `ReverseSampler`, `CreateFakeCMYK`, `OneVirtual`, `CreateTestProfiles`,
//! `RemoveTestProfiles` (file variant, see `lcms-std/tests/test_profile_files.rs`) and `DumpToneCurve`.
//!
//! Everything is in memory: profiles are saved to a `Vec<u8>` (creation date zeroed, so output is
//! reproducible) and reopened from memory. `FakeCMYKParams` becomes a pair of closures capturing the three
//! transforms. The `DbgThread()` context argument becomes the caller's `Context`.
#![allow(dead_code)]

use super::{Harness, TestResult};
use lcms_core::context::Context;
use lcms_core::format::{bytes_sh, channels_sh, float_sh, PixelFormat, TYPE_CMYK_16, TYPE_Lab_16, TYPE_RGB_DBL};
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::{
    ColorSpaceSig, ProfileClassSig, TagSig, FLAGS_NOCACHE, FLAGS_NOOPTIMIZE, INTENT_PERCEPTUAL,
};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyY, CieXyYTriple, DateTime};
use lcms_core::virt::rgb::{create_rgb_profile, create_srgb_profile};
use lcms_core::virt::sampled::{create_bchsw_abstract_profile, create_ink_limiting_device_link};
use lcms_core::virt::simple::{
    create_gray_profile, create_lab2_profile, create_lab4_profile, create_linearization_device_link,
    create_null_profile, create_xyz_profile,
};
use lcms_core::wtpnt::{d50_xyy, white_point_from_temp};
use lcms_core::xform::Transform;

fn e<T, E: core::fmt::Display>(r: Result<T, E>, what: &str) -> Result<T, String> {
    r.map_err(|x| format!("{what}: {x}"))
}

/// C: `Create_AboveRGB`. A clone of a well-known commercial color space.
pub fn create_above_rgb(ctx: &Context) -> Result<Profile, String> {
    let curve = e(ToneCurve::build_gamma(ctx, 2.19921875), "cmsBuildGamma")?;
    let primaries = CieXyYTriple {
        Red: CieXyY { x: 0.64, y: 0.33, Y: 1.0 },
        Green: CieXyY { x: 0.21, y: 0.71, Y: 1.0 },
        Blue: CieXyY { x: 0.15, y: 0.06, Y: 1.0 },
    };
    let d65 = e(white_point_from_temp(6504.0), "cmsWhitePointFromTemp")?;
    e(create_rgb_profile(ctx, Some(&d65), Some(&primaries), Some([&curve, &curve, &curve])), "cmsCreateRGBProfileTHR")
}

fn gray_gamma(ctx: &Context, g: f64) -> Result<Profile, String> {
    let curve = e(ToneCurve::build_gamma(ctx, g), "cmsBuildGamma")?;
    e(create_gray_profile(ctx, Some(&d50_xyy()), Some(&curve)), "cmsCreateGrayProfileTHR")
}

/// C: `Create_Gray22`. A gamma-2.2 gray space.
pub fn create_gray22(ctx: &Context) -> Result<Profile, String> {
    gray_gamma(ctx, 2.2)
}

/// C: `Create_Gray30`. A gamma-3.0 gray space.
pub fn create_gray30(ctx: &Context) -> Result<Profile, String> {
    gray_gamma(ctx, 3.0)
}

/// C: `Create_GrayLab`. A gamma-1.0 gray space with the PCS set to Lab.
pub fn create_gray_lab(ctx: &Context) -> Result<Profile, String> {
    let mut p = gray_gamma(ctx, 1.0)?;
    p.set_pcs(ColorSpaceSig::LAB);
    Ok(p)
}

/// C: `Create_CMYK_DeviceLink`. A CMYK devicelink that adds gamma 3.0 to each channel.
pub fn create_cmyk_device_link(ctx: &Context) -> Result<Profile, String> {
    let curve = e(ToneCurve::build_gamma(ctx, 3.0), "cmsBuildGamma")?;
    let tab = [curve.clone(), curve.clone(), curve.clone(), curve];
    e(create_linearization_device_link(ctx, ColorSpaceSig::CMYK, &tab), "cmsCreateLinearizationDeviceLinkTHR")
}

/// C: `Clip`.
pub fn clip(v: f64) -> f64 {
    if v < 0.0 {
        return 0.0;
    }
    if v > 1.0 {
        return 1.0;
    }
    v
}

fn dbl_bytes(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

fn dbl_from(b: &[u8]) -> Vec<f64> {
    b.chunks_exact(8).map(|c| f64::from_ne_bytes(c.try_into().unwrap())).collect()
}

fn u16_bytes(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

fn u16_from(b: &[u8]) -> Vec<u16> {
    b.chunks_exact(2).map(|c| u16::from_ne_bytes([c[0], c[1]])).collect()
}

/// C: `ForwardSampler`. Lab16 -> RGB double -> CMY + K=min -> ink-limit transform -> CMYK16.
pub fn forward_sampler(lab2srgb: &Transform, ilimit: &Transform, input: &[u16], out: &mut [u16]) -> bool {
    let mut rgb_b = [0u8; 24];
    lab2srgb.apply(&u16_bytes(&input[..3]), &mut rgb_b, 1);
    let rgb = dbl_from(&rgb_b);

    let c = 1.0 - rgb[0];
    let m = 1.0 - rgb[1];
    let y = 1.0 - rgb[2];
    // cmsmin(a, b) is `((a) < (b) ? (a) : (b))`
    let min = |a: f64, b: f64| if a < b { a } else { b };
    let k = if c < m { min(c, y) } else { min(m, y) };

    // NONSENSE WARNING (kept from C): no UCR here, the profile is only useful for testing.
    let cmyk = [c, m, y, k];
    let mut o = [0u8; 8];
    ilimit.apply(&dbl_bytes(&cmyk), &mut o, 1);
    out[..4].copy_from_slice(&u16_from(&o));
    true
}

/// C: `ReverseSampler`. CMYK16 -> RGB double (k==0 and k==1 special cases) -> Lab16.
pub fn reverse_sampler(srgb2lab: &Transform, input: &[u16], out: &mut [u16]) -> bool {
    let c = input[0] as f64 / 65535.0;
    let m = input[1] as f64 / 65535.0;
    let y = input[2] as f64 / 65535.0;
    let k = input[3] as f64 / 65535.0;

    let rgb = if k == 0.0 {
        [clip(1.0 - c), clip(1.0 - m), clip(1.0 - y)]
    } else if k == 1.0 {
        [0.0; 3]
    } else {
        [clip((1.0 - c) * (1.0 - k)), clip((1.0 - m) * (1.0 - k)), clip((1.0 - y) * (1.0 - k))]
    };

    let mut o = [0u8; 6];
    srgb2lab.apply(&dbl_bytes(&rgb), &mut o, 1);
    out[..3].copy_from_slice(&u16_from(&o));
    true
}

/// C: `CreateFakeCMYK`. A coarse CMYK v4.3 output profile (17-point CLUTs both ways), AToB1/2 and BToA1/2
/// linked to the perceptual tables. DON'T USE THIS PROFILE FOR ANYTHING BUT TESTING.
pub fn create_fake_cmyk(ctx: &Context, ink_limit: f64, use_above_rgb: bool) -> Result<Profile, String> {
    let hsrgb = if use_above_rgb { create_above_rgb(ctx)? } else { e(create_srgb_profile(ctx), "cmsCreate_sRGBProfile")? };
    let hlab = e(create_lab4_profile(ctx, None), "cmsCreateLab4Profile")?;
    let hlimit = e(create_ink_limiting_device_link(ctx, ColorSpaceSig::CMYK, ink_limit), "cmsCreateInkLimitingDeviceLink")?;

    let flags = FLAGS_NOOPTIMIZE | FLAGS_NOCACHE;
    let cmykfrm = PixelFormat(float_sh(1) | bytes_sh(0) | channels_sh(4));
    let lab2srgb = e(
        Transform::new(ctx, &hlab, TYPE_Lab_16, Some(&hsrgb), TYPE_RGB_DBL, INTENT_PERCEPTUAL, flags),
        "cmsCreateTransform Lab2sRGB",
    )?;
    let srgb2lab = e(
        Transform::new(ctx, &hsrgb, TYPE_RGB_DBL, Some(&hlab), TYPE_Lab_16, INTENT_PERCEPTUAL, flags),
        "cmsCreateTransform sRGB2Lab",
    )?;
    let ilimit = e(
        Transform::new(ctx, &hlimit, cmykfrm, None, TYPE_CMYK_16, INTENT_PERCEPTUAL, flags),
        "cmsCreateTransform ink limit",
    )?;
    drop((hlab, hsrgb, hlimit));

    let mut icc = Profile::placeholder(ctx);
    icc.set_version(4.3);
    icc.set_device_class(ProfileClassSig::OUTPUT);
    icc.set_color_space(ColorSpaceSig::CMYK);
    icc.set_pcs(ColorSpaceSig::LAB);

    // BToA0
    let mut btoa0 = e(Pipeline::new(3, 4), "cmsPipelineAlloc")?;
    let mut clut = e(Stage::alloc_clut_16bit(ctx, 17, 3, 4, None), "cmsStageAllocCLut16bit")?;
    let mut fwd = |i: &[u16], o: &mut [u16]| forward_sampler(&lab2srgb, &ilimit, i, o);
    if !clut.sample_clut_16bit(&mut fwd, 0) {
        return Err("cmsStageSampleCLut16bit (forward) failed".into());
    }
    e(btoa0.insert_stage(StageLoc::Begin, e(Stage::alloc_identity_curves(ctx, 3), "identity curves")?), "insert")?;
    e(btoa0.insert_stage(StageLoc::End, clut), "insert")?;
    e(btoa0.insert_stage(StageLoc::End, e(Stage::alloc_identity_curves(ctx, 4), "identity curves")?), "insert")?;
    e(icc.write_tag(TagSig::B_TO_A0, Some(TagValue::Lut(btoa0))), "cmsWriteTag BToA0")?;

    // AToB0
    let mut atob0 = e(Pipeline::new(4, 3), "cmsPipelineAlloc")?;
    let mut clut = e(Stage::alloc_clut_16bit(ctx, 17, 4, 3, None), "cmsStageAllocCLut16bit")?;
    let mut rev = |i: &[u16], o: &mut [u16]| reverse_sampler(&srgb2lab, i, o);
    if !clut.sample_clut_16bit(&mut rev, 0) {
        return Err("cmsStageSampleCLut16bit (reverse) failed".into());
    }
    e(atob0.insert_stage(StageLoc::Begin, e(Stage::alloc_identity_curves(ctx, 4), "identity curves")?), "insert")?;
    e(atob0.insert_stage(StageLoc::End, clut), "insert")?;
    e(atob0.insert_stage(StageLoc::End, e(Stage::alloc_identity_curves(ctx, 3), "identity curves")?), "insert")?;
    e(icc.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(atob0))), "cmsWriteTag AToB0")?;

    // C ignores the cmsLinkTag results; they cannot fail on a freshly written tag.
    let _ = icc.link_tag(TagSig::A_TO_B1, TagSig::A_TO_B0);
    let _ = icc.link_tag(TagSig::A_TO_B2, TagSig::A_TO_B0);
    let _ = icc.link_tag(TagSig::B_TO_A1, TagSig::B_TO_A0);
    let _ = icc.link_tag(TagSig::B_TO_A2, TagSig::B_TO_A0);
    Ok(icc)
}

/// Saves with a zero creation date (reproducible bytes).
pub fn save_bytes(p: &Profile) -> Result<Vec<u8>, String> {
    e(p.save_to_vec(&FixedClock(DateTime::default())), "cmsSaveProfileToFile")
}

/// C: `OneVirtual`. Save, close, reopen. The "file" is a `Vec<u8>`, which is returned.
pub fn one_virtual(h: &mut Harness, p: Result<Profile, String>, sub_test: &str) -> Result<Vec<u8>, String> {
    h.sub_test(sub_test);
    let p = p?;
    let bytes = save_bytes(&p)?;
    drop(p);
    e(Profile::open_mem(&h.ctx, &bytes), "cmsOpenProfileFromFile")?;
    Ok(bytes)
}

/// File names written by C `CreateTestProfiles`, in order, with the sub-test titles.
pub const TEST_PROFILE_FILES: [(&str, &str); 14] = [
    ("sRGB profile", "sRGBlcms2.icc"),
    ("aRGB profile", "aRGBlcms2.icc"),
    ("Gray profile", "graylcms2.icc"),
    ("Gray 3.0 profile", "gray3lcms2.icc"),
    ("Gray Lab profile", "glablcms2.icc"),
    ("Linearization profile", "linlcms2.icc"),
    ("Ink-limiting profile", "limitlcms2.icc"),
    ("Lab 2 identity profile", "labv2lcms2.icc"),
    ("Lab 4 identity profile", "labv4lcms2.icc"),
    ("XYZ identity profile", "xyzlcms2.icc"),
    ("NULL profile", "nullcms2.icc"),
    ("BCHS profile", "bchslcms2.icc"),
    ("Fake CMYK profile", "lcms2cmyk.icc"),
    ("Brightness", "brightness.icc"),
];

/// Every file C `RemoveTestProfiles` removes.
pub const REMOVED_FILES: [&str; 16] = [
    "sRGBlcms2.icc",
    "aRGBlcms2.icc",
    "graylcms2.icc",
    "gray3lcms2.icc",
    "linlcms2.icc",
    "limitlcms2.icc",
    "labv2lcms2.icc",
    "labv4lcms2.icc",
    "xyzlcms2.icc",
    "nullcms2.icc",
    "bchslcms2.icc",
    "lcms2cmyk.icc",
    "glablcms2.icc",
    "lcms2link.icc",
    "lcms2link2.icc",
    "brightness.icc",
];

/// C: `CreateTestProfiles`. Returns `(file name, saved bytes)` for the 14 built-in profiles, in C order.
pub fn create_test_profiles(h: &mut Harness) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    create_test_profiles_opt(h, true)
}

/// As `create_test_profiles`; with `with_cmyk == false` the fake CMYK entry is skipped (it needs
/// `cmsDetectBlackPoint`, which is a stub until unit bp-detect lands).
pub fn create_test_profiles_opt(h: &mut Harness, with_cmyk: bool) -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let ctx = h.ctx.clone();
    let mut out = Vec::new();
    let mut add = |h: &mut Harness, i: usize, p: Result<Profile, String>| -> TestResult {
        let (title, file) = TEST_PROFILE_FILES[i];
        let bytes = one_virtual(h, p, title)?;
        out.push((file, bytes));
        Ok(())
    };
    add(h, 0, e(create_srgb_profile(&ctx), "cmsCreate_sRGBProfileTHR"))?;
    add(h, 1, create_above_rgb(&ctx))?;
    add(h, 2, create_gray22(&ctx))?;
    add(h, 3, create_gray30(&ctx))?;
    add(h, 4, create_gray_lab(&ctx))?;
    add(h, 5, create_cmyk_device_link(&ctx))?;
    add(h, 6, e(create_ink_limiting_device_link(&ctx, ColorSpaceSig::CMYK, 150.0), "cmsCreateInkLimitingDeviceLinkTHR"))?;
    add(h, 7, e(create_lab2_profile(&ctx, None), "cmsCreateLab2ProfileTHR"))?;
    add(h, 8, e(create_lab4_profile(&ctx, None), "cmsCreateLab4ProfileTHR"))?;
    add(h, 9, e(create_xyz_profile(&ctx), "cmsCreateXYZProfileTHR"))?;
    add(h, 10, e(create_null_profile(&ctx), "cmsCreateNULLProfileTHR"))?;
    add(h, 11, e(create_bchsw_abstract_profile(&ctx, 17, 0.0, 0.0, 0.0, 0.0, 5000, 6000), "cmsCreateBCHSWabstractProfileTHR"))?;
    if with_cmyk {
        add(h, 12, create_fake_cmyk(&ctx, 300.0, false))?;
    }
    add(h, 13, e(create_bchsw_abstract_profile(&ctx, 17, 0.0, 1.2, 0.0, 3.0, 5000, 5000), "cmsCreateBCHSWabstractProfileTHR"))?;
    Ok(out)
}

/// C: `DumpToneCurve`. Builds the IT8 text (SAMPLE_ID, VALUE as `0x%x`) of the curve's 16-bit table; the
/// file variant writes these bytes to disk.
pub fn dump_tone_curve(ctx: &Context, gamma: &ToneCurve) -> Result<Vec<u8>, String> {
    let mut it8 = lcms_core::cgats::types::It8::new(ctx);
    let table = gamma.table16();
    it8.set_property_dbl(b"NUMBER_OF_FIELDS", 2.0);
    it8.set_property_dbl(b"NUMBER_OF_SETS", table.len() as f64);
    it8.set_data_format(0, Some(b"SAMPLE_ID"));
    it8.set_data_format(1, Some(b"VALUE"));
    for (i, v) in table.iter().enumerate() {
        it8.set_data_row_col(i as i32, 0, Some(format!("{i}").as_bytes()));
        it8.set_data_row_col(i as i32, 1, Some(format!("0x{v:x}").as_bytes()));
    }
    e(it8.save_to_vec(), "cmsIT8SaveToFile")
}
