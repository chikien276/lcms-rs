//! `cmswtpnt.c`: white point utilities, Robertson CCT, Bradford adaptation, RGB->XYZ primaries matrix.
//!
//! Float expressions keep the C association order (no FMA, no reassociation).
//! C `cmsBool` + out-param functions return `Option`/`Result`. On failure the C out-params may be partially
//! written; the Rust functions return nothing in that case (callers never read them after FALSE).
use crate::error::{Error, ErrorCode, Result};
use crate::fixed::MATRIX_DET_TOLERANCE;
use crate::math::{fabs, sqrt};
use crate::pcs::lab::{xyy_to_xyz, xyz_to_xyy};
use crate::types::{CieXyY, CieXyYTriple, CieXyz, Mat3, Vec3, D50_XYY, D50_XYZ, VX, VY, VZ};

/// C: `cmsD50_XYZ` (src/cmswtpnt.c)
#[inline]
pub fn d50_xyz() -> CieXyz {
    D50_XYZ
}

/// C: `cmsD50_xyY` (src/cmswtpnt.c). Equals `cmsXYZ2xyY(cmsD50_XYZ())` bit for bit.
#[inline]
pub fn d50_xyy() -> CieXyY {
    D50_XYY
}

/// C: `cmsWhitePointFromTemp` (src/cmswtpnt.c). `Err(Range)` when `temp_k` is outside 4000..=25000 (or NaN).
pub fn white_point_from_temp(temp_k: f64) -> Result<CieXyY> {
    let t = temp_k;
    let t2 = t * t;
    let t3 = t2 * t;

    let x = if t >= 4000. && t <= 7000. {
        -4.6070 * (1E9 / t3) + 2.9678 * (1E6 / t2) + 0.09911 * (1E3 / t) + 0.244063
    } else if t > 7000.0 && t <= 25000.0 {
        -2.0064 * (1E9 / t3) + 1.9018 * (1E6 / t2) + 0.24748 * (1E3 / t) + 0.237040
    } else {
        return Err(Error::new(ErrorCode::Range, "cmsWhitePointFromTemp: invalid temp"));
    };

    let y = -3.000 * (x * x) + 2.870 * x - 0.275;
    Ok(CieXyY { x, y, Y: 1.0 })
}

/// C: `ISOTEMPERATURE`
struct IsoTemperature {
    mirek: f64,
    ut: f64,
    vt: f64,
    tt: f64,
}

const fn iso(mirek: f64, ut: f64, vt: f64, tt: f64) -> IsoTemperature {
    IsoTemperature { mirek, ut, vt, tt }
}

/// C: `isotempdata` (src/cmswtpnt.c)
static ISOTEMPDATA: [IsoTemperature; 31] = [
    iso(0., 0.18006, 0.26352, -0.24341),
    iso(10., 0.18066, 0.26589, -0.25479),
    iso(20., 0.18133, 0.26846, -0.26876),
    iso(30., 0.18208, 0.27119, -0.28539),
    iso(40., 0.18293, 0.27407, -0.30470),
    iso(50., 0.18388, 0.27709, -0.32675),
    iso(60., 0.18494, 0.28021, -0.35156),
    iso(70., 0.18611, 0.28342, -0.37915),
    iso(80., 0.18740, 0.28668, -0.40955),
    iso(90., 0.18880, 0.28997, -0.44278),
    iso(100., 0.19032, 0.29326, -0.47888),
    iso(125., 0.19462, 0.30141, -0.58204),
    iso(150., 0.19962, 0.30921, -0.70471),
    iso(175., 0.20525, 0.31647, -0.84901),
    iso(200., 0.21142, 0.32312, -1.0182),
    iso(225., 0.21807, 0.32909, -1.2168),
    iso(250., 0.22511, 0.33439, -1.4512),
    iso(275., 0.23247, 0.33904, -1.7298),
    iso(300., 0.24010, 0.34308, -2.0637),
    iso(325., 0.24702, 0.34655, -2.4681),
    iso(350., 0.25591, 0.34951, -2.9641),
    iso(375., 0.26400, 0.35200, -3.5814),
    iso(400., 0.27218, 0.35407, -4.3633),
    iso(425., 0.28039, 0.35577, -5.3762),
    iso(450., 0.28863, 0.35714, -6.7262),
    iso(475., 0.29685, 0.35823, -8.5955),
    iso(500., 0.30505, 0.35907, -11.324),
    iso(525., 0.31320, 0.35968, -15.628),
    iso(550., 0.32129, 0.36011, -23.325),
    iso(575., 0.32931, 0.36038, -40.770),
    iso(600., 0.33724, 0.36051, -116.45),
];

/// C: `cmsTempFromWhitePoint` (src/cmswtpnt.c), Robertson's method. `None` == C FALSE.
pub fn temp_from_white_point(white_point: &CieXyY) -> Option<f64> {
    let mut di = 0.0f64;
    let mut mi = 0.0f64;
    let xs = white_point.x;
    let ys = white_point.y;

    let us = (2.0 * xs) / (-xs + 6.0 * ys + 1.5);
    let vs = (3.0 * ys) / (-xs + 6.0 * ys + 1.5);

    for (j, e) in ISOTEMPDATA.iter().enumerate() {
        let uj = e.ut;
        let vj = e.vt;
        let tj = e.tt;
        let mj = e.mirek;

        let dj = ((vs - vj) - tj * (us - uj)) / sqrt(1.0 + tj * tj);

        if j != 0 && (di / dj < 0.0) {
            return Some(1000000.0 / (mi + (di / (di - dj)) * (mj - mi)));
        }

        di = dj;
        mi = mj;
    }
    None
}

/// C: static `ComputeChromaticAdaptation` (src/cmswtpnt.c)
fn compute_chromatic_adaptation(source: &CieXyz, dest: &CieXyz, chad: &Mat3) -> Option<Mat3> {
    let chad_inv = Mat3::inverse(chad)?;

    let cone_source_xyz = Vec3::init(source.X, source.Y, source.Z);
    let cone_dest_xyz = Vec3::init(dest.X, dest.Y, dest.Z);

    let cone_source_rgb = Mat3::eval(chad, &cone_source_xyz);
    let cone_dest_rgb = Mat3::eval(chad, &cone_dest_xyz);

    if fabs(cone_source_rgb.0[0]) < MATRIX_DET_TOLERANCE
        || fabs(cone_source_rgb.0[1]) < MATRIX_DET_TOLERANCE
        || fabs(cone_source_rgb.0[2]) < MATRIX_DET_TOLERANCE
    {
        return None;
    }

    let cone = Mat3([
        Vec3::init(cone_dest_rgb.0[0] / cone_source_rgb.0[0], 0.0, 0.0),
        Vec3::init(0.0, cone_dest_rgb.0[1] / cone_source_rgb.0[1], 0.0),
        Vec3::init(0.0, 0.0, cone_dest_rgb.0[2] / cone_source_rgb.0[2]),
    ]);

    let tmp = Mat3::per(&cone, chad);
    Some(Mat3::per(&chad_inv, &tmp))
}

/// Bradford cone matrix (`LamRigg` in C).
const BRADFORD: Mat3 =
    Mat3([Vec3([0.8951, 0.2664, -0.1614]), Vec3([-0.7502, 1.7135, 0.0367]), Vec3([0.0389, -0.0685, 1.0296])]);

/// C: `_cmsAdaptationMatrix` (src/cmswtpnt.c). `cone_matrix == None` means Bradford.
pub fn adaptation_matrix(cone_matrix: Option<&Mat3>, from_ill: &CieXyz, to_ill: &CieXyz) -> Option<Mat3> {
    let cone = cone_matrix.unwrap_or(&BRADFORD);
    compute_chromatic_adaptation(from_ill, to_ill, cone)
}

/// C: static `_cmsAdaptMatrixToD50` (src/cmswtpnt.c). Returns `Bradford(src white -> D50) * r`.
fn adapt_matrix_to_d50(r: &Mat3, source_white_pt: &CieXyY) -> Option<Mat3> {
    let dn = xyy_to_xyz(source_white_pt);
    let bradford = adaptation_matrix(None, &dn, &D50_XYZ)?;
    Some(Mat3::per(&bradford, r))
}

/// C: `_cmsBuildRGB2XYZtransferMatrix` (src/cmswtpnt.c). `None` == C FALSE.
pub fn build_rgb2xyz_transfer_matrix(white_pt: &CieXyY, primrs: &CieXyYTriple) -> Option<Mat3> {
    let xn = white_pt.x;
    let yn = white_pt.y;
    let xr = primrs.Red.x;
    let yr = primrs.Red.y;
    let xg = primrs.Green.x;
    let yg = primrs.Green.y;
    let xb = primrs.Blue.x;
    let yb = primrs.Blue.y;

    let primaries = Mat3([
        Vec3::init(xr, xg, xb),
        Vec3::init(yr, yg, yb),
        Vec3::init(1.0 - xr - yr, 1.0 - xg - yg, 1.0 - xb - yb),
    ]);

    let result = Mat3::inverse(&primaries)?;

    let white_point = Vec3::init(xn / yn, 1.0, (1.0 - xn - yn) / yn);
    let coef = Mat3::eval(&result, &white_point);

    let r = Mat3([
        Vec3::init(coef.0[VX] * xr, coef.0[VY] * xg, coef.0[VZ] * xb),
        Vec3::init(coef.0[VX] * yr, coef.0[VY] * yg, coef.0[VZ] * yb),
        Vec3::init(coef.0[VX] * (1.0 - xr - yr), coef.0[VY] * (1.0 - xg - yg), coef.0[VZ] * (1.0 - xb - yb)),
    ]);

    adapt_matrix_to_d50(&r, white_pt)
}

/// C: `cmsAdaptToIlluminant` (src/cmswtpnt.c). `None` == C FALSE.
pub fn adapt_to_illuminant(source_white_pt: &CieXyz, illuminant: &CieXyz, value: &CieXyz) -> Option<CieXyz> {
    let bradford = adaptation_matrix(None, source_white_pt, illuminant)?;
    let inp = Vec3::init(value.X, value.Y, value.Z);
    let out = Mat3::eval(&bradford, &inp);
    Some(CieXyz { X: out.0[0], Y: out.0[1], Z: out.0[2] })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn d50_xyy_matches_conversion() {
        let c = xyz_to_xyy(&d50_xyz());
        let d = d50_xyy();
        assert_eq!(c.x.to_bits(), d.x.to_bits());
        assert_eq!(c.y.to_bits(), d.y.to_bits());
    }

    #[test]
    fn temp_roundtrip() {
        let wp = white_point_from_temp(6504.0).unwrap();
        let t = temp_from_white_point(&wp).unwrap();
        assert!((t - 6504.0).abs() < 50.0, "{t}");
        assert!(white_point_from_temp(3000.0).is_err());
        assert!(white_point_from_temp(30000.0).is_err());
    }

    #[test]
    fn adapt_identity() {
        let m = adaptation_matrix(None, &D50_XYZ, &D50_XYZ).unwrap();
        assert!(m.is_identity());
        let v = adapt_to_illuminant(&D50_XYZ, &D50_XYZ, &CieXyz { X: 0.2, Y: 0.3, Z: 0.4 }).unwrap();
        assert!((v.X - 0.2).abs() < 1e-9);
    }

    #[test]
    fn srgb_matrix() {
        let wp = white_point_from_temp(6504.0).unwrap();
        let p = CieXyYTriple {
            Red: CieXyY { x: 0.64, y: 0.33, Y: 1.0 },
            Green: CieXyY { x: 0.30, y: 0.60, Y: 1.0 },
            Blue: CieXyY { x: 0.15, y: 0.06, Y: 1.0 },
        };
        let m = build_rgb2xyz_transfer_matrix(&wp, &p).unwrap();
        // sum of first column ~ D50 X
        let sx = m.0[0].0[0] + m.0[0].0[1] + m.0[0].0[2];
        assert!((sx - 0.9642).abs() < 1e-3, "{sx}");
    }
}
