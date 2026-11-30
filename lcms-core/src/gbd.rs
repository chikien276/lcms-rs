//! `cmssm.c`: Gamut Boundary Descriptor (Jan Morovic's segment maxima method).
//!
//! Lab points (centred at L*=50, a=b=0) are binned into a 16x16 sector grid in spherical coordinates,
//! keeping the max-radius point per sector. The `#if 0` VRML dumper is not ported.
//! All arithmetic is f64 with the same expression shapes as C (no FMA); transcendentals go through
//! `crate::math` (libm crate), identical to the C reference build.
use crate::error::{Error, ErrorCode, Result};
use crate::fixed::MATRIX_DET_TOLERANCE;
use crate::math::{atan2, cos, fabs, floor, sin, sqrt};
use crate::types::{CieLab, Vec3, VX, VY, VZ};
use core::f64::consts::PI;

/// `SECTORS`
pub const SECTORS: usize = 16;
const SECTORS_I: i32 = SECTORS as i32;

/// `cmsSpherical`
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Spherical {
    pub r: f64,
    pub alpha: f64,
    pub theta: f64,
}

/// `GDBPointType`
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum PointType {
    #[default]
    Empty,
    Specified,
    Modeled,
}

/// `cmsGDBPoint`
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct GdbPoint {
    pub kind: PointType,
    pub p: Spherical,
}

/// `cmsLine`: P = a + t*u
#[derive(Copy, Clone, Debug, Default)]
pub struct Line {
    pub a: Vec3,
    pub u: Vec3,
}

/// `_cmsAtan2`: atan2 in degrees, always positive.
pub fn atan2_deg(y: f64, x: f64) -> f64 {
    if x == 0.0 && y == 0.0 {
        return 0.0;
    }
    let mut a = (atan2(y, x) * 180.0) / PI;
    while a < 0.0 {
        a += 360.0;
    }
    a
}

/// `ToSpherical`
pub fn to_spherical(v: &Vec3) -> Spherical {
    let l = v.0[VX];
    let a = v.0[VY];
    let b = v.0[VZ];
    let r = sqrt(l * l + a * a + b * b);
    if r == 0.0 {
        return Spherical { r, alpha: 0.0, theta: 0.0 };
    }
    Spherical { r, alpha: atan2_deg(a, b), theta: atan2_deg(sqrt(a * a + b * b), l) }
}

/// `ToCartesian`
pub fn to_cartesian(sp: &Spherical) -> Vec3 {
    let sin_alpha = sin((PI * sp.alpha) / 180.0);
    let cos_alpha = cos((PI * sp.alpha) / 180.0);
    let sin_theta = sin((PI * sp.theta) / 180.0);
    let cos_theta = cos((PI * sp.theta) / 180.0);
    let a = sp.r * sin_theta * sin_alpha;
    let b = sp.r * sin_theta * cos_alpha;
    let l = sp.r * cos_theta;
    Vec3([l, a, b])
}

/// `QuantizeToSector`: returns (alpha, theta); saturates to the last sector.
pub fn quantize_to_sector(sp: &Spherical) -> (i32, i32) {
    let mut alpha = floor((sp.alpha * (SECTORS as f64)) / 360.0) as i32;
    let mut theta = floor((sp.theta * (SECTORS as f64)) / 180.0) as i32;
    if alpha >= SECTORS_I {
        alpha = SECTORS_I - 1;
    }
    if theta >= SECTORS_I {
        theta = SECTORS_I - 1;
    }
    (alpha, theta)
}

/// `LineOf2Points`
pub fn line_of_2_points(a: &Vec3, b: &Vec3) -> Line {
    Line {
        a: Vec3::init(a.0[VX], a.0[VY], a.0[VZ]),
        u: Vec3::init(b.0[VX] - a.0[VX], b.0[VY] - a.0[VY], b.0[VZ] - a.0[VZ]),
    }
}

/// `GetPointOfLine`
pub fn get_point_of_line(line: &Line, t: f64) -> Vec3 {
    Vec3([line.a.0[VX] + t * line.u.0[VX], line.a.0[VY] + t * line.u.0[VY], line.a.0[VZ] + t * line.u.0[VZ]])
}

/// `ClosestLineToLine` (softSurfer): closest point on `line1` to the segment `line2`. Always succeeds in C.
pub fn closest_line_to_line(line1: &Line, line2: &Line) -> Vec3 {
    let w0 = Vec3::minus(&line1.a, &line2.a);

    let a = Vec3::dot(&line1.u, &line1.u);
    let b = Vec3::dot(&line1.u, &line2.u);
    let c = Vec3::dot(&line2.u, &line2.u);
    let d = Vec3::dot(&line1.u, &w0);
    let e = Vec3::dot(&line2.u, &w0);

    let dd = a * c - b * b;
    let mut sd = dd;
    let mut td = dd;
    let mut sn;
    let mut tn;

    if dd < MATRIX_DET_TOLERANCE {
        sn = 0.0;
        sd = 1.0;
        tn = e;
        td = c;
    } else {
        sn = b * e - c * d;
        tn = a * e - b * d;

        if sn < 0.0 {
            sn = 0.0;
            tn = e;
            td = c;
        } else if sn > sd {
            sn = sd;
            tn = e + b;
            td = c;
        }
    }

    if tn < 0.0 {
        tn = 0.0;
        if -d < 0.0 {
            sn = 0.0;
        } else if -d > a {
            sn = sd;
        } else {
            sn = -d;
            sd = a;
        }
    } else if tn > td {
        tn = td;
        if (-d + b) < 0.0 {
            sn = 0.0;
        } else if (-d + b) > a {
            sn = sd;
        } else {
            sn = -d + b;
            sd = a;
        }
    }
    let _ = tn;
    let sc = if fabs(sn) < MATRIX_DET_TOLERANCE { 0.0 } else { sn / sd };

    get_point_of_line(line1, sc)
}

/// `Spiral` table: (AdvX (alpha), AdvY (theta))
const SPIRAL: [(i32, i32); 24] = [
    (0, -1),
    (1, -1),
    (1, 0),
    (1, 1),
    (0, 1),
    (-1, 1),
    (-1, 0),
    (-1, -1),
    (-1, -2),
    (0, -2),
    (1, -2),
    (2, -2),
    (2, -1),
    (2, 0),
    (2, 1),
    (2, 2),
    (1, 2),
    (0, 2),
    (-1, 2),
    (-2, 2),
    (-2, 1),
    (-2, 0),
    (-2, -1),
    (-2, -2),
];

/// `cmsGDB`: gamut boundary descriptor. Indexed `[theta][alpha]`.
#[derive(Clone, Debug)]
pub struct Gdb {
    gamut: [[GdbPoint; SECTORS]; SECTORS],
}

impl Default for Gdb {
    fn default() -> Self {
        Self::new()
    }
}

impl Gdb {
    /// `cmsGBDAlloc` (Drop replaces `cmsGBDFree`).
    pub fn new() -> Gdb {
        Gdb { gamut: [[GdbPoint::default(); SECTORS]; SECTORS] }
    }

    /// Read-only access to a sector (`theta`, `alpha` in 0..16).
    pub fn sector(&self, theta: usize, alpha: usize) -> &GdbPoint {
        &self.gamut[theta][alpha]
    }

    /// `GetPoint`: sector indices (theta, alpha) and spherical coordinates of a Lab value.
    fn get_point(&self, lab: &CieLab) -> Result<((usize, usize), Spherical)> {
        let v = Vec3::init(lab.L - 50.0, lab.a, lab.b);
        let sp = to_spherical(&v);

        if sp.r < 0.0 || sp.alpha < 0.0 || sp.theta < 0.0 {
            return Err(Error::new(ErrorCode::Range, "spherical value out of range"));
        }

        let (alpha, theta) = quantize_to_sector(&sp);

        if alpha < 0 || theta < 0 || alpha >= SECTORS_I || theta >= SECTORS_I {
            return Err(Error::new(ErrorCode::Range, " quadrant out of range"));
        }
        Ok(((theta as usize, alpha as usize), sp))
    }

    /// `cmsGDBAddPoint`
    pub fn add_point(&mut self, lab: &CieLab) -> Result<()> {
        let ((t, a), sp) = self.get_point(lab)?;
        let ptr = &mut self.gamut[t][a];
        if ptr.kind == PointType::Empty {
            ptr.kind = PointType::Specified;
            ptr.p = sp;
        } else if sp.r > ptr.p.r {
            ptr.kind = PointType::Specified;
            ptr.p = sp;
        }
        Ok(())
    }

    /// `cmsGDBCheckPoint` (C returns FALSE on range error; so do we).
    pub fn check_point(&self, lab: &CieLab) -> bool {
        match self.get_point(lab) {
            Err(_) => false,
            Ok(((t, a), sp)) => {
                let ptr = &self.gamut[t][a];
                if ptr.kind == PointType::Empty {
                    return false;
                }
                sp.r <= ptr.p.r
            }
        }
    }

    /// `FindNearSectors`: non-empty neighbours in spiral order (copies; the target sector is empty so is never listed).
    fn find_near_sectors(&self, alpha: i32, theta: i32) -> ([Spherical; 24], usize) {
        let mut close = [Spherical::default(); 24];
        let mut n = 0;
        for &(adv_x, adv_y) in SPIRAL.iter() {
            let mut a = alpha + adv_x;
            let mut t = theta + adv_y;
            a %= SECTORS_I;
            t %= SECTORS_I;
            if a < 0 {
                a += SECTORS_I;
            }
            if t < 0 {
                t += SECTORS_I;
            }
            let pt = &self.gamut[t as usize][a as usize];
            if pt.kind != PointType::Empty {
                close[n] = pt.p;
                n += 1;
            }
        }
        (close, n)
    }

    /// `InterpolateMissingSector`
    fn interpolate_missing_sector(&mut self, alpha: i32, theta: i32) {
        if self.gamut[theta as usize][alpha as usize].kind != PointType::Empty {
            return;
        }
        let (close, n) = self.find_near_sectors(alpha, theta);

        let sp = Spherical {
            alpha: ((alpha as f64 + 0.5) * 360.0) / (SECTORS as f64),
            theta: ((theta as f64 + 0.5) * 180.0) / (SECTORS as f64),
            r: 50.0,
        };
        let lab = to_cartesian(&sp);
        let centre = Vec3::init(50.0, 0.0, 0.0);
        let ray = line_of_2_points(&lab, &centre);

        let mut closel = Spherical::default();

        for k in 0..n {
            for m in (k + 1)..n {
                let a1 = to_cartesian(&close[k]);
                let a2 = to_cartesian(&close[m]);
                let edge = line_of_2_points(&a1, &a2);
                let temp = closest_line_to_line(&ray, &edge);
                let templ = to_spherical(&temp);

                let th = theta as f64;
                let al = alpha as f64;
                let s = SECTORS as f64;
                if templ.r > closel.r
                    && templ.theta >= (th * 180.0 / s)
                    && templ.theta <= ((th + 1.0) * 180.0 / s)
                    && templ.alpha >= (al * 360.0 / s)
                    && templ.alpha <= ((al + 1.0) * 360.0 / s)
                {
                    closel = templ;
                }
            }
        }

        let slot = &mut self.gamut[theta as usize][alpha as usize];
        slot.p = closel;
        slot.kind = PointType::Modeled;
    }

    /// `cmsGDBCompute` (`dwFlags` is unused in C and omitted).
    pub fn compute(&mut self) -> Result<()> {
        for alpha in 0..SECTORS_I {
            self.interpolate_missing_sector(alpha, 0);
        }
        for alpha in 0..SECTORS_I {
            self.interpolate_missing_sector(alpha, SECTORS_I - 1);
        }
        for theta in 1..SECTORS_I {
            for alpha in 0..SECTORS_I {
                self.interpolate_missing_sector(alpha, theta);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_check_false() {
        let g = Gdb::new();
        assert!(!g.check_point(&CieLab { L: 50.0, a: 10.0, b: 10.0 }));
    }

    #[test]
    fn add_check_compute() {
        let mut g = Gdb::new();
        g.add_point(&CieLab { L: 50.0, a: 30.0, b: 0.0 }).unwrap();
        assert!(g.check_point(&CieLab { L: 50.0, a: 20.0, b: 0.0 }));
        assert!(!g.check_point(&CieLab { L: 50.0, a: 40.0, b: 0.0 }));
        g.compute().unwrap();
        assert_eq!(g.sector(0, 0).kind, PointType::Modeled);
    }

    #[test]
    fn atan2_range() {
        assert_eq!(atan2_deg(0.0, 0.0), 0.0);
        assert_eq!(atan2_deg(-0.0, -1.0), 180.0);
        assert!((atan2_deg(-1.0, 0.0) - 270.0).abs() < 1e-12);
    }
}
