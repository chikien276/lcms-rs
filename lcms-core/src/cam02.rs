//! CIECAM02 appearance model (`cmscam02.c`).
//!
//! Unit `cam02-kernel`: the numerical helpers (the C `static` functions) and the `CAM02COLOR` /
//! `cmsCIECAM02` state structs. Unit `cam02-api` adds `ViewingConditions`, `Surround`, `Cam02::new`
//! (`cmsCIECAM02Init`), `Cam02::forward` (`cmsCIECAM02Forward`) and `Cam02::reverse`
//! (`cmsCIECAM02Reverse`) on top. `cmsCIECAM02Done` is `Drop`, which the model does not need (it owns no memory).
//!
//! FIDELITY: all arithmetic is binary64 with the exact expression grouping of the C source (no
//! `mul_add`). The truncated pi `3.141592654` is used on purpose, never `core::f64::consts::PI`.

use crate::math::{atan, cos, exp, fabs, pow, sin};
use crate::types::{CieJCh, CieXyz};

/// Truncated pi, exactly as written in `cmscam02.c`.
#[allow(clippy::approx_constant)] // C uses the truncated literal 3.141592654 (fidelity)
const PI_TRUNC: f64 = 3.141592654;

/// `CAM02COLOR`. Unused C fields (`abC`, `abs`, `abM`) are dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cam02Color {
    pub xyz: [f64; 3],
    pub rgb: [f64; 3],
    pub rgbc: [f64; 3],
    pub rgbp: [f64; 3],
    pub rgbpa: [f64; 3],
    pub a: f64,
    pub b: f64,
    pub h: f64,
    pub e: f64,
    /// C `H` (hue quadrature)
    pub big_h: f64,
    /// C `A`
    pub big_a: f64,
    /// C `J`
    pub j: f64,
    /// C `Q`
    pub q: f64,
    pub s: f64,
    pub t: f64,
    /// C `C`
    pub c: f64,
    /// C `M`
    pub m: f64,
}

/// `cmsCIECAM02` model state (ContextID dropped). `surround` is the raw C `u32`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cam02 {
    pub adopted_white: Cam02Color,
    pub la: f64,
    pub yb: f64,
    pub f: f64,
    pub c: f64,
    pub nc: f64,
    pub surround: u32,
    pub n: f64,
    pub nbb: f64,
    pub ncb: f64,
    pub z: f64,
    pub fl: f64,
    pub d: f64,
}

/// C: static `compute_n`
pub fn compute_n(m: &Cam02) -> f64 {
    m.yb / m.adopted_white.xyz[1]
}

/// C: static `compute_z`
pub fn compute_z(m: &Cam02) -> f64 {
    1.48 + pow(m.n, 0.5)
}

/// C: static `computeNbb`
pub fn compute_nbb(m: &Cam02) -> f64 {
    0.725 * pow(1.0 / m.n, 0.2)
}

/// C: static `computeFL`
pub fn compute_fl(m: &Cam02) -> f64 {
    let k = 1.0 / ((5.0 * m.la) + 1.0);
    0.2 * pow(k, 4.0) * (5.0 * m.la) + 0.1 * (pow(1.0 - pow(k, 4.0), 2.0)) * (pow(5.0 * m.la, 1.0 / 3.0))
}

/// C: static `computeD`
pub fn compute_d(m: &Cam02) -> f64 {
    let temp = 1.0 - ((1.0 / 3.6) * exp((-m.la - 42.0) / 92.0));
    m.f * temp
}

/// C: static `XYZtoCAT02`
pub fn xyz_to_cat02(mut clr: Cam02Color) -> Cam02Color {
    clr.rgb[0] = (clr.xyz[0] * 0.7328) + (clr.xyz[1] * 0.4296) + (clr.xyz[2] * -0.1624);
    clr.rgb[1] = (clr.xyz[0] * -0.7036) + (clr.xyz[1] * 1.6975) + (clr.xyz[2] * 0.0061);
    clr.rgb[2] = (clr.xyz[0] * 0.0030) + (clr.xyz[1] * 0.0136) + (clr.xyz[2] * 0.9834);
    clr
}

/// C: static `ChromaticAdaptation`
pub fn chromatic_adaptation(mut clr: Cam02Color, m: &Cam02) -> Cam02Color {
    for i in 0..3 {
        clr.rgbc[i] = ((m.adopted_white.xyz[1] * (m.d / m.adopted_white.rgb[i])) + (1.0 - m.d)) * clr.rgb[i];
    }
    clr
}

/// C: static `CAT02toHPE`
pub fn cat02_to_hpe(mut clr: Cam02Color) -> Cam02Color {
    let mm: [f64; 9] = [
        (0.38971 * 1.096124) + (0.68898 * 0.454369) + (-0.07868 * -0.009628),
        (0.38971 * -0.278869) + (0.68898 * 0.473533) + (-0.07868 * -0.005698),
        (0.38971 * 0.182745) + (0.68898 * 0.072098) + (-0.07868 * 1.015326),
        (-0.22981 * 1.096124) + (1.18340 * 0.454369) + (0.04641 * -0.009628),
        (-0.22981 * -0.278869) + (1.18340 * 0.473533) + (0.04641 * -0.005698),
        (-0.22981 * 0.182745) + (1.18340 * 0.072098) + (0.04641 * 1.015326),
        -0.009628,
        -0.005698,
        1.015326,
    ];
    clr.rgbp[0] = (clr.rgbc[0] * mm[0]) + (clr.rgbc[1] * mm[1]) + (clr.rgbc[2] * mm[2]);
    clr.rgbp[1] = (clr.rgbc[0] * mm[3]) + (clr.rgbc[1] * mm[4]) + (clr.rgbc[2] * mm[5]);
    clr.rgbp[2] = (clr.rgbc[0] * mm[6]) + (clr.rgbc[1] * mm[7]) + (clr.rgbc[2] * mm[8]);
    clr
}

/// C: static `NonlinearCompression`
pub fn nonlinear_compression(mut clr: Cam02Color, m: &Cam02) -> Cam02Color {
    for i in 0..3 {
        if clr.rgbp[i] < 0.0 {
            let temp = pow(-1.0 * m.fl * clr.rgbp[i] / 100.0, 0.42);
            clr.rgbpa[i] = (-1.0 * 400.0 * temp) / (temp + 27.13) + 0.1;
        } else {
            let temp = pow(m.fl * clr.rgbp[i] / 100.0, 0.42);
            clr.rgbpa[i] = (400.0 * temp) / (temp + 27.13) + 0.1;
        }
    }
    clr.big_a = (((2.0 * clr.rgbpa[0]) + clr.rgbpa[1] + (clr.rgbpa[2] / 20.0)) - 0.305) * m.nbb;
    clr
}

/// C: static `ComputeCorrelates`
pub fn compute_correlates(mut clr: Cam02Color, m: &Cam02) -> Cam02Color {
    let a = clr.rgbpa[0] - (12.0 * clr.rgbpa[1] / 11.0) + (clr.rgbpa[2] / 11.0);
    let b = (clr.rgbpa[0] + clr.rgbpa[1] - (2.0 * clr.rgbpa[2])) / 9.0;

    let r2d = 180.0 / PI_TRUNC;
    if a == 0.0 {
        if b == 0.0 {
            clr.h = 0.0;
        } else if b > 0.0 {
            clr.h = 90.0;
        } else {
            clr.h = 270.0;
        }
    } else if a > 0.0 {
        let temp = b / a;
        if b > 0.0 {
            clr.h = r2d * atan(temp);
        } else if b == 0.0 {
            clr.h = 0.0;
        } else {
            clr.h = (r2d * atan(temp)) + 360.0;
        }
    } else {
        let temp = b / a;
        clr.h = (r2d * atan(temp)) + 180.0;
    }

    let d2r = PI_TRUNC / 180.0;
    let e = ((12500.0 / 13.0) * m.nc * m.ncb) * (cos(clr.h * d2r + 2.0) + 3.8);

    let temp;
    if clr.h < 20.14 {
        temp = ((clr.h + 122.47) / 1.2) + ((20.14 - clr.h) / 0.8);
        clr.big_h = 300.0 + (100.0 * ((clr.h + 122.47) / 1.2)) / temp;
    } else if clr.h < 90.0 {
        temp = ((clr.h - 20.14) / 0.8) + ((90.00 - clr.h) / 0.7);
        clr.big_h = (100.0 * ((clr.h - 20.14) / 0.8)) / temp;
    } else if clr.h < 164.25 {
        temp = ((clr.h - 90.00) / 0.7) + ((164.25 - clr.h) / 1.0);
        clr.big_h = 100.0 + ((100.0 * ((clr.h - 90.00) / 0.7)) / temp);
    } else if clr.h < 237.53 {
        temp = ((clr.h - 164.25) / 1.0) + ((237.53 - clr.h) / 1.2);
        clr.big_h = 200.0 + ((100.0 * ((clr.h - 164.25) / 1.0)) / temp);
    } else {
        temp = ((clr.h - 237.53) / 1.2) + ((360.0 - clr.h + 20.14) / 0.8);
        clr.big_h = 300.0 + ((100.0 * ((clr.h - 237.53) / 1.2)) / temp);
    }

    clr.j = 100.0 * pow(clr.big_a / m.adopted_white.big_a, m.c * m.z);

    clr.q = (4.0 / m.c) * pow(clr.j / 100.0, 0.5) * (m.adopted_white.big_a + 4.0) * pow(m.fl, 0.25);

    let t =
        (e * pow((a * a) + (b * b), 0.5)) / (clr.rgbpa[0] + clr.rgbpa[1] + ((21.0 / 20.0) * clr.rgbpa[2]));

    clr.c = pow(t, 0.9) * pow(clr.j / 100.0, 0.5) * pow(1.64 - pow(0.29, m.n), 0.73);

    clr.m = clr.c * pow(m.fl, 0.25);
    clr.s = 100.0 * pow(clr.m / clr.q, 0.5);

    // C keeps e and t as locals; stored here for inspection only.
    clr.e = e;
    clr.t = t;
    clr
}

/// C: static `InverseCorrelates`
pub fn inverse_correlates(mut clr: Cam02Color, m: &Cam02) -> Cam02Color {
    let d2r = PI_TRUNC / 180.0;

    let t = pow(clr.c / (pow(clr.j / 100.0, 0.5) * (pow(1.64 - pow(0.29, m.n), 0.73))), 1.0 / 0.9);
    let e = ((12500.0 / 13.0) * m.nc * m.ncb) * (cos(clr.h * d2r + 2.0) + 3.8);

    clr.big_a = m.adopted_white.big_a * pow(clr.j / 100.0, 1.0 / (m.c * m.z));

    let p2 = (clr.big_a / m.nbb) + 0.305;

    if t <= 0.0 {
        // special case from spec notes, avoid divide by zero
        clr.a = 0.0;
        clr.b = 0.0;
    } else {
        let hr = clr.h * d2r;
        let p1 = e / t;
        let p3 = 21.0 / 20.0;

        if fabs(sin(hr)) >= fabs(cos(hr)) {
            let p4 = p1 / sin(hr);
            clr.b = (p2 * (2.0 + p3) * (460.0 / 1403.0))
                / (p4 + (2.0 + p3) * (220.0 / 1403.0) * (cos(hr) / sin(hr)) - (27.0 / 1403.0)
                    + p3 * (6300.0 / 1403.0));
            clr.a = clr.b * (cos(hr) / sin(hr));
        } else {
            let p5 = p1 / cos(hr);
            clr.a = (p2 * (2.0 + p3) * (460.0 / 1403.0))
                / (p5 + (2.0 + p3) * (220.0 / 1403.0)
                    - ((27.0 / 1403.0) - p3 * (6300.0 / 1403.0)) * (sin(hr) / cos(hr)));
            clr.b = clr.a * (sin(hr) / cos(hr));
        }
    }

    clr.rgbpa[0] = ((460.0 / 1403.0) * p2) + ((451.0 / 1403.0) * clr.a) + ((288.0 / 1403.0) * clr.b);
    clr.rgbpa[1] = ((460.0 / 1403.0) * p2) - ((891.0 / 1403.0) * clr.a) - ((261.0 / 1403.0) * clr.b);
    clr.rgbpa[2] = ((460.0 / 1403.0) * p2) - ((220.0 / 1403.0) * clr.a) - ((6300.0 / 1403.0) * clr.b);
    clr
}

/// C: static `InverseNonlinearity`
pub fn inverse_nonlinearity(mut clr: Cam02Color, m: &Cam02) -> Cam02Color {
    for i in 0..3 {
        let c1 = if (clr.rgbpa[i] - 0.1) < 0.0 { -1.0 } else { 1.0 };
        clr.rgbp[i] = c1
            * (100.0 / m.fl)
            * pow((27.13 * fabs(clr.rgbpa[i] - 0.1)) / (400.0 - fabs(clr.rgbpa[i] - 0.1)), 1.0 / 0.42);
    }
    clr
}

/// C: static `HPEtoCAT02`
pub fn hpe_to_cat02(mut clr: Cam02Color) -> Cam02Color {
    let mm: [f64; 9] = [
        (0.7328 * 1.910197) + (0.4296 * 0.370950),
        (0.7328 * -1.112124) + (0.4296 * 0.629054),
        (0.7328 * 0.201908) + (0.4296 * 0.000008) - 0.1624,
        (-0.7036 * 1.910197) + (1.6975 * 0.370950),
        (-0.7036 * -1.112124) + (1.6975 * 0.629054),
        (-0.7036 * 0.201908) + (1.6975 * 0.000008) + 0.0061,
        (0.0030 * 1.910197) + (0.0136 * 0.370950),
        (0.0030 * -1.112124) + (0.0136 * 0.629054),
        (0.0030 * 0.201908) + (0.0136 * 0.000008) + 0.9834,
    ];
    clr.rgbc[0] = (clr.rgbp[0] * mm[0]) + (clr.rgbp[1] * mm[1]) + (clr.rgbp[2] * mm[2]);
    clr.rgbc[1] = (clr.rgbp[0] * mm[3]) + (clr.rgbp[1] * mm[4]) + (clr.rgbp[2] * mm[5]);
    clr.rgbc[2] = (clr.rgbp[0] * mm[6]) + (clr.rgbp[1] * mm[7]) + (clr.rgbp[2] * mm[8]);
    clr
}

/// C: static `InverseChromaticAdaptation`
pub fn inverse_chromatic_adaptation(mut clr: Cam02Color, m: &Cam02) -> Cam02Color {
    for i in 0..3 {
        clr.rgb[i] = clr.rgbc[i] / (((m.adopted_white.xyz[1] * m.d / m.adopted_white.rgb[i]) + 1.0) - m.d);
    }
    clr
}

/// C: static `CAT02toXYZ`
pub fn cat02_to_xyz(mut clr: Cam02Color) -> Cam02Color {
    clr.xyz[0] = (clr.rgb[0] * 1.096124) + (clr.rgb[1] * -0.278869) + (clr.rgb[2] * 0.182745);
    clr.xyz[1] = (clr.rgb[0] * 0.454369) + (clr.rgb[1] * 0.473533) + (clr.rgb[2] * 0.072098);
    clr.xyz[2] = (clr.rgb[0] * -0.009628) + (clr.rgb[1] * -0.005698) + (clr.rgb[2] * 1.015326);
    clr
}

/// C: `D_CALCULATE` (lcms2.h, `(-1)`). `ViewingConditions::d_value == D_CALCULATE` (exact `==`) asks
/// `Cam02::new` to compute D from the adapting luminance. Any other value, including other negatives, is used as D.
pub const D_CALCULATE: f64 = -1.0;

/// C: `AVG_SURROUND`, `DIM_SURROUND`, `DARK_SURROUND`, `CUTSHEET_SURROUND` (lcms2.h).
/// Any other raw `u32` falls into the C `default:` branch, which is the average surround.
#[repr(u32)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Surround {
    #[default]
    Average = 1,
    Dim = 2,
    Dark = 3,
    CutSheet = 4,
}

impl Surround {
    /// Maps a raw C surround value. Unknown values (including 0) become `Average`, as in C's `default:`.
    pub fn from_u32(v: u32) -> Surround {
        match v {
            2 => Surround::Dim,
            3 => Surround::Dark,
            4 => Surround::CutSheet,
            _ => Surround::Average,
        }
    }

    /// `(F, c, Nc)` for this surround, copied from `cmsCIECAM02Init`.
    fn parameters(self) -> (f64, f64, f64) {
        match self {
            Surround::CutSheet => (0.8, 0.41, 0.8),
            Surround::Dark => (0.8, 0.525, 0.8),
            Surround::Dim => (0.9, 0.59, 0.95),
            Surround::Average => (1.0, 0.69, 1.0),
        }
    }
}

/// C: `cmsViewingConditions` (CAM model viewing conditions, not the ICC tag type).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewingConditions {
    /// C `whitePoint`
    pub white_point: CieXyz,
    /// C `Yb`
    pub yb: f64,
    /// C `La`
    pub la: f64,
    /// C `surround`
    pub surround: Surround,
    /// C `D_value`. `D_CALCULATE` (-1.0) means "compute D".
    pub d_value: f64,
}

impl Cam02 {
    /// C: `cmsCIECAM02Init`. There is no failure path (the C allocation is gone), so this is infallible.
    pub fn new(vc: &ViewingConditions) -> Cam02 {
        let (f, c, nc) = vc.surround.parameters();
        let mut m = Cam02 {
            adopted_white: Cam02Color {
                xyz: [vc.white_point.X, vc.white_point.Y, vc.white_point.Z],
                ..Default::default()
            },
            la: vc.la,
            yb: vc.yb,
            f,
            c,
            nc,
            surround: vc.surround as u32,
            d: vc.d_value,
            ..Default::default()
        };

        m.n = compute_n(&m);
        m.z = compute_z(&m);
        m.nbb = compute_nbb(&m);
        m.fl = compute_fl(&m);

        if m.d == D_CALCULATE {
            m.d = compute_d(&m);
        }

        m.ncb = m.nbb;

        // Each step stores its result back into the model, so the next one reads the updated white
        // (C does the same: `lpMod->adoptedWhite = f(lpMod->adoptedWhite, lpMod)`).
        m.adopted_white = xyz_to_cat02(m.adopted_white);
        m.adopted_white = chromatic_adaptation(m.adopted_white, &m);
        m.adopted_white = cat02_to_hpe(m.adopted_white);
        m.adopted_white = nonlinear_compression(m.adopted_white, &m);
        m
    }

    /// C: `cmsCIECAM02Forward`. XYZ to CIECAM02 J, C, h.
    pub fn forward(&self, xyz: CieXyz) -> CieJCh {
        let mut clr = Cam02Color { xyz: [xyz.X, xyz.Y, xyz.Z], ..Default::default() };
        clr = xyz_to_cat02(clr);
        clr = chromatic_adaptation(clr, self);
        clr = cat02_to_hpe(clr);
        clr = nonlinear_compression(clr, self);
        clr = compute_correlates(clr, self);
        CieJCh { J: clr.j, C: clr.c, h: clr.h }
    }

    /// C: `cmsCIECAM02Reverse`. CIECAM02 J, C, h to XYZ.
    pub fn reverse(&self, jch: CieJCh) -> CieXyz {
        let mut clr = Cam02Color { j: jch.J, c: jch.C, h: jch.h, ..Default::default() };
        clr = inverse_correlates(clr, self);
        clr = inverse_nonlinearity(clr, self);
        clr = hpe_to_cat02(clr);
        clr = inverse_chromatic_adaptation(clr, self);
        clr = cat02_to_xyz(clr);
        CieXyz { X: clr.xyz[0], Y: clr.xyz[1], Z: clr.xyz[2] }
    }
}

#[cfg(test)]
mod api_tests {
    use super::*;

    fn vc(wp: [f64; 3], surround: Surround, d: f64) -> ViewingConditions {
        ViewingConditions {
            white_point: CieXyz { X: wp[0], Y: wp[1], Z: wp[2] },
            yb: 20.0,
            la: 63.66,
            surround,
            d_value: d,
        }
    }

    const D65: [f64; 3] = [0.9505, 1.0, 1.089];

    #[test]
    fn surround_from_u32_default_is_average() {
        assert_eq!(Surround::from_u32(0), Surround::Average);
        assert_eq!(Surround::from_u32(1), Surround::Average);
        assert_eq!(Surround::from_u32(99), Surround::Average);
        assert_eq!(Surround::from_u32(2), Surround::Dim);
        assert_eq!(Surround::from_u32(3), Surround::Dark);
        assert_eq!(Surround::from_u32(4), Surround::CutSheet);
    }

    #[test]
    fn surround_parameters_table() {
        let cases = [
            (Surround::CutSheet, 0.8, 0.41, 0.8),
            (Surround::Dark, 0.8, 0.525, 0.8),
            (Surround::Dim, 0.9, 0.59, 0.95),
            (Surround::Average, 1.0, 0.69, 1.0),
        ];
        for (s, f, c, nc) in cases {
            let m = Cam02::new(&vc(D65, s, D_CALCULATE));
            assert_eq!((m.f, m.c, m.nc), (f, c, nc), "{s:?}");
            assert_eq!(m.surround, s as u32);
        }
    }

    #[test]
    fn d_calculate_sentinel() {
        // -1.0 computes D (0 < D <= 1 for these inputs); any other value is stored verbatim.
        let calc = Cam02::new(&vc(D65, Surround::Average, D_CALCULATE));
        assert!(calc.d > 0.0 && calc.d <= 1.0, "d={}", calc.d);
        let mut tmp = Cam02::new(&vc(D65, Surround::Average, 0.0));
        assert_eq!(tmp.d, 0.0);
        tmp = Cam02::new(&vc(D65, Surround::Average, -2.0));
        assert_eq!(tmp.d, -2.0);
        tmp = Cam02::new(&vc(D65, Surround::Average, 0.5));
        assert_eq!(tmp.d, 0.5);
    }

    #[test]
    fn white_has_j_100_and_no_chroma() {
        let m = Cam02::new(&vc(D65, Surround::Average, D_CALCULATE));
        let jch = m.forward(CieXyz { X: D65[0], Y: D65[1], Z: D65[2] });
        // The white goes through the same pipeline as adopted_white, so A matches exactly and J = 100.
        // C is not zero: with D < 1 the adaptation is partial, so the white keeps some residual chroma.
        assert_eq!(jch.J, 100.0);
        assert!(jch.C.is_finite() && jch.C < 5.0, "C={}", jch.C);
    }

    #[test]
    fn forward_reverse_roundtrip() {
        let m = Cam02::new(&vc(D65, Surround::Average, D_CALCULATE));
        for xyz in [[0.3, 0.4, 0.2], [0.1, 0.05, 0.02], [0.7, 0.8, 0.9], [0.95, 1.0, 1.09]] {
            let jch = m.forward(CieXyz { X: xyz[0], Y: xyz[1], Z: xyz[2] });
            let back = m.reverse(jch);
            for (got, want) in [back.X, back.Y, back.Z].into_iter().zip(xyz) {
                assert!((got - want).abs() < 1e-3, "{xyz:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn model_is_send_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<Cam02>();
        assert_send_sync::<ViewingConditions>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> Cam02 {
        let mut m =
            Cam02 { la: 63.66, yb: 20.0, f: 1.0, c: 0.69, nc: 1.0, surround: 1, ..Default::default() };
        m.adopted_white.xyz = [0.9505, 1.0, 1.089];
        m.n = compute_n(&m);
        m.z = compute_z(&m);
        m.nbb = compute_nbb(&m);
        m.fl = compute_fl(&m);
        m.d = compute_d(&m);
        m.ncb = m.nbb;
        // as in cmsCIECAM02Init: each step updates the model's own white in place
        m.adopted_white = xyz_to_cat02(m.adopted_white);
        m.adopted_white = chromatic_adaptation(m.adopted_white, &m);
        m.adopted_white = cat02_to_hpe(m.adopted_white);
        m.adopted_white = nonlinear_compression(m.adopted_white, &m);
        m
    }

    #[test]
    fn roundtrip() {
        let m = model();
        let mut c = Cam02Color::default();
        c.xyz = [0.3, 0.4, 0.2];
        let c = xyz_to_cat02(c);
        let c = chromatic_adaptation(c, &m);
        let c = cat02_to_hpe(c);
        let c = nonlinear_compression(c, &m);
        let c = compute_correlates(c, &m);
        let mut r = Cam02Color { j: c.j, c: c.c, h: c.h, ..Default::default() };
        r = inverse_correlates(r, &m);
        r = inverse_nonlinearity(r, &m);
        r = hpe_to_cat02(r);
        r = inverse_chromatic_adaptation(r, &m);
        r = cat02_to_xyz(r);
        for i in 0..3 {
            assert!((r.xyz[i] - [0.3, 0.4, 0.2][i]).abs() < 1e-3, "{:?}", r.xyz);
        }
    }
}
