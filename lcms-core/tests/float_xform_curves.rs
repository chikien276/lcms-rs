//! Testbed port: float transforms, float / parametric curves, OkLab and gamma detection
//! (unit `test-float-xform-curves`). C: `testbed/testcms2.c` lines 7607-7961 and 8685-8812
//! (`IdentityMatrixProfile`, `CheckFloatXYZ`, `ChecksRGB2LabFLT`, `Rec709`, `CheckParametricRec709`,
//! `StraightLine`, `TestCurve`, `CheckFloatSamples`, `CheckFloatSegments`, `Check_OkLab`, `Check_OkLab2`,
//! `createRgbGamma`, `CheckGammaSpaceDetection`). Bit-exact comparison against C is in
//! `lcms-diff/tests/testbed_float_xform_curves.rs`.
mod common;

use common::float_xform::*;
use common::*;
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::gmt::detect::detect_rgb_profile_gamma;
use lcms_core::sig::{
    ColorSpaceSig, FLAGS_COPY_ALPHA, FLAGS_NOCACHE, FLAGS_NOOPTIMIZE, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC,
};
use lcms_core::virt::oklab::create_oklab_profile;
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::{create_lab4_profile, create_xyz_profile};
use lcms_core::xform::Transform;

fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}
fn to_f32(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(|c| f32::from_ne_bytes(c.try_into().unwrap())).collect()
}
fn f64s(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}
fn to_f64(b: &[u8]) -> Vec<f64> {
    b.chunks_exact(8).map(|c| f64::from_ne_bytes(c.try_into().unwrap())).collect()
}

fn run_f32(x: &Transform, input: &[f32], n_out: usize) -> Vec<f32> {
    let mut out = vec![0u8; n_out * 4];
    x.apply(&f32s(input), &mut out, 1);
    to_f32(&out)
}

/// C: `CheckFloatXYZ`.
#[test]
fn float_xyz() {
    check("Float XYZ transforms", |h| {
        let xyz = create_xyz_profile(&h.ctx).map_err(|e| e.to_string())?;
        let input = [1.0f32, 1.0, 1.0, 0.5];
        let mk = |h: &Harness, cs, a, b, c, d, fl| -> Result<Transform, String> {
            let (p, q) = (identity_matrix_profile(&h.ctx, cs)?, &xyz);
            let r = if a { Transform::new(&h.ctx, &p, b, Some(q), c, INTENT_RELATIVE_COLORIMETRIC, fl) }
                else { let _ = d; Transform::new(&h.ctx, q, b, Some(&p), c, INTENT_RELATIVE_COLORIMETRIC, fl) };
            r.map_err(|e| e.to_string())
        };
        // (profile space, profile is input, in fmt, out fmt, title, flags, channels checked)
        let cases: [(ColorSpaceSig, bool, PixelFormat, PixelFormat, &str, u32, usize); 4] = [
            (ColorSpaceSig::RGB, true, TYPE_RGB_FLT, TYPE_XYZ_FLT, "Float RGB->XYZ", 0, 3),
            (ColorSpaceSig::XYZ, true, TYPE_XYZ_FLT, TYPE_XYZ_FLT, "Float XYZ->XYZ", 0, 3),
            (ColorSpaceSig::XYZ, true, TYPE_XYZA_FLT, TYPE_XYZA_FLT, "Float XYZA->XYZA", FLAGS_COPY_ALPHA, 4),
            (ColorSpaceSig::RGB, false, TYPE_XYZ_FLT, TYPE_RGB_FLT, "Float XYZ->RGB", 0, 3),
        ];
        for (cs, is_in, fi, fo, title, fl, nchk) in cases {
            let x = mk(h, cs, is_in, fi, fo, 0, fl)?;
            let out = run_f32(&x, &input, 4);
            for i in 0..nchk {
                h.is_good_val(title, input[i] as f64, out[i] as f64, FLOAT_PRECISSION)?;
            }
        }
        // Now the optimizer should remove a stage
        let p = identity_matrix_profile(&h.ctx, ColorSpaceSig::RGB)?;
        let x = Transform::new(&h.ctx, &p, TYPE_RGB_FLT, Some(&p), TYPE_RGB_FLT, INTENT_RELATIVE_COLORIMETRIC, 0)
            .map_err(|e| e.to_string())?;
        let out = run_f32(&x, &input, 4);
        for i in 0..3 {
            h.is_good_val("Float RGB->RGB", input[i] as f64, out[i] as f64, FLOAT_PRECISSION)?;
        }
        Ok(())
    });
}

/// C: `ChecksRGB2LabFLT`.
#[test]
fn srgb_to_lab_flt() {
    check("RGB->Lab->RGB with alpha on FLT", |h| {
        let srgb = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
        let lab = create_lab4_profile(&h.ctx, None).map_err(|e| e.to_string())?;
        let fl = FLAGS_NOCACHE | FLAGS_NOOPTIMIZE;
        let x1 = Transform::new(&h.ctx, &srgb, TYPE_RGBA_FLT, Some(&lab), TYPE_LabA_FLT, INTENT_PERCEPTUAL, fl)
            .map_err(|e| e.to_string())?;
        let x2 = Transform::new(&h.ctx, &lab, TYPE_LabA_FLT, Some(&srgb), TYPE_RGBA_FLT, INTENT_PERCEPTUAL, fl)
            .map_err(|e| e.to_string())?;
        for i in 0..=100 {
            let v = i as f32 / 100.0;
            let rgba1 = [v, v, v, 0.0];
            let laba = run_f32(&x1, &rgba1, 4);
            let rgba2 = run_f32(&x2, &laba, 4);
            for c in 0..3 {
                h.is_good_val("Float RGB->RGB", rgba1[c] as f64, rgba2[c] as f64, FLOAT_PRECISSION)?;
            }
        }
        Ok(())
    });
}

/// C: `CheckParametricRec709`.
#[test]
fn parametric_rec709() {
    check("Parametric curve on Rec709", |h| {
        let t = rec709_curve(&h.ctx)?;
        for i in 0..256 {
            let n = i as f32 / 255.0f32;
            let f1 = libm::floor(255.0 * t.eval_f32(n) as f64 + 0.5) as u16;
            let f2 = libm::floor(255.0 * rec709(i as f64 / 255.0) + 0.5) as u16;
            if f1 != f2 {
                return Err(format!("i={i}: {f1} != {f2}"));
            }
        }
        Ok(())
    });
}

/// C: `TestCurve`. Unlike C, a failing point fails immediately (C keeps going and returns 0 at the end).
fn test_curve(h: &mut Harness, label: &str, curve: &ToneCurve) -> TestResult {
    for i in 0..K_NUM_POINTS * 3 {
        let x = i as f32 / (K_NUM_POINTS * 3 - 1) as f32;
        let expected = straight_line(x);
        let out = curve.eval_f32(x);
        h.is_good_val(label, expected as f64, out as f64, FLOAT_PRECISSION)?;
    }
    Ok(())
}

/// C: `CheckFloatSamples`.
#[test]
fn float_samples() {
    check("Floating Point sampled curve with non-zero start", |h| {
        let c = float_samples_curve(&h.ctx)?;
        test_curve(h, "Float Samples", &c)
    });
}

/// C: `CheckFloatSegments`.
#[test]
fn float_segments() {
    check("Floating Point segmented curve with short sampled segment", |h| {
        let c = float_segments_curve(&h.ctx)?;
        test_curve(h, "Float Segmented Curve", &c)
    });
}

/// C: `Check_OkLab`. Smoke in C (always 1); here the in-gamut points (D50, last) must also round trip to 1e-4.
#[test]
fn oklab() {
    check("OkLab color space", |h| {
        let ok = create_oklab_profile(&h.ctx).map_err(|e| e.to_string())?;
        let xyz = create_xyz_profile(&h.ctx).map_err(|e| e.to_string())?;
        let x = Transform::new(&h.ctx, &xyz, TYPE_XYZ_DBL, Some(&ok), TYPE_OKLAB_DBL, INTENT_RELATIVE_COLORIMETRIC, 0)
            .map_err(|e| e.to_string())?;
        let x2 = Transform::new(&h.ctx, &ok, TYPE_OKLAB_DBL, Some(&xyz), TYPE_XYZ_DBL, INTENT_RELATIVE_COLORIMETRIC, 0)
            .map_err(|e| e.to_string())?;
        let pts = [
            [0.9642, 1.0, 0.8249],
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [0.143046, 0.060610, 0.713913],
        ];
        for (n, p) in pts.into_iter().enumerate() {
            let mut lab = vec![0u8; 24];
            x.apply(&f64s(&p), &mut lab, 1);
            let mut back = vec![0u8; 24];
            x2.apply(&lab, &mut back, 1);
            let b = to_f64(&back);
            // Only D50 white and the last point are in gamut; the primaries are clipped (same in C, see diff test).
            if n != 0 && n != 4 {
                continue;
            }
            for i in 0..3 {
                h.is_good_val("OkLab round trip", p[i], b[i], 1e-4)?;
            }
        }
        Ok(())
    });
}

/// C: `Check_OkLab2`.
#[test]
fn oklab2() {
    check("OkLab color space (2)", |h| {
        let lab = create_oklab_profile(&h.ctx).map_err(|e| e.to_string())?;
        let rgb = create_srgb_profile(&h.ctx).map_err(|e| e.to_string())?;
        let back = Transform::new(&h.ctx, &lab, TYPE_LABA_F32, Some(&rgb), TYPE_RGB_16, INTENT_RELATIVE_COLORIMETRIC, 0)
            .map_err(|e| e.to_string())?;
        let forth = Transform::new(&h.ctx, &rgb, TYPE_RGB_16, Some(&lab), TYPE_LABA_F32, INTENT_RELATIVE_COLORIMETRIC, 0)
            .map_err(|e| e.to_string())?;
        let src: Vec<u8> = [0u16, 0, 65535].iter().flat_map(|v| v.to_ne_bytes()).collect();
        let mut l = vec![0u8; 16];
        forth.apply(&src, &mut l, 1);
        let mut out = vec![0u8; 6];
        back.apply(&l, &mut out, 1);
        let r: Vec<u16> = out.chunks_exact(2).map(|c| u16::from_ne_bytes([c[0], c[1]])).collect();
        if r != [0, 0, 65535] {
            return Err(format!("round trip gave {r:?}"));
        }
        Ok(())
    });
}

/// C: `CheckGammaSpaceDetection`. The loop variable accumulates `+= 0.1` exactly as in C.
#[test]
fn gamma_space_detection() {
    check("Gamma space detection", |h| {
        let mut i = 0.5f64;
        while i < 3.0 {
            let p = create_rgb_gamma(&h.ctx, i)?;
            let gamma = detect_rgb_profile_gamma(&p, 0.01);
            if (gamma - i).abs() > 0.1 {
                return Err(format!("Failed profile gamma detection of {i:.6} (got {gamma:.6})"));
            }
            i += 0.1;
        }
        Ok(())
    });
}
