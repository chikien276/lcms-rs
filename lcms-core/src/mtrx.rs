//! `cmsmtrx.c`: 3-vector / 3x3 matrix helpers (f64). Expression order is kept identical to C so
//! results are bit-exact (no FMA, no reassociation).
//!
//! C out-params become return values; `cmsBool`-returning functions return `Option`.
//! Aliasing hazards of the C API (`r` aliasing an input) do not exist here.
use crate::fixed::MATRIX_DET_TOLERANCE;
use crate::math::{fabs, sqrt};
use crate::types::{Mat3, Vec3, VX, VY, VZ};

impl Vec3 {
    /// `_cmsVEC3init`
    #[inline]
    pub fn init(x: f64, y: f64, z: f64) -> Vec3 {
        Vec3([x, y, z])
    }

    /// `_cmsVEC3minus`: a - b
    #[inline]
    pub fn minus(a: &Vec3, b: &Vec3) -> Vec3 {
        Vec3([a.0[VX] - b.0[VX], a.0[VY] - b.0[VY], a.0[VZ] - b.0[VZ]])
    }

    /// `_cmsVEC3cross`: u x v
    #[inline]
    pub fn cross(u: &Vec3, v: &Vec3) -> Vec3 {
        Vec3([
            u.0[VY] * v.0[VZ] - v.0[VY] * u.0[VZ],
            u.0[VZ] * v.0[VX] - v.0[VZ] * u.0[VX],
            u.0[VX] * v.0[VY] - v.0[VX] * u.0[VY],
        ])
    }

    /// `_cmsVEC3dot`
    #[inline]
    pub fn dot(u: &Vec3, v: &Vec3) -> f64 {
        u.0[VX] * v.0[VX] + u.0[VY] * v.0[VY] + u.0[VZ] * v.0[VZ]
    }

    /// `_cmsVEC3length`
    #[inline]
    pub fn length(a: &Vec3) -> f64 {
        sqrt(a.0[VX] * a.0[VX] + a.0[VY] * a.0[VY] + a.0[VZ] * a.0[VZ])
    }

    /// `_cmsVEC3distance`
    #[inline]
    pub fn distance(a: &Vec3, b: &Vec3) -> f64 {
        let d1 = a.0[VX] - b.0[VX];
        let d2 = a.0[VY] - b.0[VY];
        let d3 = a.0[VZ] - b.0[VZ];
        sqrt(d1 * d1 + d2 * d2 + d3 * d3)
    }
}

/// C: static `CloseEnough`
#[inline]
fn close_enough(a: f64, b: f64) -> bool {
    fabs(b - a) < (1.0 / 65535.0)
}

impl Mat3 {
    /// `_cmsMAT3identity`
    pub const IDENTITY: Mat3 = Mat3([Vec3([1.0, 0.0, 0.0]), Vec3([0.0, 1.0, 0.0]), Vec3([0.0, 0.0, 1.0])]);

    /// `_cmsMAT3identity`
    #[inline]
    pub fn identity() -> Mat3 {
        Self::IDENTITY
    }

    /// `_cmsMAT3isIdentity`: every element within 1/65535 of the identity.
    pub fn is_identity(&self) -> bool {
        for i in 0..3 {
            for j in 0..3 {
                if !close_enough(self.0[i].0[j], Self::IDENTITY.0[i].0[j]) {
                    return false;
                }
            }
        }
        true
    }

    /// `_cmsMAT3per`: r = a * b
    pub fn per(a: &Mat3, b: &Mat3) -> Mat3 {
        let rc = |i: usize, j: usize| -> f64 {
            a.0[i].0[0] * b.0[0].0[j] + a.0[i].0[1] * b.0[1].0[j] + a.0[i].0[2] * b.0[2].0[j]
        };
        Mat3([
            Vec3([rc(0, 0), rc(0, 1), rc(0, 2)]),
            Vec3([rc(1, 0), rc(1, 1), rc(1, 2)]),
            Vec3([rc(2, 0), rc(2, 1), rc(2, 2)]),
        ])
    }

    /// `_cmsMAT3inverse`: `None` when `|det| < MATRIX_DET_TOLERANCE` (C returns FALSE).
    pub fn inverse(a: &Mat3) -> Option<Mat3> {
        let v = &a.0;
        let c0 = v[1].0[1] * v[2].0[2] - v[1].0[2] * v[2].0[1];
        let c1 = -v[1].0[0] * v[2].0[2] + v[1].0[2] * v[2].0[0];
        let c2 = v[1].0[0] * v[2].0[1] - v[1].0[1] * v[2].0[0];

        let det = v[0].0[0] * c0 + v[0].0[1] * c1 + v[0].0[2] * c2;

        if fabs(det) < MATRIX_DET_TOLERANCE {
            return None;
        }

        Some(Mat3([
            Vec3([
                c0 / det,
                (v[0].0[2] * v[2].0[1] - v[0].0[1] * v[2].0[2]) / det,
                (v[0].0[1] * v[1].0[2] - v[0].0[2] * v[1].0[1]) / det,
            ]),
            Vec3([
                c1 / det,
                (v[0].0[0] * v[2].0[2] - v[0].0[2] * v[2].0[0]) / det,
                (v[0].0[2] * v[1].0[0] - v[0].0[0] * v[1].0[2]) / det,
            ]),
            Vec3([
                c2 / det,
                (v[0].0[1] * v[2].0[0] - v[0].0[0] * v[2].0[1]) / det,
                (v[0].0[0] * v[1].0[1] - v[0].0[1] * v[1].0[0]) / det,
            ]),
        ]))
    }

    /// `_cmsMAT3solve`: x such that a * x = b; `None` if singular.
    pub fn solve(a: &Mat3, b: &Vec3) -> Option<Vec3> {
        let a_1 = Mat3::inverse(a)?;
        Some(Mat3::eval(&a_1, b))
    }

    /// `_cmsMAT3eval`: r = a * v
    #[inline]
    pub fn eval(a: &Mat3, v: &Vec3) -> Vec3 {
        Vec3([
            a.0[0].0[VX] * v.0[VX] + a.0[0].0[VY] * v.0[VY] + a.0[0].0[VZ] * v.0[VZ],
            a.0[1].0[VX] * v.0[VX] + a.0[1].0[VY] * v.0[VY] + a.0[1].0[VZ] * v.0[VZ],
            a.0[2].0[VX] * v.0[VX] + a.0[2].0[VY] * v.0[VY] + a.0[2].0[VZ] * v.0[VZ],
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basics() {
        let a = Vec3::init(1.0, 2.0, 3.0);
        let b = Vec3::init(4.0, 5.0, 6.0);
        assert_eq!(Vec3::dot(&a, &b), 32.0);
        assert_eq!(Vec3::cross(&a, &b), Vec3([-3.0, 6.0, -3.0]));
        assert_eq!(Vec3::minus(&b, &a), Vec3([3.0, 3.0, 3.0]));
        assert_eq!(Vec3::length(&Vec3([3.0, 4.0, 0.0])), 5.0);
        assert_eq!(Vec3::distance(&a, &a), 0.0);
        assert!(Mat3::identity().is_identity());
    }

    #[test]
    fn inverse_solve() {
        let m = Mat3([Vec3([2.0, 0.0, 0.0]), Vec3([0.0, 4.0, 0.0]), Vec3([0.0, 0.0, 8.0])]);
        let i = Mat3::inverse(&m).unwrap();
        assert!(Mat3::per(&m, &i).is_identity());
        assert_eq!(Mat3::solve(&m, &Vec3([2.0, 4.0, 8.0])), Some(Vec3([1.0, 1.0, 1.0])));
        assert!(Mat3::inverse(&Mat3::default()).is_none());
        assert!(Mat3::solve(&Mat3::default(), &Vec3::default()).is_none());
    }
}
