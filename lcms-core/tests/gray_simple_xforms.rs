//! Testbed port of the simple transform checks (unit `test-gray-simple-xforms`). C: `testbed/testcms2.c`
//! 6856-6940, 7243-7391, 8056-8111, 8248-8295, 8510-8544, 9019-9070. The bodies are in
//! `common/gray_simple_xforms.rs`. Bit-exact comparison with C is in
//! `lcms-diff/tests/testbed_gray_simple_xforms.rs`.
mod common;

use common::gray_simple_xforms::*;
use common::profiles::{create_above_rgb, create_gray22};
use common::*;
use lcms_core::format::*;
use lcms_core::sig::{FLAGS_GAMUTCHECK, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC};
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::{create_lab4_profile, create_null_profile};
use lcms_core::xform::Transform;

#[test]
fn gray_input_known_values() {
    check("Gray input profile", check_input_gray);
}

#[test]
fn gray_lab_input_known_values() {
    check("Gray Lab input profile", check_lab_input_gray);
}

#[test]
fn gray_output_known_values() {
    check("Gray output profile", check_output_gray);
}

#[test]
fn gray_lab_output_grid() {
    check("Gray Lab output profile", check_lab_output_gray);
}

#[test]
fn proofing_float_identity() {
    check("Matrix-shaper proofing transform (float)", check_proofing_xform_float);
}

#[test]
fn proofing_16bit_identity() {
    check("Matrix-shaper proofing transform (16 bits)", check_proofing_xform16);
}

#[test]
fn gamut_check_identity() {
    check("Gamut check", check_gamut_check);
}

#[test]
fn deciding_curve_types_v4_gamma() {
    check("Deciding curve types", check_v4gamma);
}

#[test]
fn null_transform_on_floats() {
    check("Null transform on floats", check_float_null_xform);
}

#[test]
fn set_free_a_tag() {
    check("Set free a tag", check_remove_tag);
}

#[test]
fn planar_8_optimization() {
    check("Planar 8 optimization", check_planar8opt);
}

#[test]
fn planar_float_to_int16() {
    check("Planar float to int16", check_planar_float2int);
}

#[test]
fn proofing_intersection() {
    check("Proofing intersection", check_proofing_intersection);
}

#[test]
fn gamut_check_on_floats() {
    check("Gamut check on floats", check_gamut_check_floats);
}

// Port additions (not in C): negative cases, so that the helpers can fail as well as pass.

#[test]
fn check_gray_rejects_wrong_lightness() {
    let mut h = Harness::new();
    let gray = create_gray22(&h.ctx).unwrap();
    let lab = create_lab4_profile(&h.ctx, None).unwrap();
    let x = Transform::new(&h.ctx, &gray, TYPE_GRAY_8, Some(&lab), TYPE_Lab_DBL, INTENT_RELATIVE_COLORIMETRIC, 0)
        .unwrap();
    assert!(check_gray(&mut h, &x, 125, 52.768).is_ok());
    assert!(check_gray(&mut h, &x, 125, 60.0).is_err());
}

#[test]
fn check_out_gray_rejects_wrong_value() {
    let mut h = Harness::new();
    let gray = create_gray22(&h.ctx).unwrap();
    let lab = create_lab4_profile(&h.ctx, None).unwrap();
    let x = Transform::new(&h.ctx, &lab, TYPE_Lab_DBL, Some(&gray), TYPE_GRAY_8, INTENT_RELATIVE_COLORIMETRIC, 0)
        .unwrap();
    assert!(check_out_gray(&mut h, &x, 50.0, 118).is_ok());
    assert!(check_out_gray(&mut h, &x, 50.0, 200).is_err());
}

#[test]
fn gamut_check_floats_wrong_alarm_is_not_0x0f() {
    // Port addition: with a different alarm code the out-of-gamut sample must not be 0x0f.
    let h = Harness::new();
    let lab = create_lab4_profile(&h.ctx, None).unwrap();
    let null = create_null_profile(&h.ctx).unwrap();
    let srgb = create_srgb_profile(&h.ctx).unwrap();
    let x = Transform::new_proofing(
        &h.ctx,
        &lab,
        TYPE_Lab_DBL,
        &null,
        TYPE_GRAY_8,
        &srgb,
        INTENT_RELATIVE_COLORIMETRIC,
        INTENT_RELATIVE_COLORIMETRIC,
        FLAGS_GAMUTCHECK,
    )
    .unwrap();
    h.ctx.set_alarm_codes(&[0x7F00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let mut lab_in = [0u8; 24];
    lab_in[0..8].copy_from_slice(&50.0f64.to_ne_bytes());
    lab_in[8..16].copy_from_slice(&(-125.0f64).to_ne_bytes());
    lab_in[16..24].copy_from_slice(&125.0f64.to_ne_bytes());
    let mut gamut = [0u8; 1];
    x.apply(&lab_in, &mut gamut, 1);
    assert_ne!(gamut[0], 0x0f);
}

#[test]
fn planar_8_output_matches_interleaved() {
    // Port addition: the planar 8-bit transform gives the same samples as the interleaved one.
    let h = Harness::new();
    let above = create_above_rgb(&h.ctx).unwrap();
    let srgb = create_srgb_profile(&h.ctx).unwrap();
    let planar = Transform::new(&h.ctx, &srgb, TYPE_RGB_8_PLANAR, Some(&above), TYPE_RGB_8_PLANAR, INTENT_PERCEPTUAL, 0)
        .unwrap();
    let chunky = Transform::new(&h.ctx, &srgb, TYPE_RGB_8, Some(&above), TYPE_RGB_8, INTENT_PERCEPTUAL, 0).unwrap();
    let n = 16usize;
    let planes: Vec<u8> = (0..3 * n).map(|i| (i as u32).wrapping_mul(37).wrapping_add(11) as u8).collect();
    let mut inter = vec![0u8; 3 * n];
    for p in 0..n {
        for c in 0..3 {
            inter[3 * p + c] = planes[c * n + p];
        }
    }
    let mut out_planar = vec![0u8; 3 * n];
    let mut out_inter = vec![0u8; 3 * n];
    planar.apply(&planes, &mut out_planar, n as u32);
    chunky.apply(&inter, &mut out_inter, n as u32);
    for p in 0..n {
        for c in 0..3 {
            assert_eq!(out_planar[c * n + p], out_inter[3 * p + c], "pixel {p} channel {c}");
        }
    }
}
