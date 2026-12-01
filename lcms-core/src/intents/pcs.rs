//! PCS conversion layer of the profile linker. C: src/cmscnvrt.c (`ComputeBlackPointCompensation`, `CHAD2Temp`,
//! `Temp2CHAD`, `ComputeAbsoluteIntent`, `IsEmptyLayer`, `ComputeConversion`, `AddConversion`). Unit: pcs-conversion.
//!
//! All f64 expressions keep the C association order (no FMA, no reassociation). The C matrix/vector
//! pointer casts to `double[9]`/`double[3]` become explicit row-major flattening.
use crate::cms_err;
use crate::error::Result;
use crate::fixed::MAX_ENCODEABLE_XYZ;
use crate::lut::{Pipeline, Stage, StageLoc};
use crate::math::fabs;
use crate::pcs::lab::{xyy_to_xyz, xyz_to_xyy};
use crate::profile::Profile;
use crate::sig::ColorSpaceSig;
use crate::types::{CieXyz, Mat3, Vec3, D50_XYZ, VX, VY, VZ};
use crate::wtpnt::{adaptation_matrix, temp_from_white_point, white_point_from_temp};

/// `INTENT_ABSOLUTE_COLORIMETRIC`
const INTENT_ABSOLUTE_COLORIMETRIC: u32 = 3;

/// Profile-side inputs of `ComputeConversion`: the media white point and CHAD readers of cmsio1.c and the black
/// point detectors of cmssamp.c. A trait so this unit does not depend on the units that own them.
pub trait ConversionProfile {
    /// `_cmsReadMediaWhitePoint`. `None` is C FALSE.
    fn media_white_point(&self) -> Option<CieXyz>;
    /// `_cmsReadCHAD`. `None` is C FALSE.
    fn chad(&self) -> Option<Mat3>;
    /// `cmsDetectBlackPoint(.., Intent, 0)`; the C return value is ignored by the caller.
    fn detect_black_point(&self, intent: u32, flags: u32) -> CieXyz;
    /// `cmsDetectDestinationBlackPoint(.., Intent, 0)`; the C return value is ignored by the caller.
    fn detect_destination_black_point(&self, intent: u32, flags: u32) -> CieXyz;
}

impl ConversionProfile for Profile {
    fn media_white_point(&self) -> Option<CieXyz> {
        // C never fails here (`_cmsReadMediaWhitePoint` returns TRUE), so this is always `Some`.
        Some(crate::iccio::info::read_media_white_point(self))
    }
    fn chad(&self) -> Option<Mat3> {
        crate::iccio::info::read_chad(self)
    }
    fn detect_black_point(&self, intent: u32, flags: u32) -> CieXyz {
        crate::samp::detect::detect_black_point(self, intent, flags).1
    }
    fn detect_destination_black_point(&self, intent: u32, flags: u32) -> CieXyz {
        crate::samp::detect::detect_destination_black_point(self, intent, flags).1
    }
}

/// C: static `ComputeBlackPointCompensation`. Returns the diagonal matrix and the offset (not yet divided by
/// `MAX_ENCODEABLE_XYZ`). No guard for a zero denominator (inf/NaN like C).
pub fn compute_black_point_compensation(black_point_in: &CieXyz, black_point_out: &CieXyz) -> (Mat3, Vec3) {
    let d50 = &D50_XYZ;
    let tx = black_point_in.X - d50.X;
    let ty = black_point_in.Y - d50.Y;
    let tz = black_point_in.Z - d50.Z;

    let ax = (black_point_out.X - d50.X) / tx;
    let ay = (black_point_out.Y - d50.Y) / ty;
    let az = (black_point_out.Z - d50.Z) / tz;

    let bx = -d50.X * (black_point_out.X - black_point_in.X) / tx;
    let by = -d50.Y * (black_point_out.Y - black_point_in.Y) / ty;
    let bz = -d50.Z * (black_point_out.Z - black_point_in.Z) / tz;

    let m = Mat3([Vec3::init(ax, 0.0, 0.0), Vec3::init(0.0, ay, 0.0), Vec3::init(0.0, 0.0, az)]);
    (m, Vec3::init(bx, by, bz))
}

/// C: static `CHAD2Temp`. Quirks kept: a singular CHAD returns `0.0` (C `FALSE`), a failed temperature
/// estimate returns `-1.0`.
pub fn chad2temp(chad: &Mat3) -> f64 {
    let m2 = match Mat3::inverse(chad) {
        Some(m) => m,
        None => return 0.0,
    };
    let s = Vec3::init(D50_XYZ.X, D50_XYZ.Y, D50_XYZ.Z);
    let d = Mat3::eval(&m2, &s);
    let dest = CieXyz { X: d.0[VX], Y: d.0[VY], Z: d.0[VZ] };
    let dest_chromaticity = xyz_to_xyy(&dest);
    match temp_from_white_point(&dest_chromaticity) {
        Some(t) => t,
        None => -1.0,
    }
}

/// C: static `Temp2CHAD`. DIVERGENCE(pcs-conversion): C ignores the result of `cmsWhitePointFromTemp` and
/// then reads an uninitialised chromaticity when the temperature is outside 4000..25000 K. `None` is returned
/// in that case (and when the adaptation matrix is singular, where C leaves the output unspecified).
// DIVERGENCE(pcs-conversion): see port/DIVERGENCES.md
pub fn temp2chad(temp: f64) -> Option<Mat3> {
    let chromaticity_of_white = white_point_from_temp(temp).ok()?;
    let white = xyy_to_xyz(&chromaticity_of_white);
    adaptation_matrix(None, &white, &D50_XYZ)
}

fn diag_scale(wp_in: &CieXyz, wp_out: &CieXyz) -> Mat3 {
    Mat3([
        Vec3::init(wp_in.X / wp_out.X, 0.0, 0.0),
        Vec3::init(0.0, wp_in.Y / wp_out.Y, 0.0),
        Vec3::init(0.0, 0.0, wp_in.Z / wp_out.Z),
    ])
}

/// C: static `ComputeAbsoluteIntent`. `None` is C FALSE.
pub fn compute_absolute_intent(
    adaptation_state: f64,
    white_point_in: &CieXyz,
    chad_in: &Mat3,
    white_point_out: &CieXyz,
    chad_out: &Mat3,
) -> Option<Mat3> {
    if adaptation_state == 1.0 {
        // Observer is fully adapted. Keep chromatic adaptation (standard V4 behaviour).
        return Some(diag_scale(white_point_in, white_point_out));
    }

    // Incomplete adaptation. This is an advanced feature.
    let scale = diag_scale(white_point_in, white_point_out);

    if adaptation_state == 0.0 {
        // m2 holds CHAD from output white to D50 times abs. col. scaling.
        // (C first stores m2 * CHADout into m, which is overwritten below: dead store dropped.)
        let m2 = Mat3::per(chad_out, &scale);
        let m4 = Mat3::inverse(chad_in)?;
        Some(Mat3::per(&m2, &m4))
    } else {
        let m2 = Mat3::inverse(chad_in)?;
        // m3 holds CHAD from input white to D50 times abs. col. scaling
        let m3 = Mat3::per(&m2, &scale);

        let temp_src = chad2temp(chad_in);
        let temp_dest = chad2temp(chad_out);

        if temp_src < 0.0 || temp_dest < 0.0 {
            return None; // Something went wrong
        }

        if Mat3::is_identity(&scale) && fabs(temp_src - temp_dest) < 0.01 {
            return Some(Mat3::identity());
        }

        let temp = (1.0 - adaptation_state) * temp_dest + adaptation_state * temp_src;

        // CHAD from whatever output temperature to D50. This replaces the output CHAD.
        let mixed_chad = temp2chad(temp)?;
        Some(Mat3::per(&m3, &mixed_chad))
    }
}

/// C: static `IsEmptyLayer`. True when the sum of absolute differences from identity is below 0.002.
/// (The C NULL-pointer cases cannot occur with references.)
pub fn is_empty_layer(m: &Mat3, off: &Vec3) -> bool {
    let mut diff = 0.0f64;
    let ident = Mat3::identity();
    for i in 0..9 {
        diff += fabs(m.0[i / 3].0[i % 3] - ident.0[i / 3].0[i % 3]);
    }
    for i in 0..3 {
        diff += fabs(off.0[i]);
    }
    diff < 0.002
}

/// C: static `ComputeConversion`. `i` is the index of the profile that receives the conversion (>= 1); the
/// previous profile is `profiles[i - 1]`. Returns the matrix and the offset already divided by
/// `MAX_ENCODEABLE_XYZ`; `None` is C FALSE.
pub fn compute_conversion<P: ConversionProfile + ?Sized>(
    i: usize,
    profiles: &[&P],
    intent: u32,
    bpc: bool,
    adaptation_state: f64,
) -> Option<(Mat3, Vec3)> {
    // m and off are set to identity and this is detected later on
    let mut m = Mat3::identity();
    let mut off = Vec3::init(0.0, 0.0, 0.0);

    if intent == INTENT_ABSOLUTE_COLORIMETRIC {
        let white_point_in = profiles[i - 1].media_white_point()?;
        let chad_in = profiles[i - 1].chad()?;
        let white_point_out = profiles[i].media_white_point()?;
        let chad_out = profiles[i].chad()?;
        m = compute_absolute_intent(adaptation_state, &white_point_in, &chad_in, &white_point_out, &chad_out)?;
    } else if bpc {
        // Rest of intents may apply BPC.
        let black_point_in = profiles[i - 1].detect_black_point(intent, 0);
        let black_point_out = profiles[i].detect_destination_black_point(intent, 0);

        // If black points are equal, then do nothing
        if black_point_in.X != black_point_out.X
            || black_point_in.Y != black_point_out.Y
            || black_point_in.Z != black_point_out.Z
        {
            let (bm, boff) = compute_black_point_compensation(&black_point_in, &black_point_out);
            m = bm;
            off = boff;
        }
    }

    // Offset is adjusted for the XYZ 0..1 encoding: y' = M x' + Off / c.
    for k in 0..3 {
        off.0[k] /= MAX_ENCODEABLE_XYZ;
    }
    Some((m, off))
}

fn matrix_stage(m: &Mat3, off: &Vec3) -> Result<Stage> {
    let mut flat = [0.0f64; 9];
    for i in 0..9 {
        flat[i] = m.0[i / 3].0[i % 3];
    }
    Stage::alloc_matrix(3, 3, &flat, Some(&off.0))
}

/// C: static `AddConversion`. Adds the matrix and/or XYZ<->Lab stages needed between two PCS spaces. Any
/// non-PCS pair must be equal; Lab/XYZ against a non-PCS space is a mismatch (`Err(ColorspaceCheck)`).
pub fn add_conversion(
    result: &mut Pipeline,
    in_pcs: ColorSpaceSig,
    out_pcs: ColorSpaceSig,
    m: &Mat3,
    off: &Vec3,
) -> Result<()> {
    let mismatch = || cms_err!(ColorspaceCheck, "AddConversion: PCS mismatch");
    if in_pcs == ColorSpaceSig::XYZ {
        if out_pcs == ColorSpaceSig::XYZ {
            if !is_empty_layer(m, off) {
                result.insert_stage(StageLoc::End, matrix_stage(m, off)?)?;
            }
        } else if out_pcs == ColorSpaceSig::LAB {
            if !is_empty_layer(m, off) {
                result.insert_stage(StageLoc::End, matrix_stage(m, off)?)?;
            }
            result.insert_stage(StageLoc::End, Stage::alloc_xyz2lab())?;
        } else {
            return Err(mismatch());
        }
    } else if in_pcs == ColorSpaceSig::LAB {
        if out_pcs == ColorSpaceSig::XYZ {
            result.insert_stage(StageLoc::End, Stage::alloc_lab2xyz())?;
            if !is_empty_layer(m, off) {
                result.insert_stage(StageLoc::End, matrix_stage(m, off)?)?;
            }
        } else if out_pcs == ColorSpaceSig::LAB {
            if !is_empty_layer(m, off) {
                result.insert_stage(StageLoc::End, Stage::alloc_lab2xyz())?;
                result.insert_stage(StageLoc::End, matrix_stage(m, off)?)?;
                result.insert_stage(StageLoc::End, Stage::alloc_xyz2lab())?;
            }
        } else {
            return Err(mismatch());
        }
    } else if in_pcs != out_pcs {
        return Err(mismatch());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Mock {
        bp_in: CieXyz,
        bp_out: CieXyz,
    }
    impl ConversionProfile for Mock {
        fn media_white_point(&self) -> Option<CieXyz> {
            Some(D50_XYZ)
        }
        fn chad(&self) -> Option<Mat3> {
            Some(Mat3::identity())
        }
        fn detect_black_point(&self, _i: u32, _f: u32) -> CieXyz {
            self.bp_in
        }
        fn detect_destination_black_point(&self, _i: u32, _f: u32) -> CieXyz {
            self.bp_out
        }
    }

    #[test]
    fn bpc_maps_black_and_white() {
        let bi = CieXyz { X: 0.01, Y: 0.012, Z: 0.009 };
        let bo = CieXyz { X: 0.0, Y: 0.0, Z: 0.0 };
        let p = Mock { bp_in: bi, bp_out: bo };
        let (m, off) = compute_conversion(1, &[&p, &p], 1, true, 1.0).unwrap();
        // undo the XYZ encoding of the offset and check [m]*bpin + off == bpout, [m]*D50 + off == D50
        let off = Vec3::init(off.0[0] * MAX_ENCODEABLE_XYZ, off.0[1] * MAX_ENCODEABLE_XYZ, off.0[2] * MAX_ENCODEABLE_XYZ);
        let r = Mat3::eval(&m, &Vec3::init(bi.X, bi.Y, bi.Z));
        assert!((r.0[0] + off.0[0] - bo.X).abs() < 1e-12);
        let w = Mat3::eval(&m, &Vec3::init(D50_XYZ.X, D50_XYZ.Y, D50_XYZ.Z));
        assert!((w.0[1] + off.0[1] - D50_XYZ.Y).abs() < 1e-12);
        // equal black points: identity, zero offset
        let q = Mock { bp_in: bi, bp_out: bi };
        let (m, off) = compute_conversion(1, &[&q, &q], 1, true, 1.0).unwrap();
        assert_eq!(m, Mat3::identity());
        assert_eq!(off, Vec3::init(0.0, 0.0, 0.0));
    }

    #[test]
    fn absolute_full_adaptation_is_white_ratio() {
        let wi = CieXyz { X: 0.9, Y: 1.0, Z: 0.8 };
        let m = compute_absolute_intent(1.0, &wi, &Mat3::identity(), &D50_XYZ, &Mat3::identity()).unwrap();
        assert_eq!(m.0[0].0[0], wi.X / D50_XYZ.X);
        assert_eq!(m.0[0].0[1], 0.0);
    }

    #[test]
    fn chad2temp_singular_is_zero() {
        assert_eq!(chad2temp(&Mat3::default()), 0.0);
    }
}
