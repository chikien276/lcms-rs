//! XYZ <-> xyY, XYZ <-> Lab and the ICC 16-bit PCS encodings (C: src/cmspcs.c, unit pcs-xyz-lab).
//! All math is f64 in the C association order; no FMA, no `to_radians`, no cbrt.
use crate::fixed::{quick_saturate_word, s15f16_to_double};
use crate::math;
use crate::types::{CieLab, CieXyY, CieXyz, D50_XYZ};

/// C: `MAX_ENCODEABLE_XYZ`
pub const MAX_ENCODEABLE_XYZ: f64 = 1.0 + 32767.0 / 32768.0;
const MIN_ENCODEABLE_AB2: f64 = -128.0;
const MAX_ENCODEABLE_AB2: f64 = (65535.0 / 256.0) - 128.0;
const MIN_ENCODEABLE_AB4: f64 = -128.0;
const MAX_ENCODEABLE_AB4: f64 = 127.0;

/// C: `cmsXYZ2xyY`. Reciprocal-multiply as in C; a zero sum yields inf/NaN, not guarded.
pub fn xyz_to_xyy(src: &CieXyz) -> CieXyY {
    let isum = 1. / (src.X + src.Y + src.Z);
    CieXyY { x: src.X * isum, y: src.Y * isum, Y: src.Y }
}

/// C: `cmsxyY2XYZ`
pub fn xyy_to_xyz(src: &CieXyY) -> CieXyz {
    CieXyz { X: (src.x / src.y) * src.Y, Y: src.Y, Z: ((1.0 - src.x - src.y) / src.y) * src.Y }
}

/// C: static `f`
#[inline]
fn f(t: f64) -> f64 {
    const LIMIT: f64 = (24.0 / 116.0) * (24.0 / 116.0) * (24.0 / 116.0);
    if t <= LIMIT {
        (841.0 / 108.0) * t + (16.0 / 116.0)
    } else {
        math::pow(t, 1.0 / 3.0)
    }
}

/// C: static `f_1`
#[inline]
fn f_1(t: f64) -> f64 {
    const LIMIT: f64 = 24.0 / 116.0;
    if t <= LIMIT {
        return (108.0 / 841.0) * (t - (16.0 / 116.0));
    }
    t * t * t
}

/// C: `cmsXYZ2Lab`. `None` white point means D50.
pub fn xyz_to_lab(white: Option<&CieXyz>, xyz: &CieXyz) -> CieLab {
    let w = white.unwrap_or(&D50_XYZ);
    let fx = f(xyz.X / w.X);
    let fy = f(xyz.Y / w.Y);
    let fz = f(xyz.Z / w.Z);
    CieLab { L: 116.0 * fy - 16.0, a: 500.0 * (fx - fy), b: 200.0 * (fy - fz) }
}

/// C: `cmsLab2XYZ`. `None` white point means D50.
pub fn lab_to_xyz(white: Option<&CieXyz>, lab: &CieLab) -> CieXyz {
    let w = white.unwrap_or(&D50_XYZ);
    let y = (lab.L + 16.0) / 116.0;
    let x = y + 0.002 * lab.a;
    let z = y - 0.005 * lab.b;
    CieXyz { X: f_1(x) * w.X, Y: f_1(y) * w.Y, Z: f_1(z) * w.Z }
}

#[inline]
fn l2float2(v: u16) -> f64 {
    (v as f64) / 652.800
}
#[inline]
fn ab2float2(v: u16) -> f64 {
    ((v as f64) / 256.0) - 128.0
}
#[inline]
fn l2fix2(l: f64) -> u16 {
    quick_saturate_word(l * 652.8)
}
#[inline]
fn ab2fix2(ab: f64) -> u16 {
    quick_saturate_word((ab + 128.0) * 256.0)
}
#[inline]
fn l2float4(v: u16) -> f64 {
    (v as f64) / 655.35
}
#[inline]
fn ab2float4(v: u16) -> f64 {
    ((v as f64) / 257.0) - 128.0
}
#[inline]
fn l2fix4(l: f64) -> u16 {
    quick_saturate_word(l * 655.35)
}
#[inline]
fn ab2fix4(ab: f64) -> u16 {
    quick_saturate_word((ab + 128.0) * 257.0)
}

/// C: `cmsLabEncoded2FloatV2`
pub fn lab_encoded_to_float_v2(w: &[u16; 3]) -> CieLab {
    CieLab { L: l2float2(w[0]), a: ab2float2(w[1]), b: ab2float2(w[2]) }
}

/// C: `cmsLabEncoded2Float`
pub fn lab_encoded_to_float(w: &[u16; 3]) -> CieLab {
    CieLab { L: l2float4(w[0]), a: ab2float4(w[1]), b: ab2float4(w[2]) }
}

// C clamps are `if (v < min) v = min; if (v > max) v = max;` (NaN passes through).
#[inline]
fn clamp_l_v2(mut l: f64) -> f64 {
    let l_max: f64 = (0xFFFFu32 as f64 * 100.0) / (0xFF00u32 as f64);
    if l < 0.0 {
        l = 0.0;
    }
    if l > l_max {
        l = l_max;
    }
    l
}
#[inline]
fn clamp_ab_v2(mut ab: f64) -> f64 {
    if ab < MIN_ENCODEABLE_AB2 {
        ab = MIN_ENCODEABLE_AB2;
    }
    if ab > MAX_ENCODEABLE_AB2 {
        ab = MAX_ENCODEABLE_AB2;
    }
    ab
}
#[inline]
fn clamp_l_v4(mut l: f64) -> f64 {
    if l < 0.0 {
        l = 0.0;
    }
    if l > 100.0 {
        l = 100.0;
    }
    l
}
#[inline]
fn clamp_ab_v4(mut ab: f64) -> f64 {
    if ab < MIN_ENCODEABLE_AB4 {
        ab = MIN_ENCODEABLE_AB4;
    }
    if ab > MAX_ENCODEABLE_AB4 {
        ab = MAX_ENCODEABLE_AB4;
    }
    ab
}

/// C: `cmsFloat2LabEncodedV2`
pub fn float_to_lab_encoded_v2(lab: &CieLab) -> [u16; 3] {
    [l2fix2(clamp_l_v2(lab.L)), ab2fix2(clamp_ab_v2(lab.a)), ab2fix2(clamp_ab_v2(lab.b))]
}

/// C: `cmsFloat2LabEncoded`
pub fn float_to_lab_encoded(lab: &CieLab) -> [u16; 3] {
    [l2fix4(clamp_l_v4(lab.L)), ab2fix4(clamp_ab_v4(lab.a)), ab2fix4(clamp_ab_v4(lab.b))]
}

#[inline]
fn xyz2fix(d: f64) -> u16 {
    quick_saturate_word(d * 32768.0)
}

/// C: `cmsFloat2XYZEncoded` (clamp order preserved: Y<=0 zeroes all three first).
pub fn float_to_xyz_encoded(f_xyz: &CieXyz) -> [u16; 3] {
    let (mut x, mut y, mut z) = (f_xyz.X, f_xyz.Y, f_xyz.Z);
    if y <= 0.0 {
        x = 0.0;
        y = 0.0;
        z = 0.0;
    }
    if x > MAX_ENCODEABLE_XYZ {
        x = MAX_ENCODEABLE_XYZ;
    }
    if x < 0.0 {
        x = 0.0;
    }
    if y > MAX_ENCODEABLE_XYZ {
        y = MAX_ENCODEABLE_XYZ;
    }
    if y < 0.0 {
        y = 0.0;
    }
    if z > MAX_ENCODEABLE_XYZ {
        z = MAX_ENCODEABLE_XYZ;
    }
    if z < 0.0 {
        z = 0.0;
    }
    [xyz2fix(x), xyz2fix(y), xyz2fix(z)]
}

#[inline]
fn xyz2float(v: u16) -> f64 {
    s15f16_to_double(((v as i32) << 1) as i32)
}

/// C: `cmsXYZEncoded2Float`
pub fn xyz_encoded_to_float(w: &[u16; 3]) -> CieXyz {
    CieXyz { X: xyz2float(w[0]), Y: xyz2float(w[1]), Z: xyz2float(w[2]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn d50_lab_is_white() {
        let lab = xyz_to_lab(None, &D50_XYZ);
        assert!((lab.L - 100.0).abs() < 1e-9 && lab.a.abs() < 1e-9 && lab.b.abs() < 1e-9);
    }

    #[test]
    fn encodings() {
        assert_eq!(float_to_lab_encoded(&CieLab { L: 100.0, a: 0.0, b: 0.0 }), [0xFFFF, 0x8080, 0x8080]);
        assert_eq!(float_to_lab_encoded_v2(&CieLab { L: 100.0, a: 0.0, b: 0.0 })[0], 0xFF00);
        assert_eq!(float_to_xyz_encoded(&CieXyz { X: 5.0, Y: 5.0, Z: 5.0 }), [0xFFFF; 3]);
        assert_eq!(float_to_xyz_encoded(&CieXyz { X: 1.0, Y: 0.0, Z: 1.0 }), [0; 3]);
        for v in [0u16, 1, 0x8000, 0xFFFF] {
            assert_eq!(float_to_lab_encoded(&lab_encoded_to_float(&[v, v, v])), [v, v, v]);
        }
    }
}
