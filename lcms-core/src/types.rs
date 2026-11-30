//! Public plain data types of lcms2.h plus limits. Unit: core-structs.
use crate::gamma::ToneCurve;
use crate::named::Mlu;
use crate::sig::*;
use alloc::vec::Vec;

// Types that are defined in their owning module and re-exported here under their C-facing names.
pub use crate::format::Stride;
pub use crate::named::{DictEntry, ProfileSeqDesc as PSeqDesc, Seq};

/// `cmsMAXCHANNELS`
pub const MAX_CHANNELS: usize = 16;
/// `MAX_INPUT_DIMENSIONS`
pub const MAX_INPUT_DIMENSIONS: usize = 15;
/// `MAX_TABLE_TAG`
pub const MAX_TABLE_TAG: usize = 100;
/// `MAX_STAGE_CHANNELS`
pub const MAX_STAGE_CHANNELS: usize = 128;

/// `cmsS15Fixed16Number`
pub type S15Fixed16 = i32;

/// `cmsD50X`: D50 XYZ normalized to Y = 1.0.
pub const D50X: f64 = 0.9642;
/// `cmsD50Y`
pub const D50Y: f64 = 1.0;
/// `cmsD50Z`
pub const D50Z: f64 = 0.8249;

/// `cmsD50_XYZ()` as a constant. C: `cmsD50_XYZ` (src/cmswtpnt.c) returns the same three values.
pub const D50_XYZ: CieXyz = CieXyz { X: D50X, Y: D50Y, Z: D50Z };

/// `cmsD50_xyY()` as a constant. C: `cmsD50_xyY` (src/cmswtpnt.c) calls `cmsXYZ2xyY`, which computes
/// `ISum = 1./(X + Y + Z)`, `x = X*ISum`, `y = Y*ISum` and copies `Y`. Const evaluation uses the same
/// IEEE double operations in the same order, so the bits match the C result (see tests).
pub const D50_XYY: CieXyY = {
    let isum = 1.0 / (D50X + D50Y + D50Z);
    CieXyY { x: D50X * isum, y: D50Y * isum, Y: D50Y }
};

/// `cmsPERCEPTUAL_BLACK_X`: V4 perceptual black, X.
pub const PERCEPTUAL_BLACK_X: f64 = 0.00336;
/// `cmsPERCEPTUAL_BLACK_Y`
pub const PERCEPTUAL_BLACK_Y: f64 = 0.0034731;
/// `cmsPERCEPTUAL_BLACK_Z`
pub const PERCEPTUAL_BLACK_Z: f64 = 0.00287;

/// `VX` (index of X in `Vec3`)
pub const VX: usize = 0;
/// `VY`
pub const VY: usize = 1;
/// `VZ`
pub const VZ: usize = 2;

macro_rules! plain {
    ($(#[$m:meta])* $name:ident { $($f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[allow(non_snake_case)]
        #[derive(Clone, Copy, Debug, PartialEq, Default)]
        pub struct $name { $(pub $f: $t),* }
    };
}

plain!(
    /** `cmsCIEXYZ` */
    CieXyz { X: f64, Y: f64, Z: f64 }
);
plain!(
    /** `cmsCIExyY` */
    CieXyY { x: f64, y: f64, Y: f64 }
);
plain!(
    /** `cmsCIELab` */
    CieLab { L: f64, a: f64, b: f64 }
);
plain!(
    /** `cmsCIELCh` */
    CieLCh { L: f64, C: f64, h: f64 }
);
plain!(
    /** `cmsJCh` */
    CieJCh { J: f64, C: f64, h: f64 }
);
plain!(
    /** `cmsCIEXYZTRIPLE` */
    CieXyzTriple { Red: CieXyz, Green: CieXyz, Blue: CieXyz }
);
plain!(
    /** `cmsCIExyYTRIPLE` */
    CieXyYTriple { Red: CieXyY, Green: CieXyY, Blue: CieXyY }
);

/// Replaces `struct tm` / `cmsDateTimeNumber`. Fields hold the calendar values (year is 4-digit).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct DateTime {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hours: u16,
    pub minutes: u16,
    pub seconds: u16,
}

/// `cmsDateTimeNumber`: the six on-disk date fields. Same representation as [`DateTime`].
pub type DateTimeNumber = DateTime;

/// `cmsProfileID`: the 16 raw bytes (ID8 view).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct ProfileId(pub [u8; 16]);

/// `cmsTagEntry`: one entry of the ICC tag directory (signature, offset, size in bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TagEntry {
    pub sig: TagSig,
    pub offset: u32,
    pub size: u32,
}

/// `cmsVEC3`: a 3-vector of doubles. Index with [`VX`], [`VY`], [`VZ`]. Operations live in `mtrx`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3(pub [f64; 3]);

/// `cmsMAT3`: a 3x3 matrix of doubles, row-major: `m.0[row].0[col]` is C `a->v[row].n[col]`.
/// Operations live in `mtrx`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mat3(pub [Vec3; 3]);

/// Parsed 128-byte ICC header (`cmsICCHeader`), host-endian fields. Not a `repr(C)` mirror.
#[derive(Clone, Debug, Default)]
pub struct IccHeader {
    pub size: u32,
    pub cmm_id: u32,
    pub version: u32,
    pub device_class: ProfileClassSig,
    pub color_space: ColorSpaceSig,
    pub pcs: ColorSpaceSig,
    pub date: DateTime,
    pub magic: u32,
    pub platform: PlatformSig,
    pub flags: u32,
    pub manufacturer: u32,
    pub model: u32,
    pub attributes: u64,
    pub rendering_intent: u32,
    pub illuminant: CieXyz,
    pub creator: u32,
    pub profile_id: ProfileId,
}

/// `cmsICCData`; `data.len()` is the C `len` (includes the trailing NUL for ASCII, see cmstypes spec).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IccData {
    pub flag: u32,
    pub data: Vec<u8>,
}

/// `cmsICCMeasurementConditions`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MeasurementConditions {
    pub observer: u32,
    pub backing: CieXyz,
    pub geometry: u32,
    pub flare: f64,
    pub illuminant_type: u32,
}

/// `cmsICCViewingConditions`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewingConditions {
    pub illuminant_xyz: CieXyz,
    pub surround_xyz: CieXyz,
    pub illuminant_type: u32,
}

/// `cmsScreeningChannel`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScreeningChannel {
    pub frequency: f64,
    pub screen_angle: f64,
    pub spot_shape: u32,
}

/// `cmsScreening`
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Screening {
    pub flag: u32,
    pub channels: Vec<ScreeningChannel>,
}

/// `cmsUcrBg`
#[derive(Clone)]
pub struct UcrBg {
    pub ucr: ToneCurve,
    pub bg: ToneCurve,
    pub desc: Mlu,
}

/// `cmsVideoSignalType` (cicp)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoSignalType {
    pub colour_primaries: u8,
    pub transfer_characteristics: u8,
    pub matrix_coefficients: u8,
    pub video_full_range_flag: u8,
}

/// `cmsMHC2Type`
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mhc2 {
    pub curve_entries: u32,
    pub red_curve: Vec<f64>,
    pub green_curve: Vec<f64>,
    pub blue_curve: Vec<f64>,
    pub min_luminance: f64,
    pub peak_luminance: f64,
    pub xyz2xyz_matrix: [[f64; 4]; 3],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits() {
        assert_eq!(MAX_CHANNELS, 16);
        assert_eq!(MAX_INPUT_DIMENSIONS, 15);
        assert_eq!(MAX_TABLE_TAG, 100);
    }

    // Golden bit patterns captured from the C library (src/cmswtpnt.c, src/cmspcs.c) by a throwaway
    // program that links all of src/*.c and prints `to_bits()` of cmsD50_XYZ()/cmsD50_xyY().
    #[test]
    fn d50_matches_c_bits() {
        assert_eq!(D50X.to_bits(), 0x3feedab9f559b3d0);
        assert_eq!(D50Y.to_bits(), 0x3ff0000000000000);
        assert_eq!(D50Z.to_bits(), 0x3fea6594af4f0d84);
        assert_eq!(D50_XYZ.X.to_bits(), 0x3feedab9f559b3d0);
        assert_eq!(D50_XYZ.Y.to_bits(), 0x3ff0000000000000);
        assert_eq!(D50_XYZ.Z.to_bits(), 0x3fea6594af4f0d84);
        assert_eq!(D50_XYY.x.to_bits(), 0x3fd61fff1e6d5126);
        assert_eq!(D50_XYY.y.to_bits(), 0x3fd6f24bdec604d4);
        assert_eq!(D50_XYY.Y.to_bits(), 0x3ff0000000000000);
    }

    #[test]
    fn perceptual_black_matches_c_bits() {
        assert_eq!(PERCEPTUAL_BLACK_X.to_bits(), 0x3f6b866e43aa79bc);
        assert_eq!(PERCEPTUAL_BLACK_Y.to_bits(), 0x3f6c739e5d4db8f0);
        assert_eq!(PERCEPTUAL_BLACK_Z.to_bits(), 0x3f6782d38476f2a6);
    }

    #[test]
    fn vec_mat_layout() {
        // C: cmsVEC3 is 3 doubles (24 bytes), cmsMAT3 is 3 cmsVEC3 (72 bytes), row-major.
        assert_eq!(core::mem::size_of::<Vec3>(), 24);
        assert_eq!(core::mem::size_of::<Mat3>(), 72);
        assert_eq!((VX, VY, VZ), (0, 1, 2));
        let mut m = Mat3::default();
        m.0[1].0[2] = 5.0;
        assert_eq!(m.0[1].0[VZ], 5.0);
    }

    #[test]
    fn tag_entry_and_reexports() {
        // C: cmsTagEntry is 3 x u32 (12 bytes) on disk; the struct is the host-endian view.
        let e = TagEntry { sig: TagSig::from_bytes(*b"wtpt"), offset: 128, size: 20 };
        assert_eq!(e.sig.to_bytes(), *b"wtpt");
        assert_eq!(e.offset + e.size, 148);
        let d: DateTimeNumber = DateTime { year: 2026, month: 11, day: 30, ..Default::default() };
        assert_eq!(d.year, 2026);
        assert_eq!(core::mem::size_of::<Stride>(), 16);
        let _ = Seq::default();
        let _ = DictEntry::default();
        let _: Option<PSeqDesc> = None;
    }
}
