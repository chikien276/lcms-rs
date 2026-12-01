//! Exact-golden transform checks of `testbed/testcms2.c` (unit `test-exact-golden-xforms`).
//!
//! C: `CheckMatrixSimplify`, `CheckTransformLineStride`, `CheckPlanarHalf2int8`,
//! `CheckPlanarLabDoubleFrom16`, `CheckSE`, `distance`, `Check_sRGB_Rountrips`, `CheckCenteringOfLab`,
//! `CheckIntToFloatTransform` and `CheckSaveLinearizationDevicelink`.
//!
//! The on-disk files become `fixture()` bytes and in-memory saves. The in-place `cmsDoTransformStride`
//! of `CheckMatrixSimplify` uses `Transform::apply_in_place`.
#![allow(dead_code)]

use super::profiles::create_above_rgb;
use super::{fixture, Harness, TestResult};
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::half::float_to_half;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::sig::{
    ColorSpaceSig, FLAGS_COPY_ALPHA, FLAGS_HIGHRESPRECALC, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC,
};
use lcms_core::types::DateTime;
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::{create_lab4_profile, create_linearization_device_link};
use lcms_core::xform::Transform;

fn e<T, E: core::fmt::Display>(r: Result<T, E>, what: &str) -> Result<T, String> {
    r.map_err(|x| format!("{what}: {x}"))
}

fn open_fixture(h: &Harness, name: &str) -> Result<Profile, String> {
    e(Profile::open_mem(&h.ctx, fixture(name)), "cmsOpenProfileFromFile")
}

/// Pixel format with the planar bit set (`fmt | PLANAR_SH(1)`).
pub fn planar(f: PixelFormat) -> PixelFormat {
    PixelFormat(f.0 | planar_sh(1))
}

/// C: `CheckMatrixSimplify`. sRGB to ibm-t61 RGB8 in place; the result is exactly {144, 0, 69}.
pub fn check_matrix_simplify(h: &mut Harness) -> TestResult {
    let p_in = e(create_srgb_profile(&h.ctx), "cmsCreate_sRGBProfile")?;
    let p_out = open_fixture(h, "ibm-t61.icc")?;
    let t = e(
        Transform::new(&h.ctx, &p_in, TYPE_RGB_8, Some(&p_out), TYPE_RGB_8, INTENT_PERCEPTUAL, 0),
        "cmsCreateTransform",
    )?;
    let mut buf = [127u8, 32, 64];
    t.apply_in_place(&mut buf, 1);
    if buf == [144, 0, 69] {
        Ok(())
    } else {
        Err(format!("matrix simplify: got {buf:?}, expected [144, 0, 69]"))
    }
}

/// The three line-stride buffers of C `CheckTransformLineStride`: (RGB8, RGBA8, RGBA16 as bytes in native order).
pub fn line_stride_buffers() -> (Vec<u8>, Vec<u8>, Vec<u16>) {
    let mut b1 = Vec::new();
    let mut b2 = Vec::new();
    let mut b3 = Vec::new();
    for _ in 0..4 {
        b1.extend_from_slice(&[0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0]);
        b2.extend_from_slice(&[0xff, 0xff, 0xff, 1, 0xff, 0xff, 0xff, 1, 0]);
        b3.extend_from_slice(&[0xffff, 0xffff, 0xffff, 0x0101, 0xffff, 0xffff, 0xffff, 0x0101, 0]);
    }
    (b1, b2, b3)
}

fn u16_bytes(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

/// C: `CheckTransformLineStride`.
pub fn check_transform_line_stride(h: &mut Harness) -> TestResult {
    let p_in = e(create_srgb_profile(&h.ctx), "cmsCreate_sRGBProfile")?;
    let p_out = open_fixture(h, "ibm-t61.icc")?;
    let (b1, b2, b3) = line_stride_buffers();
    let b3 = u16_bytes(&b3);
    let mk = |h: &Harness, i, o| {
        e(
            Transform::new(&h.ctx, &p_in, i, Some(&p_out), o, INTENT_PERCEPTUAL, FLAGS_COPY_ALPHA),
            "cmsCreateTransform",
        )
    };

    let mut out = vec![0u8; 1024];
    mk(h, TYPE_RGB_8, TYPE_RGB_8)?.apply_line_stride(&b1, &mut out, 2, 4, 7, 7, 0, 0);
    if out[..b1.len()] != b1[..] {
        return Err("Failed transform line stride on RGB8".into());
    }
    out.fill(0);
    mk(h, TYPE_RGBA_8, TYPE_RGBA_8)?.apply_line_stride(&b2, &mut out, 2, 4, 9, 9, 0, 0);
    if out[..b2.len()] != b2[..] {
        return Err("Failed transform line stride on RGBA8".into());
    }
    out.fill(0);
    mk(h, TYPE_RGBA_16, TYPE_RGBA_16)?.apply_line_stride(&b3, &mut out, 2, 4, 18, 18, 0, 0);
    if out[..b3.len()] != b3[..] {
        return Err("Failed transform line stride on RGBA16".into());
    }
    out.fill(0);
    mk(h, TYPE_RGBA_8, TYPE_RGBA_16)?.apply_line_stride(&b2, &mut out, 2, 4, 9, 18, 0, 0);
    if out[..b3.len()] != b3[..] {
        return Err("Failed transform line stride on RGBA16".into());
    }
    Ok(())
}

const PLANAR_VALUES: [f32; 12] = [0.0, 0.4, 0.8, 0.1, 0.5, 0.9, 0.2, 0.6, 1.0, 0.3, 0.7, 1.0];

/// C: `CheckPlanarHalf2int8`.
pub fn check_planar_half2int8(h: &mut Harness) -> TestResult {
    let srgb = e(create_srgb_profile(&h.ctx), "cmsCreate_sRGBProfile")?;
    let mut planar_x = e(
        Transform::new(&h.ctx, &srgb, TYPE_RGB_16_PLANAR, Some(&srgb), TYPE_RGB_8_PLANAR, INTENT_PERCEPTUAL, 0),
        "cmsCreateTransform",
    )?;
    let mut chunky = e(
        Transform::new(&h.ctx, &srgb, TYPE_RGB_16, Some(&srgb), TYPE_RGB_8, INTENT_PERCEPTUAL, 0),
        "cmsCreateTransform",
    )?;
    if planar_x.change_buffers_format(planar(TYPE_RGB_HALF_FLT), TYPE_RGB_8_PLANAR).is_err()
        || chunky.change_buffers_format(TYPE_RGB_HALF_FLT, TYPE_RGB_8).is_err()
    {
        return Err("Cannot change buffers format to half float".into());
    }
    let mut in_planar = [0u16; 12];
    let mut in_chunky = [0u16; 12];
    for i in 0..4 {
        for c in 0..3 {
            in_planar[c * 4 + i] = float_to_half(PLANAR_VALUES[c * 4 + i]);
            in_chunky[i * 3 + c] = in_planar[c * 4 + i];
        }
    }
    let mut out_planar = [0u8; 12];
    let mut out_chunky = [0u8; 12];
    planar_x.apply(&u16_bytes(&in_planar), &mut out_planar, 4);
    chunky.apply(&u16_bytes(&in_chunky), &mut out_chunky, 4);
    let mut res = Ok(());
    for i in 0..4 {
        for c in 0..3 {
            if out_planar[c * 4 + i] != out_chunky[i * 3 + c] {
                res = Err(format!(
                    "Planar half to 8 bits: pixel {} channel {} is {}, expected {}",
                    i,
                    c,
                    out_planar[c * 4 + i],
                    out_chunky[i * 3 + c]
                ));
            }
        }
    }
    res
}

/// C: `CheckPlanarLabDoubleFrom16`.
pub fn check_planar_lab_double_from16(h: &mut Harness) -> TestResult {
    let srgb = e(create_srgb_profile(&h.ctx), "cmsCreate_sRGBProfile")?;
    let lab = e(create_lab4_profile(&h.ctx, None), "cmsCreateLab4Profile")?;
    let mut planar_x = e(
        Transform::new(&h.ctx, &srgb, TYPE_RGB_16_PLANAR, Some(&lab), planar(TYPE_Lab_16), INTENT_PERCEPTUAL, 0),
        "cmsCreateTransform",
    )?;
    let mut chunky = e(
        Transform::new(&h.ctx, &srgb, TYPE_RGB_16, Some(&lab), TYPE_Lab_16, INTENT_PERCEPTUAL, 0),
        "cmsCreateTransform",
    )?;
    if planar_x.change_buffers_format(TYPE_RGB_16_PLANAR, planar(TYPE_Lab_DBL)).is_err()
        || chunky.change_buffers_format(TYPE_RGB_16, TYPE_Lab_DBL).is_err()
    {
        return Err("Cannot change buffers format to Lab double".into());
    }
    let in_chunky: [u16; 12] = [0, 0, 0, 0xffff, 0xffff, 0xffff, 0xffff, 0, 0, 0x1234, 0x5678, 0x9abc];
    let mut in_planar = [0u16; 12];
    for i in 0..4 {
        for c in 0..3 {
            in_planar[c * 4 + i] = in_chunky[i * 3 + c];
        }
    }
    let mut op = vec![0u8; 12 * 8];
    let mut oc = vec![0u8; 12 * 8];
    planar_x.apply(&u16_bytes(&in_planar), &mut op, 4);
    chunky.apply(&u16_bytes(&in_chunky), &mut oc, 4);
    let f = |b: &[u8], k: usize| f64::from_ne_bytes(b[k * 8..k * 8 + 8].try_into().unwrap());
    let mut res = Ok(());
    for i in 0..4 {
        for c in 0..3 {
            let (p, q) = (f(&op, c * 4 + i), f(&oc, i * 3 + c));
            if p != q {
                res = Err(format!(
                    "Planar Lab double from 16 bits: pixel {i} channel {c} is {p}, expected {q}"
                ));
            }
        }
    }
    res
}

/// C: `CheckSE`. The result words are in swapped-endian form, so the C test constants apply as-is to the
/// `u16` values read in native order.
pub fn check_se(h: &mut Harness) -> TestResult {
    let ip = e(create_above_rgb(&h.ctx), "Create_AboveRGB")?;
    let op = e(create_srgb_profile(&h.ctx), "cmsCreate_sRGBProfile")?;
    let tr = e(
        Transform::new(
            &h.ctx,
            &ip,
            TYPE_RGBA_8,
            Some(&op),
            TYPE_RGBA_16_SE,
            INTENT_RELATIVE_COLORIMETRIC,
            FLAGS_COPY_ALPHA,
        ),
        "cmsCreateTransform",
    )?;
    let rgba = [40u8, 41, 41, 0xfa];
    let mut out = [0u8; 8];
    tr.apply(&rgba, &mut out, 1);
    let w = |i: usize| u16::from_ne_bytes([out[i * 2], out[i * 2 + 1]]);
    if w(0) != 0xf622 || w(1) != 0x7f24 || w(2) != 0x7f24 {
        return Err(format!("CheckSE: got {:04x} {:04x} {:04x}", w(0), w(1), w(2)));
    }
    Ok(())
}

/// C: `distance`. Euclidean distance of two RGB16 triples; the differences are computed in `int` first.
pub fn distance(a: &[u16; 3], b: &[u16; 3]) -> f64 {
    let d1 = (a[0] as i32 - b[0] as i32) as f64;
    let d2 = (a[1] as i32 - b[1] as i32) as f64;
    let d3 = (a[2] as i32 - b[2] as i32) as f64;
    (d1 * d1 + d2 * d2 + d3 * d3).sqrt()
}

/// C: `Check_sRGB_Rountrips` with the iteration count as a parameter (C uses 50). Returns the maximum error
/// and the final RGB triple of every seed, in loop order.
pub fn srgb_roundtrips(h: &Harness, iterations: usize) -> Result<(f64, Vec<[u16; 3]>), String> {
    let srgb = e(create_srgb_profile(&h.ctx), "cmsCreate_sRGBProfile")?;
    let lab = e(create_lab4_profile(&h.ctx, None), "cmsCreateLab4Profile")?;
    let back = e(
        Transform::new(&h.ctx, &lab, TYPE_Lab_DBL, Some(&srgb), TYPE_RGB_16, INTENT_RELATIVE_COLORIMETRIC, 0),
        "cmsCreateTransform",
    )?;
    let forth = e(
        Transform::new(&h.ctx, &srgb, TYPE_RGB_16, Some(&lab), TYPE_Lab_DBL, INTENT_RELATIVE_COLORIMETRIC, 0),
        "cmsCreateTransform",
    )?;
    let mut max_err = 0.0f64;
    let mut finals = Vec::new();
    for r in (0..=255u32).step_by(16) {
        for g in (0..=255u32).step_by(16) {
            for b in (0..=255u32).step_by(16) {
                let seed = [((r << 8) | r) as u16, ((g << 8) | g) as u16, ((b << 8) | b) as u16];
                let mut rgb = seed;
                for _ in 0..iterations {
                    let ib: Vec<u8> = rgb.iter().flat_map(|x| x.to_ne_bytes()).collect();
                    let mut lab_b = [0u8; 24];
                    forth.apply(&ib, &mut lab_b, 1);
                    let mut ob = [0u8; 6];
                    back.apply(&lab_b, &mut ob, 1);
                    for k in 0..3 {
                        rgb[k] = u16::from_ne_bytes([ob[k * 2], ob[k * 2 + 1]]);
                    }
                }
                let err = distance(&seed, &rgb);
                if err > max_err {
                    max_err = err;
                }
                finals.push(rgb);
            }
        }
    }
    Ok((max_err, finals))
}

/// C: `Check_sRGB_Rountrips`.
pub fn check_srgb_roundtrips(h: &mut Harness) -> TestResult {
    let (max_err, _) = srgb_roundtrips(h, 50)?;
    if max_err > 20.0 {
        return Err(format!("Maximum sRGB roundtrip error {max_err:.6}!"));
    }
    Ok(())
}

/// C: `CheckCenteringOfLab`. Returns the round-tripped BGR white.
pub fn centering_of_lab(h: &Harness) -> Result<[u16; 3], String> {
    let pro = open_fixture(h, "test4.icc")?;
    let lab = e(create_lab4_profile(&h.ctx, None), "cmsCreateLab4Profile")?;
    let x1 = e(
        Transform::new(&h.ctx, &pro, TYPE_BGR_16, Some(&lab), TYPE_Lab_16, INTENT_RELATIVE_COLORIMETRIC, FLAGS_HIGHRESPRECALC),
        "cmsCreateTransform",
    )?;
    let x2 = e(
        Transform::new(&h.ctx, &lab, TYPE_Lab_16, Some(&pro), TYPE_BGR_16, INTENT_RELATIVE_COLORIMETRIC, FLAGS_HIGHRESPRECALC),
        "cmsCreateTransform",
    )?;
    let bgr = u16_bytes(&[0xffff; 3]);
    let mut lab_b = [0u8; 6];
    let mut out = [0u8; 6];
    x1.apply(&bgr, &mut lab_b, 1);
    x2.apply(&lab_b, &mut out, 1);
    Ok([0, 1, 2].map(|k| u16::from_ne_bytes([out[k * 2], out[k * 2 + 1]])))
}

/// C: `CheckCenteringOfLab`.
pub fn check_centering_of_lab(h: &mut Harness) -> TestResult {
    let b = centering_of_lab(h)?;
    if b.iter().any(|&v| 0xffff - v as i32 > 5) {
        return Err(format!("Centering of Lab16 failed. Got {:x} {:x} {:x}", b[0], b[1], b[2]));
    }
    Ok(())
}

/// C: `CheckIntToFloatTransform`. Returns the three doubles of {12, 253, 21}.
pub fn int_to_float(h: &Harness) -> Result<[f64; 3], String> {
    let above = e(create_above_rgb(&h.ctx), "Create_AboveRGB")?;
    let srgb = e(create_srgb_profile(&h.ctx), "cmsCreate_sRGBProfile")?;
    let x = e(
        Transform::new(&h.ctx, &above, TYPE_RGB_8, Some(&srgb), TYPE_RGB_DBL, INTENT_PERCEPTUAL, 0),
        "cmsCreateTransform",
    )?;
    let mut out = [0u8; 24];
    x.apply(&[12, 253, 21], &mut out, 1);
    Ok([0, 1, 2].map(|k| f64::from_ne_bytes(out[k * 8..k * 8 + 8].try_into().unwrap())))
}

/// C: `CheckIntToFloatTransform`.
pub fn check_int_to_float_transform(h: &mut Harness) -> TestResult {
    let d = int_to_float(h)?;
    if d[0] < 0.0 && d[2] < 0.0 {
        Ok(())
    } else {
        Err("Unbounded transforms with integer input failed".into())
    }
}

/// The saved bytes of the linearization devicelink of C `CheckSaveLinearizationDevicelink`.
pub fn linearization_devicelink_bytes(h: &Harness) -> Result<Vec<u8>, String> {
    let tone = e(ToneCurve::build_tabulated_f32(&h.ctx, &[0.0, 0.5, 1.0]), "cmsBuildTabulatedToneCurveFloat")?;
    let dl = e(
        create_linearization_device_link(&h.ctx, ColorSpaceSig::RGB, &[tone.clone(), tone.clone(), tone]),
        "cmsCreateLinearizationDeviceLink",
    )?;
    e(dl.save_to_vec(&FixedClock(DateTime::default())), "Couldn't save linearization devicelink")
}

/// C: `CheckSaveLinearizationDevicelink`. Saves to memory instead of `lin_rgb.icc`. `Fail()` aborts here.
pub fn check_save_linearization_devicelink(h: &mut Harness) -> TestResult {
    let bytes = linearization_devicelink_bytes(h)?;
    let dl = e(Profile::open_mem(&h.ctx, &bytes), "Couldn't open devicelink")?;
    let x = e(
        Transform::new(&h.ctx, &dl, TYPE_RGB_8, None, TYPE_RGB_8, INTENT_PERCEPTUAL, 0),
        "cmsCreateTransform",
    )?;
    for i in 0..=255u8 {
        let rin = [i, i, i];
        let mut rout = [0u8; 3];
        x.apply(&rin, &mut rout, 1);
        if rin != rout {
            return Err("Saved devicelink was not working".into());
        }
    }
    Ok(())
}
