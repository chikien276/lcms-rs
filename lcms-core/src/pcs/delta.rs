//! Lab <-> LCh and colour difference metrics (C: src/cmspcs.c, unit pcs-lch-deltae).
//! All math is f64 in the C association order; no FMA, no `to_radians`, no powi.
use crate::math;
use crate::types::{CieLCh, CieLab};
use core::f64::consts::{LOG10_E, PI};

/// C: static `RADIANS`
#[inline]
fn radians(deg: f64) -> f64 {
    (deg * PI) / 180.
}

/// C: static `atan2deg` (degrees, 0 if a==b==0, wrapped into [0,360])
fn atan2deg(a: f64, b: f64) -> f64 {
    let mut h = if a == 0.0 && b == 0.0 { 0.0 } else { math::atan2(a, b) };
    h *= 180. / PI;
    while h > 360. {
        h -= 360.;
    }
    while h < 0.0 {
        h += 360.;
    }
    h
}

/// C: static `Sqr`
#[inline]
fn sqr(v: f64) -> f64 {
    v * v
}

/// C: `cmsLab2LCh`
pub fn lab_to_lch(lab: &CieLab) -> CieLCh {
    CieLCh { L: lab.L, C: math::pow(sqr(lab.a) + sqr(lab.b), 0.5), h: atan2deg(lab.b, lab.a) }
}

/// C: `cmsLCh2Lab`
pub fn lch_to_lab(lch: &CieLCh) -> CieLab {
    let h = (lch.h * PI) / 180.0;
    CieLab { L: lch.L, a: lch.C * math::cos(h), b: lch.C * math::sin(h) }
}

/// C: `cmsDeltaE` (dE76)
pub fn delta_e(lab1: &CieLab, lab2: &CieLab) -> f64 {
    let dl = math::fabs(lab1.L - lab2.L);
    let da = math::fabs(lab1.a - lab2.a);
    let db = math::fabs(lab1.b - lab2.b);
    math::pow(sqr(dl) + sqr(da) + sqr(db), 0.5)
}

/// C: `cmsCIE94DeltaE`
pub fn cie94_delta_e(lab1: &CieLab, lab2: &CieLab) -> f64 {
    let dl = math::fabs(lab1.L - lab2.L);
    let lch1 = lab_to_lch(lab1);
    let lch2 = lab_to_lch(lab2);
    let dc = math::fabs(lch1.C - lch2.C);
    let de = delta_e(lab1, lab2);
    let dhsq = sqr(de) - sqr(dl) - sqr(dc);
    let dh = if dhsq < 0.0 { 0.0 } else { math::pow(dhsq, 0.5) };
    let c12 = math::sqrt(lch1.C * lch2.C);
    let sc = 1.0 + (0.048 * c12);
    let sh = 1.0 + (0.014 * c12);
    math::sqrt(sqr(dl) + sqr(dc) / sqr(sc) + sqr(dh) / sqr(sh))
}

/// C: static `ComputeLBFD`
fn compute_lbfd(lab: &CieLab) -> f64 {
    let yt = if lab.L > 7.996969 {
        (sqr((lab.L + 16.0) / 116.0) * ((lab.L + 16.0) / 116.0)) * 100.0
    } else {
        100.0 * (lab.L / 903.3)
    };
    54.6 * (LOG10_E * math::log(yt + 1.5)) - 9.6
}

/// C: `cmsBFDdeltaE`
pub fn bfd_delta_e(lab1: &CieLab, lab2: &CieLab) -> f64 {
    let k = 180.0 / PI;
    let lbfd1 = compute_lbfd(lab1);
    let lbfd2 = compute_lbfd(lab2);
    let delta_l = lbfd2 - lbfd1;

    let lch1 = lab_to_lch(lab1);
    let lch2 = lab_to_lch(lab2);

    let delta_c = lch2.C - lch1.C;
    let ave_c = (lch1.C + lch2.C) / 2.0;
    let ave_h = (lch1.h + lch2.h) / 2.0;

    let de = delta_e(lab1, lab2);

    let delta_h = if sqr(de) > (sqr(lab2.L - lab1.L) + sqr(delta_c)) {
        math::sqrt(sqr(de) - sqr(lab2.L - lab1.L) - sqr(delta_c))
    } else {
        0.0
    };

    let dc = 0.035 * ave_c / (1.0 + 0.00365 * ave_c) + 0.521;
    let g = math::sqrt(sqr(sqr(ave_c)) / (sqr(sqr(ave_c)) + 14000.0));
    let t = 0.627
        + (0.055 * math::cos((ave_h - 254.0) / k) - 0.040 * math::cos((2.0 * ave_h - 136.0) / k)
            + 0.070 * math::cos((3.0 * ave_h - 31.0) / k)
            + 0.049 * math::cos((4.0 * ave_h + 114.0) / k)
            - 0.015 * math::cos((5.0 * ave_h - 103.0) / k));

    let dh = dc * (g * t + 1.0 - g);
    let rh = -0.260 * math::cos((ave_h - 308.0) / k)
        - 0.379 * math::cos((2.0 * ave_h - 160.0) / k)
        - 0.636 * math::cos((3.0 * ave_h + 254.0) / k)
        + 0.226 * math::cos((4.0 * ave_h + 140.0) / k)
        - 0.194 * math::cos((5.0 * ave_h + 280.0) / k);

    let c6 = ave_c * ave_c * ave_c * ave_c * ave_c * ave_c;
    let rc = math::sqrt(c6 / (c6 + 70000000.0));
    let rt = rh * rc;

    math::sqrt(sqr(delta_l) + sqr(delta_c / dc) + sqr(delta_h / dh) + (rt * (delta_c / dc) * (delta_h / dh)))
}

/// C: `cmsCMCdeltaE`
pub fn cmc_delta_e(lab1: &CieLab, lab2: &CieLab, l: f64, c: f64) -> f64 {
    if lab1.L == 0.0 && lab2.L == 0.0 {
        return 0.0;
    }
    let k = 180.0 / PI;
    let lch1 = lab_to_lch(lab1);
    let lch2 = lab_to_lch(lab2);

    let dl = lab2.L - lab1.L;
    let dc = lch2.C - lch1.C;
    let de = delta_e(lab1, lab2);

    let dh = if sqr(de) > (sqr(dl) + sqr(dc)) { math::sqrt(sqr(de) - sqr(dl) - sqr(dc)) } else { 0.0 };

    let t = if lch1.h > 164.0 && lch1.h < 345.0 {
        0.56 + math::fabs(0.2 * math::cos((lch1.h + 168.0) / k))
    } else {
        0.36 + math::fabs(0.4 * math::cos((lch1.h + 35.0) / k))
    };

    let sc = 0.0638 * lch1.C / (1.0 + 0.0131 * lch1.C) + 0.638;
    let mut sl = 0.040975 * lab1.L / (1.0 + 0.01765 * lab1.L);
    if lab1.L < 16.0 {
        sl = 0.511;
    }

    let c4 = lch1.C * lch1.C * lch1.C * lch1.C;
    let f = math::sqrt(c4 / (c4 + 1900.0));
    let sh = sc * (t * f + 1.0 - f);
    math::sqrt(sqr(dl / (l * sl)) + sqr(dc / (c * sc)) + sqr(dh / sh))
}

/// C: `cmsCIE2000DeltaE`
pub fn cie2000_delta_e(lab1: &CieLab, lab2: &CieLab, kl: f64, kc: f64, kh: f64) -> f64 {
    let l1 = lab1.L;
    let a1 = lab1.a;
    let b1 = lab1.b;
    let c = math::sqrt(sqr(a1) + sqr(b1));

    let ls = lab2.L;
    let as_ = lab2.a;
    let bs = lab2.b;
    let cs = math::sqrt(sqr(as_) + sqr(bs));

    let g = 0.5
        * (1.0
            - math::sqrt(
                math::pow((c + cs) / 2.0, 7.0) / (math::pow((c + cs) / 2.0, 7.0) + math::pow(25.0, 7.0)),
            ));

    let a_p = (1.0 + g) * a1;
    let b_p = b1;
    let c_p = math::sqrt(sqr(a_p) + sqr(b_p));
    let h_p = atan2deg(b_p, a_p);

    let a_ps = (1.0 + g) * as_;
    let b_ps = bs;
    let c_ps = math::sqrt(sqr(a_ps) + sqr(b_ps));
    let h_ps = atan2deg(b_ps, a_ps);

    let mean_c_p = (c_p + c_ps) / 2.0;

    let hps_plus_hp = h_ps + h_p;
    let hps_minus_hp = h_ps - h_p;

    let mean_h_p = if math::fabs(hps_minus_hp) <= 180.000001 {
        hps_plus_hp / 2.0
    } else if hps_plus_hp < 360.0 {
        (hps_plus_hp + 360.0) / 2.0
    } else {
        (hps_plus_hp - 360.0) / 2.0
    };

    let delta_h = if hps_minus_hp <= -180.000001 {
        hps_minus_hp + 360.0
    } else if hps_minus_hp > 180.0 {
        hps_minus_hp - 360.0
    } else {
        hps_minus_hp
    };
    let delta_l = ls - l1;
    let delta_c = c_ps - c_p;

    let delta_hh = 2.0 * math::sqrt(c_ps * c_p) * math::sin(radians(delta_h) / 2.0);

    let t = 1.0 - 0.17 * math::cos(radians(mean_h_p - 30.0))
        + 0.24 * math::cos(radians(2.0 * mean_h_p))
        + 0.32 * math::cos(radians(3.0 * mean_h_p + 6.0))
        - 0.2 * math::cos(radians(4.0 * mean_h_p - 63.0));

    let sl = 1.0 + (0.015 * sqr((ls + l1) / 2.0 - 50.0)) / math::sqrt(20.0 + sqr((ls + l1) / 2.0 - 50.0));
    let sc = 1.0 + 0.045 * (c_p + c_ps) / 2.0;
    let sh = 1.0 + 0.015 * ((c_ps + c_p) / 2.0) * t;

    let delta_ro = 30.0 * math::exp(-sqr((mean_h_p - 275.0) / 25.0));

    let rc = 2.0 * math::sqrt(math::pow(mean_c_p, 7.0) / (math::pow(mean_c_p, 7.0) + math::pow(25.0, 7.0)));

    let rt = -math::sin(2.0 * radians(delta_ro)) * rc;

    math::sqrt(
        sqr(delta_l / (sl * kl))
            + sqr(delta_c / (sc * kc))
            + sqr(delta_hh / (sh * kh))
            + rt * (delta_c / (sc * kc)) * (delta_hh / (sh * kh)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lch_axes() {
        let l = lab_to_lch(&CieLab { L: 50.0, a: 0.0, b: 0.0 });
        assert_eq!((l.C, l.h), (0.0, 0.0));
        assert_eq!(lab_to_lch(&CieLab { L: 1.0, a: 0.0, b: 5.0 }).h, 90.0);
        assert_eq!(lab_to_lch(&CieLab { L: 1.0, a: -5.0, b: 0.0 }).h, 180.0);
        assert_eq!(lab_to_lch(&CieLab { L: 1.0, a: 0.0, b: -5.0 }).h, 270.0);
    }

    #[test]
    fn sharma_pair1() {
        let a = CieLab { L: 50.0, a: 2.6772, b: -79.7751 };
        let b = CieLab { L: 50.0, a: 0.0, b: -82.7485 };
        let d = cie2000_delta_e(&a, &b, 1.0, 1.0, 1.0);
        assert!((d - 2.0425).abs() < 1e-4);
    }

    #[test]
    fn identical_and_cmc_zero() {
        let a = CieLab { L: 0.0, a: 1.0, b: 2.0 };
        assert_eq!(cmc_delta_e(&a, &a, 1.0, 1.0), 0.0);
        assert_eq!(delta_e(&a, &a), 0.0);
    }
}
