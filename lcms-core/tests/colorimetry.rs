//! Testbed port, colorimetry part (unit `test-colorimetry`).
//!
//! C: `testbed/testcms2.c` lines 2245-2423 (`CheckLab2LCh`, `CheckLab2XYZ`, `CheckLab2xyY`,
//! `CheckLabV2encoding`, `CheckLabV4encoding`, `CheckTemp2CHRM`).
//! Bit-exact comparison against the C library lives in `lcms-diff/tests/testbed_colorimetry.rs`.
mod common;

use common::*;
use lcms_core::pcs::delta::{delta_e, lab_to_lch, lch_to_lab};
use lcms_core::pcs::lab::*;
use lcms_core::types::CieLab;
use lcms_core::wtpnt::{temp_from_white_point, white_point_from_temp};

/// The C triple loop: l 0..=100 step 10, a and b -128..=128 step 8. Returns the max delta E of `f`.
fn max_dist(f: impl Fn(&CieLab) -> CieLab) -> f64 {
    let mut max = 0.0f64;
    for l in (0..=100).step_by(10) {
        for a in (-128..=128).step_by(8) {
            for b in (-128..=128).step_by(8) {
                let lab = CieLab { L: l as f64, a: a as f64, b: b as f64 };
                let lab2 = f(&lab);
                let dist = delta_e(&lab, &lab2);
                // NaN (L=0,a=b=0 through xyY) never updates the max, as in C.
                if dist > max {
                    max = dist;
                }
            }
        }
    }
    max
}

fn under_1e12(max: f64) -> TestResult {
    if max < 1e-12 {
        Ok(())
    } else {
        Err(format!("max delta E {max:e} >= 1e-12"))
    }
}

/// C: `CheckLab2LCh`.
#[test]
fn check_lab2lch() {
    check("Lab to LCh and back", |_| under_1e12(max_dist(|l| lch_to_lab(&lab_to_lch(l)))));
}

/// C: `CheckLab2XYZ` (NULL white point = D50).
#[test]
fn check_lab2xyz() {
    check("Lab to XYZ and back", |_| under_1e12(max_dist(|l| xyz_to_lab(None, &lab_to_xyz(None, l)))));
}

/// C: `CheckLab2xyY`.
#[test]
fn check_lab2xyy() {
    check("Lab to xyY and back", |_| {
        under_1e12(max_dist(|l| {
            let xyz = lab_to_xyz(None, l);
            xyz_to_lab(None, &xyy_to_xyz(&xyz_to_xyy(&xyz)))
        }))
    });
}

/// C: `CheckLabV2encoding`. Note the C loop stops at j < 65535.
#[test]
fn check_lab_v2_encoding() {
    check("Lab V2 encoding", |_| {
        let mut n2 = 0;
        for j in 0..65535u32 {
            let w = [j as u16; 3];
            let aw = float_to_lab_encoded_v2(&lab_encoded_to_float_v2(&w));
            n2 += aw.iter().filter(|&&x| x as u32 != j).count();
        }
        if n2 == 0 {
            Ok(())
        } else {
            Err(format!("{n2} mismatches"))
        }
    });
}

/// C: `CheckLabV4encoding`.
#[test]
fn check_lab_v4_encoding() {
    check("Lab V4 encoding", |_| {
        let mut n2 = 0;
        for j in 0..65535u32 {
            let w = [j as u16; 3];
            let aw = float_to_lab_encoded(&lab_encoded_to_float(&w));
            n2 += aw.iter().filter(|&&x| x as u32 != j).count();
        }
        if n2 == 0 {
            Ok(())
        } else {
            Err(format!("{n2} mismatches"))
        }
    });
}

/// C: `CheckTemp2CHRM`.
#[test]
fn check_temp2chrm() {
    check("Temperature to chromaticity", |_| {
        let mut max = 0.0f64;
        for j in 4000..25000 {
            let white = white_point_from_temp(j as f64).map_err(|e| format!("{e:?}"))?;
            let v = temp_from_white_point(&white).ok_or("cmsTempFromWhitePoint failed")?;
            let d = (v - j as f64).abs();
            if d > max {
                max = d;
            }
        }
        // 100 degree is the actual resolution
        if max < 100.0 {
            Ok(())
        } else {
            Err(format!("max dT {max}"))
        }
    });
}
