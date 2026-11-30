//! Profile capability queries, media white point and CHAD readers, the RGB colorant reader, the LUT tag tables,
//! the gray matrices, and the profile info strings. C: src/cmsio1.c. Unit: io1-info-whitepoint.
//!
//! Error model (PLAN 3.1). `_cmsReadMediaWhitePoint` and the info getters never fail in C, so they return values.
//! Functions that return C `cmsBool` return `bool` or `Option`. `cmsIsCLUT` logs and returns FALSE for an unknown
//! direction, so it returns `Err(Range)`, and `is_intent_supported` logs that error and carries on as C does.
use crate::cms_err;
use crate::error::Result;
use crate::fixed::MAX_ENCODEABLE_XYZ;
use crate::named::codec::WChar;
use crate::named::Mlu;
use crate::profile::Profile;
use crate::sig::{ColorSpaceSig, ProfileClassSig, TagSig, INTENT_ABSOLUTE_COLORIMETRIC, INTENT_RELATIVE_COLORIMETRIC};
use crate::tagtypes::TagValue;
use crate::types::{CieXyz, Mat3, Vec3, D50X, D50Y, D50Z, D50_XYZ};
use crate::wtpnt::adaptation_matrix;
use alloc::sync::Arc;

/// C: `LCMS_USED_AS_INPUT` (include/lcms2.h)
pub const LCMS_USED_AS_INPUT: u32 = 0;
/// C: `LCMS_USED_AS_OUTPUT`
pub const LCMS_USED_AS_OUTPUT: u32 = 1;
/// C: `LCMS_USED_AS_PROOF`
pub const LCMS_USED_AS_PROOF: u32 = 2;

/// C: `cmsInfoType`. Only these four values exist, so the C default branch (NULL) has no counterpart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum InfoType {
    /// C: `cmsInfoDescription` = 0
    Description = 0,
    /// C: `cmsInfoManufacturer` = 1
    Manufacturer = 1,
    /// C: `cmsInfoModel` = 2
    Model = 2,
    /// C: `cmsInfoCopyright` = 3
    Copyright = 3,
}

// ---------------------------------------------------------------------------------------------------------------
// Tag tables and constants

/// C: `Device2PCS16` (src/cmsio1.c). Intent index to tag. Absolute colorimetric (index 3) reuses AToB1 for 16 bit.
pub const DEVICE2PCS16: [TagSig; 4] = [TagSig::A_TO_B0, TagSig::A_TO_B1, TagSig::A_TO_B2, TagSig::A_TO_B1];

/// C: `Device2PCSFloat`. Float tags; absolute colorimetric uses DToB3.
pub const DEVICE2PCS_FLOAT: [TagSig; 4] = [TagSig::D_TO_B0, TagSig::D_TO_B1, TagSig::D_TO_B2, TagSig::D_TO_B3];

/// C: `PCS2Device16`. Absolute colorimetric reuses BToA1 for 16 bit.
pub const PCS2DEVICE16: [TagSig; 4] = [TagSig::B_TO_A0, TagSig::B_TO_A1, TagSig::B_TO_A2, TagSig::B_TO_A1];

/// C: `PCS2DeviceFloat`. Float tags; absolute colorimetric uses BToD3.
pub const PCS2DEVICE_FLOAT: [TagSig; 4] = [TagSig::B_TO_D0, TagSig::B_TO_D1, TagSig::B_TO_D2, TagSig::B_TO_D3];

/// C: `InpAdj` = `(1.0/MAX_ENCODEABLE_XYZ)`. Converts 1.15 fixed point to the 0..1 range.
pub const INP_ADJ: f64 = 1.0 / MAX_ENCODEABLE_XYZ;

/// C: `OutpAdj` = `MAX_ENCODEABLE_XYZ`. Converts the 0..1 range back to 1.15 fixed point.
pub const OUTP_ADJ: f64 = MAX_ENCODEABLE_XYZ;

/// C: `GrayInputMatrix` = `{ InpAdj*cmsD50X, InpAdj*cmsD50Y, InpAdj*cmsD50Z }`.
pub const GRAY_INPUT_MATRIX: [f64; 3] = [INP_ADJ * D50X, INP_ADJ * D50Y, INP_ADJ * D50Z];

/// C: `OneToThreeInputMatrix` = `{ 1, 1, 1 }`.
pub const ONE_TO_THREE_INPUT_MATRIX: [f64; 3] = [1.0, 1.0, 1.0];

/// C: `PickYMatrix` = `{ 0, OutpAdj*cmsD50Y, 0 }`.
pub const PICK_Y_MATRIX: [f64; 3] = [0.0, OUTP_ADJ * D50Y, 0.0];

/// C: `PickLstarMatrix` = `{ 1, 0, 0 }`.
pub const PICK_LSTAR_MATRIX: [f64; 3] = [1.0, 0.0, 0.0];

// ---------------------------------------------------------------------------------------------------------------

/// Reads a tag. C `cmsReadTag` returns NULL on failure, so a failed read is `None` here and the error is passed to the
/// context log, as `cmsSignalError` would.
fn read_tag_or_warn(p: &Profile, sig: TagSig) -> Option<Arc<TagValue>> {
    match p.read_tag(sig) {
        Ok(v) => v,
        Err(e) => {
            p.context().warn(e.code, &e.msg);
            None
        }
    }
}

/// C: `ReadICCMatrixRGB2XYZ` (static). Colorants become the COLUMNS of the matrix: row `i` is `(R_i, G_i, B_i)`.
/// `None` when any of the three colorant tags is missing or unreadable (C FALSE).
pub fn read_icc_matrix_rgb2xyz(p: &Profile) -> Option<Mat3> {
    let red = colorant(p, TagSig::RED_COLORANT)?;
    let green = colorant(p, TagSig::GREEN_COLORANT)?;
    let blue = colorant(p, TagSig::BLUE_COLORANT)?;
    Some(Mat3([
        Vec3::init(red.X, green.X, blue.X),
        Vec3::init(red.Y, green.Y, blue.Y),
        Vec3::init(red.Z, green.Z, blue.Z),
    ]))
}

fn colorant(p: &Profile, sig: TagSig) -> Option<CieXyz> {
    let t = read_tag_or_warn(p, sig)?;
    match &*t {
        TagValue::Xyz(x) => Some(*x),
        // DIVERGENCE(io1-info-whitepoint): C reinterprets the decoded value as a cmsCIEXYZ. See port/DIVERGENCES.md.
        _ => None,
    }
}

/// C: `_cmsReadMediaWhitePoint` (src/cmsio1.c). Media white point with two fixes: a profile without the tag gives
/// D50, and a V2 display profile gives D50 whatever its tag says. Never fails.
pub fn read_media_white_point(p: &Profile) -> CieXyz {
    // If no wp, take D50
    let Some(tag) = read_tag_or_warn(p, TagSig::MEDIA_WHITE_POINT) else {
        return D50_XYZ;
    };
    // V2 display profiles should give D50. C: `cmsGetEncodedICCversion(hProfile) < 0x4000000`
    if p.encoded_icc_version() < 0x0400_0000 && p.device_class() == ProfileClassSig::DISPLAY {
        return D50_XYZ;
    }
    // All seems ok.
    match &*tag {
        TagValue::Xyz(x) => *x,
        // DIVERGENCE(io1-info-whitepoint): C reinterprets the decoded value as a cmsCIEXYZ. The descriptor only admits
        // XYZ types, so this arm needs a plug-in that switches the type check off.
        _ => D50_XYZ,
    }
}

/// C: `_cmsReadCHAD` (src/cmsio1.c). Chromatic adaptation matrix with the V2 display fix. `None` is C FALSE, which
/// only happens when the Bradford adaptation fails (singular white point).
pub fn read_chad(p: &Profile) -> Option<Mat3> {
    if let Some(tag) = read_tag_or_warn(p, TagSig::CHROMATIC_ADAPTATION) {
        if let TagValue::F64Array(a) = &*tag {
            if a.len() >= 9 {
                return Some(mat3_row_major(&a[..9]));
            }
        }
        // DIVERGENCE(io1-info-whitepoint): C copies a cmsMAT3 (9 doubles) out of the decoded array whatever its
        // length, so a short array is read out of bounds. Rust treats it as absent. The tag reader enforces the
        // descriptor element count (9), so this is unreachable unless the type check is switched off by a plug-in.
    }

    // No CHAD available, default it to identity
    // V2 display profiles should give D50
    if p.encoded_icc_version() < 0x0400_0000 && p.device_class() == ProfileClassSig::DISPLAY {
        let white = match read_tag_or_warn(p, TagSig::MEDIA_WHITE_POINT).as_deref() {
            Some(TagValue::Xyz(w)) => Some(*w),
            _ => None,
        };
        return match white {
            None => Some(Mat3::identity()),
            Some(w) => adaptation_matrix(None, &w, &D50_XYZ),
        };
    }

    Some(Mat3::identity())
}

/// Row-major 3x3 from nine doubles, as the C cast of a `cmsMAT3` onto the array does.
fn mat3_row_major(a: &[f64]) -> Mat3 {
    Mat3([Vec3::init(a[0], a[1], a[2]), Vec3::init(a[3], a[4], a[5]), Vec3::init(a[6], a[7], a[8])])
}

/// C: `cmsIsMatrixShaper`. Gray needs a gray TRC. RGB needs three colorants and three TRCs. Other spaces: FALSE.
pub fn is_matrix_shaper(p: &Profile) -> bool {
    let cs = p.color_space();
    if cs == ColorSpaceSig::GRAY {
        p.is_tag(TagSig::GRAY_TRC)
    } else if cs == ColorSpaceSig::RGB {
        p.is_tag(TagSig::RED_COLORANT)
            && p.is_tag(TagSig::GREEN_COLORANT)
            && p.is_tag(TagSig::BLUE_COLORANT)
            && p.is_tag(TagSig::RED_TRC)
            && p.is_tag(TagSig::GREEN_TRC)
            && p.is_tag(TagSig::BLUE_TRC)
    } else {
        false
    }
}

/// C: `cmsIsCLUT`. `Ok(true)` when the intent is a CLUT for the direction (`LCMS_USED_AS_*`). For a devicelink the
/// only supported intent is the one in the header. An unknown direction is `Err(Range)` (C logs it and returns FALSE).
pub fn is_clut(p: &Profile, intent: u32, used_as: u32) -> Result<bool> {
    // For devicelinks, the supported intent is that one stated in the header
    if p.device_class() == ProfileClassSig::LINK {
        return Ok(p.header_rendering_intent() == intent);
    }

    let table = match used_as {
        LCMS_USED_AS_INPUT => &DEVICE2PCS16,
        LCMS_USED_AS_OUTPUT => &PCS2DEVICE16,
        // For proofing, we need rel. colorimetric in output. Let's do some recursion
        LCMS_USED_AS_PROOF => {
            return Ok(is_intent_supported(p, intent, LCMS_USED_AS_INPUT)
                && is_intent_supported(p, INTENT_RELATIVE_COLORIMETRIC, LCMS_USED_AS_OUTPUT));
        }
        _ => return Err(cms_err!(Range, "Unexpected direction ({})", used_as)),
    };

    // Extended intents are not strictly CLUT-based
    if intent > INTENT_ABSOLUTE_COLORIMETRIC {
        return Ok(false);
    }

    Ok(p.is_tag(table[intent as usize]))
}

/// C: `cmsIsIntentSupported`. A CLUT for the intent, or else any matrix shaper, supports it. A bad direction is
/// logged (as C's `cmsIsCLUT` does) and the matrix-shaper answer is used.
pub fn is_intent_supported(p: &Profile, intent: u32, used_as: u32) -> bool {
    match is_clut(p, intent, used_as) {
        Ok(true) => return true,
        Ok(false) => {}
        Err(e) => p.context().warn(e.code, &e.msg),
    }

    // Is there any matrix-shaper? If so, the intent is supported. This is a bit odd, since V2 matrix shaper
    // does not fully support relative colorimetric because they cannot deal with non-zero black points, but
    // many profiles claims that, and this is certainly not true for V4 profiles. Lets answer "yes" no matter
    // the accuracy would be less than optimal in rel.col and v2 case.
    is_matrix_shaper(p)
}

// ---------------------------------------------------------------------------------------------------------------
// Profile info strings

/// C: `GetInfo` (static). The tag for an info type. Description prefers the `dscm` MLU tag (MacOS) when present.
/// `None` when the tag is missing or unreadable.
pub(crate) fn get_info(p: &Profile, info: InfoType) -> Option<Arc<TagValue>> {
    let sig = match info {
        InfoType::Description => {
            if p.is_tag(TagSig::PROFILE_DESCRIPTION_ML) {
                TagSig::PROFILE_DESCRIPTION_ML
            } else {
                TagSig::PROFILE_DESCRIPTION
            }
        }
        InfoType::Manufacturer => TagSig::DEVICE_MFG_DESC,
        InfoType::Model => TagSig::DEVICE_MODEL_DESC,
        InfoType::Copyright => TagSig::COPYRIGHT,
    };
    read_tag_or_warn(p, sig)
}

/// Runs `f` on the MLU of an info type. A missing tag gives 0 (C returns 0 for a NULL MLU).
fn with_info_mlu(p: &Profile, info: InfoType, f: impl FnOnce(&Mlu) -> u32) -> u32 {
    let Some(v) = get_info(p, info) else {
        return 0;
    };
    match &*v {
        // C: a tag with no string bytes has a NULL pool, so `_cmsMLUgetWide` returns NULL (`MemPool + 0`) and every
        // getter returns 0, even when a translation matches. The Rust pool is empty exactly when C's is NULL.
        TagValue::Mlu(m) if m.pool.is_empty() => 0,
        TagValue::Mlu(m) => f(m),
        // DIVERGENCE(io1-info-whitepoint): C casts the decoded value to `cmsMLU*` whatever its type (UB for a
        // non-MLU value). Rust returns 0. The four info tags only admit text, desc and mluc types, which all decode
        // to `Mlu`, so this arm needs a plug-in that switches the type check off.
        _ => 0,
    }
}

/// C: `cmsGetProfileInfo`. Writes the wide string for `language` and `country` into `buf`, which holds
/// `buf.len()` wchar_t units (C BufferSize is `4 * buf.len()` bytes). `buf = None` returns the size query.
/// Returns the byte count including the terminator, as `Mlu::get_wide` does.
pub fn get_profile_info(
    p: &Profile,
    info: InfoType,
    language: &[u8],
    country: &[u8],
    buf: Option<&mut [WChar]>,
) -> u32 {
    with_info_mlu(p, info, |m| m.get_wide(language, country, buf))
}

/// C: `cmsGetProfileInfoASCII`. Same contract as `Mlu::get_ascii`. `buf.len()` is BufferSize.
pub fn get_profile_info_ascii(
    p: &Profile,
    info: InfoType,
    language: &[u8],
    country: &[u8],
    buf: Option<&mut [u8]>,
) -> u32 {
    with_info_mlu(p, info, |m| m.get_ascii(language, country, buf))
}

/// C: `cmsGetProfileInfoUTF8`. Same contract as `Mlu::get_utf8`. `buf.len()` is BufferSize.
pub fn get_profile_info_utf8(
    p: &Profile,
    info: InfoType,
    language: &[u8],
    country: &[u8],
    buf: Option<&mut [u8]>,
) -> u32 {
    with_info_mlu(p, info, |m| m.get_utf8(language, country, buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Context;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    /// Builds a profile image: header, directory and tag blobs at 4-byte aligned offsets.
    fn image(version: u32, class: &[u8; 4], cs: &[u8; 4], pcs: &[u8; 4], intent: u32, tags: &[(TagSig, Vec<u8>)]) -> Vec<u8> {
        let dir_end = 132 + 12 * tags.len();
        let mut b = vec![0u8; dir_end];
        b[4..8].copy_from_slice(b"lcms");
        b[8..12].copy_from_slice(&version.to_be_bytes());
        b[12..16].copy_from_slice(class);
        b[16..20].copy_from_slice(cs);
        b[20..24].copy_from_slice(pcs);
        b[36..40].copy_from_slice(b"acsp");
        b[64..68].copy_from_slice(&intent.to_be_bytes());
        b[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
        for (i, (sig, blob)) in tags.iter().enumerate() {
            while b.len() % 4 != 0 {
                b.push(0);
            }
            let off = b.len() as u32;
            b.extend_from_slice(blob);
            let at = 132 + 12 * i;
            b[at..at + 4].copy_from_slice(&sig.0.to_be_bytes());
            b[at + 4..at + 8].copy_from_slice(&off.to_be_bytes());
            b[at + 8..at + 12].copy_from_slice(&(blob.len() as u32).to_be_bytes());
        }
        while b.len() % 4 != 0 {
            b.push(0);
        }
        let n = b.len() as u32;
        b[0..4].copy_from_slice(&n.to_be_bytes());
        b
    }

    fn open(bytes: &[u8]) -> Profile {
        Profile::open_mem(&Context::new(), bytes).unwrap()
    }

    const V2: u32 = 0x0210_0000;
    const V4: u32 = 0x0420_0000;
    const DISPLAY: &[u8; 4] = b"mntr";
    const PRINTER: &[u8; 4] = b"prtr";
    const LINK: &[u8; 4] = b"link";

    /// A `XYZ ` tag blob from s15Fixed16 values.
    fn xyz_blob(v: [i32; 3]) -> Vec<u8> {
        let mut b = b"XYZ \0\0\0\0".to_vec();
        for x in v {
            b.extend_from_slice(&x.to_be_bytes());
        }
        b
    }

    /// A tag blob of an arbitrary type with a zero body, for tags only checked for existence.
    fn blob(ty: &[u8; 4]) -> Vec<u8> {
        let mut b = ty.to_vec();
        b.extend_from_slice(&[0u8; 8]);
        b
    }

    /// `mluc` blob. Offsets are relative to the start of the tag, as in C.
    fn mluc(entries: &[(&[u8; 2], &[u8; 2], &str)]) -> Vec<u8> {
        let n = entries.len();
        let mut out = b"mluc\0\0\0\0".to_vec();
        out.extend_from_slice(&(n as u32).to_be_bytes());
        out.extend_from_slice(&12u32.to_be_bytes());
        let mut pool = Vec::new();
        let mut off = (16 + 12 * n) as u32;
        let mut recs = Vec::new();
        for (l, c, s) in entries {
            let units: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
            recs.extend_from_slice(&[l[0], l[1], c[0], c[1]]);
            recs.extend_from_slice(&(units.len() as u32).to_be_bytes());
            recs.extend_from_slice(&off.to_be_bytes());
            off += units.len() as u32;
            pool.extend_from_slice(&units);
        }
        out.extend_from_slice(&recs);
        out.extend_from_slice(&pool);
        out
    }

    fn text_blob(s: &str) -> Vec<u8> {
        let mut b = b"text\0\0\0\0".to_vec();
        b.extend_from_slice(s.as_bytes());
        b.push(0);
        b
    }

    fn mat_bits(m: &Mat3) -> [u64; 9] {
        let mut out = [0u64; 9];
        for i in 0..3 {
            for j in 0..3 {
                out[3 * i + j] = m.0[i].0[j].to_bits();
            }
        }
        out
    }

    #[test]
    fn constants_follow_c_expressions() {
        assert_eq!(INP_ADJ.to_bits(), (1.0f64 / (1.0 + 32767.0 / 32768.0)).to_bits());
        assert_eq!(OUTP_ADJ.to_bits(), MAX_ENCODEABLE_XYZ.to_bits());
        assert_eq!(GRAY_INPUT_MATRIX[1].to_bits(), (INP_ADJ * 1.0).to_bits());
        assert_eq!(PICK_Y_MATRIX, [0.0, OUTP_ADJ * D50Y, 0.0]);
        assert_eq!(PICK_LSTAR_MATRIX, [1.0, 0.0, 0.0]);
        assert_eq!(ONE_TO_THREE_INPUT_MATRIX, [1.0, 1.0, 1.0]);
    }

    #[test]
    fn tables_keep_the_absolute_asymmetry() {
        assert_eq!(DEVICE2PCS16[3], TagSig::A_TO_B1);
        assert_eq!(DEVICE2PCS_FLOAT[3], TagSig::D_TO_B3);
        assert_eq!(PCS2DEVICE16[3], TagSig::B_TO_A1);
        assert_eq!(PCS2DEVICE_FLOAT[3], TagSig::B_TO_D3);
        assert_eq!(PCS2DEVICE_FLOAT[0], TagSig::B_TO_D0);
    }

    #[test]
    fn media_white_point_fixes() {
        let wp = [0xF6D6, 0x10000, 0xD32D];
        let want = CieXyz { X: 0xF6D6 as f64 / 65536.0, Y: 1.0, Z: 0xD32D as f64 / 65536.0 };
        // V4 display keeps its tag
        let p = open(&image(V4, DISPLAY, b"RGB ", b"XYZ ", 0, &[(TagSig::MEDIA_WHITE_POINT, xyz_blob(wp))]));
        assert_eq!(read_media_white_point(&p).X.to_bits(), want.X.to_bits());
        // V2 display gives D50
        let p = open(&image(V2, DISPLAY, b"RGB ", b"XYZ ", 0, &[(TagSig::MEDIA_WHITE_POINT, xyz_blob(wp))]));
        assert_eq!(read_media_white_point(&p).X.to_bits(), D50X.to_bits());
        // V2 printer keeps its tag
        let p = open(&image(V2, PRINTER, b"RGB ", b"XYZ ", 0, &[(TagSig::MEDIA_WHITE_POINT, xyz_blob(wp))]));
        assert_eq!(read_media_white_point(&p).X.to_bits(), want.X.to_bits());
        // no tag gives D50
        let p = open(&image(V4, DISPLAY, b"RGB ", b"XYZ ", 0, &[]));
        assert_eq!(read_media_white_point(&p), D50_XYZ);
    }

    #[test]
    fn chad_default_and_adaptation() {
        let p = open(&image(V4, DISPLAY, b"RGB ", b"XYZ ", 0, &[]));
        assert_eq!(mat_bits(&read_chad(&p).unwrap()), mat_bits(&Mat3::identity()));

        let p = open(&image(V2, DISPLAY, b"RGB ", b"XYZ ", 0, &[(TagSig::MEDIA_WHITE_POINT, xyz_blob([62259, 65536, 71368]))]));
        let got = read_chad(&p).unwrap();
        let want = adaptation_matrix(None, &CieXyz { X: 62259.0 / 65536.0, Y: 1.0, Z: 71368.0 / 65536.0 }, &D50_XYZ).unwrap();
        assert_eq!(mat_bits(&got), mat_bits(&want));

        // a V2 display without a white point is the identity
        let p = open(&image(V2, DISPLAY, b"RGB ", b"XYZ ", 0, &[]));
        assert_eq!(mat_bits(&read_chad(&p).unwrap()), mat_bits(&Mat3::identity()));

        // an explicit CHAD tag is used as is, row-major
        let mut chad = b"sf32\0\0\0\0".to_vec();
        for v in [1i32, 2, 3, 4, 5, 6, 7, 8, 9] {
            chad.extend_from_slice(&v.to_be_bytes());
        }
        let p = open(&image(V4, DISPLAY, b"RGB ", b"XYZ ", 0, &[(TagSig::CHROMATIC_ADAPTATION, chad)]));
        let m = read_chad(&p).unwrap();
        assert_eq!(m.0[0].0, [1.0 / 65536.0, 2.0 / 65536.0, 3.0 / 65536.0]);
        assert_eq!(m.0[2].0, [7.0 / 65536.0, 8.0 / 65536.0, 9.0 / 65536.0]);
    }

    #[test]
    fn rgb_colorants_become_columns() {
        let p = open(&image(
            V4,
            DISPLAY,
            b"RGB ",
            b"XYZ ",
            0,
            &[
                (TagSig::RED_COLORANT, xyz_blob([1 << 16, 2 << 16, 3 << 16])),
                (TagSig::GREEN_COLORANT, xyz_blob([4 << 16, 5 << 16, 6 << 16])),
                (TagSig::BLUE_COLORANT, xyz_blob([7 << 16, 8 << 16, 9 << 16])),
            ],
        ));
        let m = read_icc_matrix_rgb2xyz(&p).unwrap();
        assert_eq!(m.0[0], Vec3::init(1.0, 4.0, 7.0));
        assert_eq!(m.0[1], Vec3::init(2.0, 5.0, 8.0));
        assert_eq!(m.0[2], Vec3::init(3.0, 6.0, 9.0));

        let p = open(&image(V4, DISPLAY, b"RGB ", b"XYZ ", 0, &[(TagSig::RED_COLORANT, xyz_blob([0, 0, 0]))]));
        assert!(read_icc_matrix_rgb2xyz(&p).is_none());
    }

    #[test]
    fn matrix_shaper_by_space() {
        let p = open(&image(V4, DISPLAY, b"GRAY", b"XYZ ", 0, &[(TagSig::GRAY_TRC, blob(b"curv"))]));
        assert!(is_matrix_shaper(&p));
        let p = open(&image(V4, DISPLAY, b"GRAY", b"XYZ ", 0, &[]));
        assert!(!is_matrix_shaper(&p));

        let rgb = [
            (TagSig::RED_COLORANT, blob(b"XYZ ")),
            (TagSig::GREEN_COLORANT, blob(b"XYZ ")),
            (TagSig::BLUE_COLORANT, blob(b"XYZ ")),
            (TagSig::RED_TRC, blob(b"curv")),
            (TagSig::GREEN_TRC, blob(b"curv")),
            (TagSig::BLUE_TRC, blob(b"curv")),
        ];
        let p = open(&image(V4, DISPLAY, b"RGB ", b"Lab ", 0, &rgb));
        assert!(is_matrix_shaper(&p));
        let p = open(&image(V4, DISPLAY, b"RGB ", b"Lab ", 0, &rgb[..5]));
        assert!(!is_matrix_shaper(&p));
        let p = open(&image(V4, DISPLAY, b"Lab ", b"Lab ", 0, &rgb));
        assert!(!is_matrix_shaper(&p));
    }

    #[test]
    fn clut_by_direction_and_link_header() {
        let p = open(&image(V4, DISPLAY, b"RGB ", b"Lab ", 0, &[(TagSig::A_TO_B0, blob(b"mAB "))]));
        assert_eq!(is_clut(&p, 0, LCMS_USED_AS_INPUT).ok(), Some(true));
        assert_eq!(is_clut(&p, 1, LCMS_USED_AS_INPUT).ok(), Some(false));
        assert_eq!(is_clut(&p, 4, LCMS_USED_AS_INPUT).ok(), Some(false));
        assert_eq!(is_clut(&p, 0, LCMS_USED_AS_OUTPUT).ok(), Some(false));
        assert!(is_clut(&p, 0, 7).is_err());
        // proof needs input CLUT for the intent and output CLUT for relative colorimetric
        let p = open(&image(
            V4,
            DISPLAY,
            b"RGB ",
            b"Lab ",
            0,
            &[(TagSig::A_TO_B0, blob(b"mAB ")), (TagSig::B_TO_A1, blob(b"mBA "))],
        ));
        assert_eq!(is_clut(&p, 0, LCMS_USED_AS_PROOF).ok(), Some(true));
        // a link profile only supports the intent in its header
        let p = open(&image(V4, LINK, b"RGB ", b"RGB ", 2, &[]));
        assert_eq!(is_clut(&p, 2, 99).ok(), Some(true));
        assert_eq!(is_clut(&p, 1, LCMS_USED_AS_INPUT).ok(), Some(false));
    }

    #[test]
    fn intent_supported_falls_back_to_matrix() {
        let gray = [(TagSig::GRAY_TRC, blob(b"curv"))];
        let p = open(&image(V4, DISPLAY, b"GRAY", b"XYZ ", 0, &gray));
        assert!(is_intent_supported(&p, 2, LCMS_USED_AS_OUTPUT));
        // bad direction: logged, then the matrix-shaper answer
        assert!(is_intent_supported(&p, 2, 9));
        let p = open(&image(V4, DISPLAY, b"Lab ", b"Lab ", 0, &[]));
        assert!(!is_intent_supported(&p, 2, 9));
    }

    #[test]
    fn info_strings_follow_tag_and_best_match() {
        let p = open(&image(
            V4,
            DISPLAY,
            b"RGB ",
            b"XYZ ",
            0,
            &[
                (TagSig::PROFILE_DESCRIPTION, blob(b"desc")),
                (TagSig::PROFILE_DESCRIPTION_ML, mluc(&[(b"en", b"US", "Hello"), (b"fr", b"FR", "Salut")])),
                (TagSig::COPYRIGHT, text_blob("(c) x")),
            ],
        ));
        // dscm wins over desc
        assert_eq!(get_profile_info_ascii(&p, InfoType::Description, b"fr\0", b"FR\0", None), 6);
        let mut b = [0xaau8; 8];
        assert_eq!(get_profile_info_ascii(&p, InfoType::Description, b"en", b"US", Some(&mut b)), 6);
        assert_eq!(&b[..6], b"Hello\0");
        assert_eq!(get_profile_info_utf8(&p, InfoType::Copyright, b"en", b"US", None), 6);
        // no manufacturer tag
        assert_eq!(get_profile_info_ascii(&p, InfoType::Manufacturer, b"en", b"US", None), 0);
        let mut w = [0i32; 8];
        assert_eq!(get_profile_info(&p, InfoType::Description, b"en", b"US", Some(&mut w)), 24);
        assert_eq!(&w[..6], &[72, 101, 108, 108, 111, 0]);
        assert_eq!(get_profile_info(&p, InfoType::Description, b"en", b"US", None), 24);
    }
}
