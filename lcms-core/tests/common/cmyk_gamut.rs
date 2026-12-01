//! CMYK, black point and gamut boundary checks (unit `test-cmyk-gamut`). C: `testbed/testcms2.c`
//! 6942-7014 (`CheckBlackPoint`, `CheckOneTAC`, `CheckTAC`) and 7393-7526 (`CheckGBD`).
//! Each function returns `Err(reason)` where C returns 0.
use super::profiles::{create_fake_cmyk, save_bytes};
use super::{fixture, Harness, TestResult};
use lcms_core::format::{TYPE_Lab_DBL, TYPE_RGB_8};
use lcms_core::gbd::Gdb;
use lcms_core::gmt::detect::detect_tac;
use lcms_core::pcs::delta::lch_to_lab;
use lcms_core::pcs::lab::xyz_to_lab;
use lcms_core::profile::Profile;
use lcms_core::samp::detect::detect_destination_black_point;
use lcms_core::sig::{FLAGS_NOCACHE, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC};
use lcms_core::types::{CieLCh, CieLab};
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::create_lab4_profile;
use lcms_core::xform::Transform;

fn s<T, E: ToString>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

/// The five profile and intent pairs of `CheckBlackPoint`. The `lcms2cmyk.icc` file is the fake CMYK profile
/// (`CreateFakeCMYK(300, FALSE)`), which `CreateTestProfiles` writes.
pub const BLACK_POINT_CASES: [(&str, u32); 5] = [
    ("test5.icc", INTENT_RELATIVE_COLORIMETRIC),
    ("test1.icc", INTENT_RELATIVE_COLORIMETRIC),
    ("lcms2cmyk.icc", INTENT_RELATIVE_COLORIMETRIC),
    ("test2.icc", INTENT_RELATIVE_COLORIMETRIC),
    ("test1.icc", INTENT_PERCEPTUAL),
];

/// Profile bytes for a `BLACK_POINT_CASES` name.
pub fn black_point_profile_bytes(h: &Harness, name: &str) -> Result<Vec<u8>, String> {
    if name == "lcms2cmyk.icc" {
        save_bytes(&create_fake_cmyk(&h.ctx, 300.0, false)?)
    } else {
        Ok(fixture(name).to_vec())
    }
}

/// C: `CheckBlackPoint`. Smoke test in C (results discarded, always 1). Here the black points must also be
/// finite, since the Lab conversion of a NaN would hide a defect.
pub fn check_black_point(h: &mut Harness) -> TestResult {
    for (name, intent) in BLACK_POINT_CASES {
        let bytes = black_point_profile_bytes(h, name)?;
        let p = s(Profile::open_mem(&h.ctx, &bytes))?;
        let (_ok, black) = detect_destination_black_point(&p, intent, 0);
        let lab = xyz_to_lab(None, &black);
        if !(lab.L.is_finite() && lab.a.is_finite() && lab.b.is_finite()) {
            return Err(format!("{name}: non finite black point {black:?}"));
        }
    }
    Ok(())
}

/// C: `CheckOneTAC`. The profile goes through a memory round trip instead of `lcmstac.icc`.
pub fn check_one_tac(h: &mut Harness, ink_limit: f64) -> TestResult {
    let p = create_fake_cmyk(&h.ctx, ink_limit, true)?;
    let bytes = save_bytes(&p)?;
    let q = s(Profile::open_mem(&h.ctx, &bytes))?;
    let d = detect_tac(&q);
    if (d - ink_limit).abs() > 5.0 {
        return Err(format!("TAC {d} for ink limit {ink_limit}"));
    }
    Ok(())
}

/// C: `CheckTAC`.
pub fn check_tac(h: &mut Harness) -> TestResult {
    for limit in [180.0, 220.0, 286.0, 310.0, 330.0] {
        check_one_tac(h, limit)?;
    }
    Ok(())
}

/// C: `CheckGBD`.
pub fn check_gbd(h: &mut Harness) -> TestResult {
    let mut g = Gdb::new();

    h.sub_test("Filling RAW gamut");
    for l in (0..=100).step_by(10) {
        for a in (-128..=128).step_by(5) {
            for b in (-128..=128).step_by(5) {
                let lab = CieLab { L: l as f64, a: a as f64, b: b as f64 };
                s(g.add_point(&lab))?;
            }
        }
    }

    h.sub_test("computing Lab gamut");
    s(g.compute())?;

    h.sub_test("checking Lab gamut");
    for l in (10..=90).step_by(25) {
        for a in (-120..=120).step_by(25) {
            for b in (-120..=120).step_by(25) {
                let lab = CieLab { L: l as f64, a: a as f64, b: b as f64 };
                if !g.check_point(&lab) {
                    return Err(format!("Lab ({l}, {a}, {b}) outside the full Lab gamut"));
                }
            }
        }
    }

    h.sub_test("checking sRGB gamut");
    let mut g = Gdb::new();
    let srgb = s(create_srgb_profile(&h.ctx))?;
    let lab_p = s(create_lab4_profile(&h.ctx, None))?;
    let x = s(Transform::new(
        &h.ctx, &srgb, TYPE_RGB_8, Some(&lab_p), TYPE_Lab_DBL, INTENT_RELATIVE_COLORIMETRIC, FLAGS_NOCACHE,
    ))?;
    let to_lab = |rgb: [u8; 3]| -> CieLab {
        let mut out = [0u8; 24];
        x.apply(&rgb, &mut out, 1);
        let f = |i: usize| f64::from_ne_bytes(out[i..i + 8].try_into().unwrap());
        CieLab { L: f(0), a: f(8), b: f(16) }
    };

    for r in (0..256u32).step_by(5) {
        for gg in (0..256u32).step_by(5) {
            for b in (0..256u32).step_by(5) {
                s(g.add_point(&to_lab([r as u8, gg as u8, b as u8])))?;
            }
        }
    }
    s(g.compute())?;

    for r in (10..200u32).step_by(10) {
        for gg in (10..200u32).step_by(10) {
            for b in (10..200u32).step_by(10) {
                let lab = to_lab([r as u8, gg as u8, b as u8]);
                if !g.check_point(&lab) {
                    return Err(format!("sRGB ({r}, {gg}, {b}) outside the sRGB gamut"));
                }
            }
        }
    }

    h.sub_test("checking LCh chroma ring");
    let mut g = Gdb::new();
    for hue in 0..360 {
        let lab = lch_to_lab(&CieLCh { L: 70.0, C: 60.0, h: hue as f64 });
        s(g.add_point(&lab))?;
    }
    s(g.compute())?;
    Ok(())
}
