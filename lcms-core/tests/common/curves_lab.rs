//! Testbed curves-only and Lab checks (unit `test-curves-lab`). C: `testbed/testcms2.c` lines 6076-6395.
//!
//! `CheckStoredIdentities` writes `abstractv2.icc` / `abstractv4.icc` in C. Here the profiles are saved
//! to memory and reopened with `Profile::open_mem` (PLAN testing notes); no file is created.
//! `MaxDE` (a C global, reset only by `CheckSeveralLab`) is carried by [`LabState`].
use super::{Harness, TestResult};
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::pcs::delta::delta_e;
use lcms_core::pcs::lab::float_to_lab_encoded;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC};
use lcms_core::types::{CieLab, DateTime};
use lcms_core::virt::devicelink::transform_to_device_link;
use lcms_core::virt::simple::{create_lab2_profile, create_lab4_profile, create_linearization_device_link};
use lcms_core::xform::Transform;
use super::xform_helpers::*;

fn e<T, E: core::fmt::Display>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|x| x.to_string())
}

/// C: `CheckCurvesOnlyTransforms`.
pub fn check_curves_only_transforms(h: &mut Harness) -> TestResult {
    let c1 = e(ToneCurve::build_gamma(&h.ctx, 2.2))?;
    let c2 = e(ToneCurve::build_gamma(&h.ctx, 1.0 / 2.2))?;
    let c3 = e(ToneCurve::build_gamma(&h.ctx, 4.84))?;
    let h1 = e(create_linearization_device_link(&h.ctx, ColorSpaceSig::GRAY, core::slice::from_ref(&c1)))?;
    let h2 = e(create_linearization_device_link(&h.ctx, ColorSpaceSig::GRAY, core::slice::from_ref(&c2)))?;
    let h3 = e(create_linearization_device_link(&h.ctx, ColorSpaceSig::GRAY, core::slice::from_ref(&c3)))?;
    let p = INTENT_PERCEPTUAL;

    h.sub_test("Gray float optimizeable transform");
    let x = e(Transform::new(&h.ctx, &h1, TYPE_GRAY_FLT, Some(&h2), TYPE_GRAY_FLT, p, 0))?;
    check_float_linear(h, &x, 1)?;

    h.sub_test("Gray 8 optimizeable transform");
    let x = e(Transform::new(&h.ctx, &h1, TYPE_GRAY_8, Some(&h2), TYPE_GRAY_8, p, 0))?;
    check_8bit_linear(&x, 1)?;

    h.sub_test("Gray 16 optimizeable transform");
    let x = e(Transform::new(&h.ctx, &h1, TYPE_GRAY_16, Some(&h2), TYPE_GRAY_16, p, 0))?;
    check_16bit_linear(&x, 1)?;

    h.sub_test("Gray float non-optimizeable transform");
    let x1 = e(Transform::new(&h.ctx, &h1, TYPE_GRAY_FLT, Some(&h1), TYPE_GRAY_FLT, p, 0))?;
    let x2 = e(Transform::new(&h.ctx, &h3, TYPE_GRAY_FLT, None, TYPE_GRAY_FLT, p, 0))?;
    compare_float(h, &x1, &x2, 1)?;

    h.sub_test("Gray 8 non-optimizeable transform");
    let x1 = e(Transform::new(&h.ctx, &h1, TYPE_GRAY_8, Some(&h1), TYPE_GRAY_8, p, 0))?;
    let x2 = e(Transform::new(&h.ctx, &h3, TYPE_GRAY_8, None, TYPE_GRAY_8, p, 0))?;
    compare_8bit(&x1, &x2, 1)?;

    h.sub_test("Gray 16 non-optimizeable transform");
    let x1 = e(Transform::new(&h.ctx, &h1, TYPE_GRAY_16, Some(&h1), TYPE_GRAY_16, p, 0))?;
    let x2 = e(Transform::new(&h.ctx, &h3, TYPE_GRAY_16, None, TYPE_GRAY_16, p, 0))?;
    compare_16bit(&x1, &x2, 1)
}

fn lab_bytes(l: &CieLab) -> [u8; 24] {
    let mut b = [0u8; 24];
    b[0..8].copy_from_slice(&l.L.to_ne_bytes());
    b[8..16].copy_from_slice(&l.a.to_ne_bytes());
    b[16..24].copy_from_slice(&l.b.to_ne_bytes());
    b
}

fn lab_from(b: &[u8; 24]) -> CieLab {
    let f = |i: usize| f64::from_ne_bytes(b[i..i + 8].try_into().unwrap());
    CieLab { L: f(0), a: f(8), b: f(16) }
}

/// Runs a Lab_DBL -> Lab_DBL transform on one value.
fn do_lab(x: &Transform, l: &CieLab) -> CieLab {
    let mut out = [0u8; 24];
    x.apply(&lab_bytes(l), &mut out, 1);
    lab_from(&out)
}

/// C: `CheckOneLab`, with the `MaxDE` global in `max_de`.
pub fn check_one_lab(x: &Transform, max_de: &mut f64, l: f64, a: f64, b: f64) -> TestResult {
    let inp = CieLab { L: l, a, b };
    let out = do_lab(x, &inp);
    let de = delta_e(&inp, &out);
    if de > *max_de {
        *max_de = de;
    }
    if *max_de > 0.003 {
        return Err(format!(
            "dE={:.6} Lab1=({:.6}, {:.6}, {:.6})\n\tLab2=({:.6} {:.6} {:.6})",
            *max_de, inp.L, inp.a, inp.b, out.L, out.a, out.b
        ));
    }
    Ok(())
}

/// C: `CheckSeveralLab`. Resets `MaxDE`; returns it through `max_de`.
pub fn check_several_lab(x: &Transform, max_de: &mut f64) -> TestResult {
    *max_de = 0.0;
    for l in (0..65536).step_by(1311) {
        for a in (0..65536).step_by(1232) {
            for b in (0..65536).step_by(1111) {
                check_one_lab(x, max_de, (l as f64 * 100.0) / 65535.0, (a as f64 / 257.0) - 128.0, (b as f64 / 257.0) - 128.0)?;
            }
        }
    }
    Ok(())
}

/// C: `OneTrivialLab`.
pub fn one_trivial_lab(h: &mut Harness, lab1: Profile, lab2: Profile, txt: &str) -> TestResult {
    h.sub_test(txt);
    let x = e(Transform::new(&h.ctx, &lab1, TYPE_Lab_DBL, Some(&lab2), TYPE_Lab_DBL, INTENT_RELATIVE_COLORIMETRIC, 0))?;
    let mut de = 0.0;
    check_several_lab(&x, &mut de)
}

/// C: `CheckFloatLabTransforms`.
pub fn check_float_lab_transforms(h: &mut Harness) -> TestResult {
    let ctx = h.ctx.clone();
    one_trivial_lab(h, e(create_lab4_profile(&ctx, None))?, e(create_lab4_profile(&ctx, None))?, "Lab4/Lab4")?;
    one_trivial_lab(h, e(create_lab2_profile(&ctx, None))?, e(create_lab2_profile(&ctx, None))?, "Lab2/Lab2")?;
    one_trivial_lab(h, e(create_lab4_profile(&ctx, None))?, e(create_lab2_profile(&ctx, None))?, "Lab4/Lab2")?;
    one_trivial_lab(h, e(create_lab2_profile(&ctx, None))?, e(create_lab4_profile(&ctx, None))?, "Lab2/Lab4")
}

fn words(w: [u16; 3]) -> [u8; 6] {
    let mut b = [0u8; 6];
    for i in 0..3 {
        b[2 * i..2 * i + 2].copy_from_slice(&w[i].to_ne_bytes());
    }
    b
}

fn unwords(b: &[u8; 6]) -> [u16; 3] {
    [0, 1, 2].map(|i| u16::from_ne_bytes([b[2 * i], b[2 * i + 1]]))
}

/// C: `CheckEncodedLabTransforms`. C returns 0 without `Fail()` text; the `Err` strings name the failing line.
pub fn check_encoded_lab_transforms(h: &mut Harness) -> TestResult {
    let ctx = h.ctx.clone();
    let rel = INTENT_RELATIVE_COLORIMETRIC;
    let white = CieLab { L: 100.0, a: 0.0, b: 0.0 };
    let color = CieLab { L: 7.11070, a: -76.0, b: 26.0 };
    let l4 = || e(create_lab4_profile(&ctx, None));
    let l2 = || e(create_lab2_profile(&ctx, None));
    let dbl = |x: &Transform, inp: &[u8]| {
        let mut o = [0u8; 24];
        x.apply(inp, &mut o, 1);
        lab_from(&o)
    };

    let x = e(Transform::new(&ctx, &l4()?, TYPE_Lab_16, Some(&l4()?), TYPE_Lab_DBL, rel, 0))?;
    let lab = dbl(&x, &words([0xFFFF, 0x8080, 0x8080]));
    if delta_e(&lab, &white) > 0.0001 {
        return Err("Lab_16 white".into());
    }
    let inp = [0x1234u16, 0x3434, 0x9A9A];
    let lab = dbl(&x, &words(inp));
    if float_to_lab_encoded(&lab) != inp {
        return Err("Lab_16 re-encode mismatch".into());
    }
    if delta_e(&lab, &color) > 0.0001 {
        return Err("Lab_16 color".into());
    }

    let x = e(Transform::new(&ctx, &l2()?, TYPE_LabV2_16, Some(&l4()?), TYPE_Lab_DBL, rel, 0))?;
    let lab = dbl(&x, &words([0xFF00, 0x8000, 0x8000]));
    if delta_e(&lab, &white) > 0.0001 {
        return Err("LabV2_16 white".into());
    }

    let x = e(Transform::new(&ctx, &l4()?, TYPE_Lab_DBL, Some(&l2()?), TYPE_LabV2_16, rel, 0))?;
    let mut o = [0u8; 6];
    x.apply(&lab_bytes(&white), &mut o, 1);
    if unwords(&o) != [0xFF00, 0x8000, 0x8000] {
        return Err("Lab_DBL -> LabV2_16".into());
    }

    let x = e(Transform::new(&ctx, &l4()?, TYPE_Lab_DBL, Some(&l4()?), TYPE_Lab_16, rel, 0))?;
    let mut o = [0u8; 6];
    x.apply(&lab_bytes(&white), &mut o, 1);
    if unwords(&o) != [0xFFFF, 0x8080, 0x8080] {
        return Err("Lab_DBL -> Lab_16".into());
    }
    Ok(())
}

/// C: `CheckStoredIdentities`. Files replaced by in-memory save / reopen.
pub fn check_stored_identities(h: &mut Harness) -> TestResult {
    let ctx = h.ctx.clone();
    let rel = INTENT_RELATIVE_COLORIMETRIC;
    let ck = FixedClock(DateTime::default());
    let lab = e(create_lab4_profile(&ctx, None))?;
    let mut x = e(Transform::new(&ctx, &lab, TYPE_Lab_8, Some(&lab), TYPE_Lab_8, 0, 0))?;
    let v2 = e(e(transform_to_device_link(&mut x, 3.4, 0))?.save_to_vec(&ck))?;
    let v4 = e(e(transform_to_device_link(&mut x, 4.3, 0))?.save_to_vec(&ck))?;
    drop(x);

    let open = |b: &[u8]| e(Profile::open_mem(&ctx, b));
    let mut de = 0.0;

    h.sub_test("V4");
    let h4 = open(&v4)?;
    let x = e(Transform::new(&ctx, &h4, TYPE_Lab_DBL, Some(&h4), TYPE_Lab_DBL, rel, 0))?;
    check_several_lab(&x, &mut de)?;

    h.sub_test("V2");
    let h2 = open(&v2)?;
    let x = e(Transform::new(&ctx, &h2, TYPE_Lab_DBL, Some(&h2), TYPE_Lab_DBL, rel, 0))?;
    check_several_lab(&x, &mut de)?;

    h.sub_test("V2 -> V4");
    let (h2, h4) = (open(&v2)?, open(&v4)?);
    let x = e(Transform::new(&ctx, &h4, TYPE_Lab_DBL, Some(&h2), TYPE_Lab_DBL, rel, 0))?;
    check_several_lab(&x, &mut de)?;

    h.sub_test("V4 -> V2");
    let (h2, h4) = (open(&v2)?, open(&v4)?);
    let x = e(Transform::new(&ctx, &h2, TYPE_Lab_DBL, Some(&h4), TYPE_Lab_DBL, rel, 0))?;
    check_several_lab(&x, &mut de)
}
