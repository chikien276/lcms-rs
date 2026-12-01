//! Builders shared by the float transform and curve checks (unit `test-float-xform-curves`).
//! C: `testbed/testcms2.c` lines 7607-7646 (`IdentityMatrixProfile`) and 8769-8788 (`createRgbGamma`).
//! Self-contained (only `lcms_core`), so the differential test can include it with `#[path]`.
#![allow(dead_code)]

use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig, INTENT_RELATIVE_COLORIMETRIC};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyY, CieXyYTriple};
use lcms_core::virt::rgb::create_rgb_profile;
use lcms_core::wtpnt::d50_xyz;

/// C: `TYPE_XYZA_FLT` (local macro of `CheckFloatXYZ`).
pub const TYPE_XYZA_FLT: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_XYZ) | extra_sh(1) | channels_sh(3) | bytes_sh(4));
/// C: `TYPE_LABA_F32` (local macro of `Check_OkLab2`).
pub const TYPE_LABA_F32: PixelFormat =
    PixelFormat(float_sh(1) | colorspace_sh(PT_MCH3) | extra_sh(1) | channels_sh(3) | bytes_sh(4));

fn e<T, E: core::fmt::Display>(r: Result<T, E>, what: &str) -> Result<T, String> {
    r.map_err(|x| format!("{what}: {x}"))
}

/// C: `IdentityMatrixProfile`. V4.3 color-space profile with identity-matrix DToB1 / BToD1 MPEs.
pub fn identity_matrix_profile(ctx: &Context, data_space: ColorSpaceSig) -> Result<Profile, String> {
    let mut p = Profile::placeholder(ctx);
    p.set_version(4.3);
    p.set_device_class(ProfileClassSig::COLOR_SPACE);
    p.set_color_space(data_space);
    p.set_pcs(ColorSpaceSig::XYZ);
    p.set_header_rendering_intent(INTENT_RELATIVE_COLORIMETRIC);
    e(p.write_tag(TagSig::MEDIA_WHITE_POINT, Some(TagValue::Xyz(d50_xyz()))), "write wtpt")?;

    let identity = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    let zero = [0.0f64; 3];
    for sig in [TagSig::D_TO_B1, TagSig::B_TO_D1] {
        let mut pl = e(Pipeline::new(3, 3), "pipeline alloc")?;
        let st = e(Stage::alloc_matrix(3, 3, &identity, Some(&zero)), "alloc matrix")?;
        e(pl.insert_stage(StageLoc::End, st), "insert stage")?;
        e(p.write_tag(sig, Some(TagValue::Lut(pl))), "write MPE")?;
    }
    Ok(p)
}

/// C: `createRgbGamma`. D65 + Rec709 primaries with gamma `g`.
pub fn create_rgb_gamma(ctx: &Context, g: f64) -> Result<Profile, String> {
    let d65 = CieXyY { x: 0.3127, y: 0.3290, Y: 1.0 };
    let prim = CieXyYTriple {
        Red: CieXyY { x: 0.6400, y: 0.3300, Y: 1.0 },
        Green: CieXyY { x: 0.3000, y: 0.6000, Y: 1.0 },
        Blue: CieXyY { x: 0.1500, y: 0.0600, Y: 1.0 },
    };
    let gamma = e(ToneCurve::build_gamma(ctx, g), "cmsBuildGamma")?;
    e(create_rgb_profile(ctx, Some(&d65), Some(&prim), Some([&gamma, &gamma, &gamma])), "cmsCreateRGBProfile")
}

/// C: `StraightLine`.
pub fn straight_line(x: f32) -> f32 {
    (0.1 + 0.9 * x as f64) as f32
}

pub const K_NUM_POINTS: usize = 10;

/// C: `CheckFloatSamples` curve.
pub fn float_samples_curve(ctx: &Context) -> Result<ToneCurve, String> {
    let y: Vec<f32> = (0..K_NUM_POINTS).map(|i| straight_line(i as f32 / (K_NUM_POINTS - 1) as f32)).collect();
    e(ToneCurve::build_tabulated_f32(ctx, &y), "cmsBuildTabulatedToneCurveFloat")
}

/// C: `CheckFloatSegments` curve. `0.9f` etc. are f32 literals promoted to double.
pub fn float_segments_curve(ctx: &Context) -> Result<ToneCurve, String> {
    use lcms_core::gamma::CurveSegment;
    let mut p = [0.0f64; 10];
    p[0] = 1.0f32 as f64;
    p[1] = 0.9f32 as f64;
    p[2] = 0.0f32 as f64;
    p[3] = 0.1f32 as f64;
    p[4] = 0.0f32 as f64;
    let y: Vec<f32> = (0..K_NUM_POINTS)
        .map(|i| {
            let x = (0.1 + (i as f32 / (K_NUM_POINTS - 1) as f32) as f64 * (0.9 - 0.1)) as f32;
            straight_line(x)
        })
        .collect();
    let segs = [
        CurveSegment::Parametric { x0: -1e22f32, x1: 0.1f32, ty: 6, params: p },
        CurveSegment::Sampled { x0: 0.1f32, x1: 0.9f32, points: y },
        CurveSegment::Parametric { x0: 0.9f32, x1: 1e22f32, ty: 6, params: p },
    ];
    e(ToneCurve::build_segmented(ctx, &segs), "cmsBuildSegmentedToneCurve")
}

/// C: `CheckParametricRec709` curve (type 5).
pub fn rec709_curve(ctx: &Context) -> Result<ToneCurve, String> {
    let params = [0.45, libm::pow(1.099, 1.0 / 0.45), 0.0, 4.5, 0.018, -0.099, 0.0];
    e(ToneCurve::build_parametric(ctx, 5, &params), "cmsBuildParametricToneCurve")
}

/// C: `Rec709`.
pub fn rec709(l: f64) -> f64 {
    if l < 0.018 {
        4.5 * l
    } else {
        let a = 1.099 * libm::pow(l, 0.45);
        a - 0.099
    }
}
