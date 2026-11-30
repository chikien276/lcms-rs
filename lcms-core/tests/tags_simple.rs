//! Testbed port, simple tag round trips (unit `test-tags-simple`).
//!
//! C: `testbed/testcms2.c` lines 4377-5477 (`CheckXYZ`, `CheckGamma`, `CheckTextSingle`, `CheckText`, `CheckData`,
//! `CheckSignature`, `CheckDateTime`, `CheckNamedColor`, `CheckCHAD`, `CheckChromaticity`, `CheckColorantOrder`,
//! `CheckMeasurement`, `CheckScreening`, `CheckRAWtags`, `Check_cicp`, `Check_MHC2` with `SetMHC2Matrix`,
//! `CloseEnough` and `IsOriginalMHC2Matrix`).
//!
//! Each C `CheckXxx(Pass, hProfile, tag)` becomes a `write_*` function (Pass 1, `cmsWriteTag`) and a `read_*`
//! function (Pass 2, `cmsReadTag`). `CheckProfileCreation` writes every tag into one placeholder profile, saves it
//! and reopens it before Pass 2. [`reopen`] does the same with `Profile::save_to_vec` and `Profile::open_mem`.
//!
//! The C `struct tm` is replaced by [`DateTime`] (no libc time in `no_std`). Bit-exact comparison against the C
//! library, including the saved bytes, lives in `lcms-diff/tests/testbed_tags_simple.rs`.
mod common;

use common::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::named::{Mlu, NamedColorList};
use lcms_core::profile::Profile;
use lcms_core::sig::TagSig;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{
    CieXyY, CieXyYTriple, CieXyz, DateTime, IccData, MeasurementConditions, Mhc2, Screening, ScreeningChannel,
    VideoSignalType,
};
use std::sync::Arc;

/// C: `cmsSigPerceptualReferenceMediumGamut` (value of the `Signature` tag used by `CheckSignature`).
const PERCEPTUAL_REFERENCE_MEDIUM_GAMUT: u32 = 0x70726D67;
/// C: `cmsSPOT_ELLIPSE`.
const SPOT_ELLIPSE: u32 = 4;
/// C: `cmsILLUMINANT_TYPE_D50`.
const ILLUMINANT_TYPE_D50: u32 = 1;
/// C: `CheckRAWtags` uses the unregistered tag signature 0x31323334 ('1234').
const RAW_SIG: TagSig = TagSig(0x3132_3334);
/// C: `CheckRAWtags` payload. Seven bytes, no terminating NUL.
const RAW_PAYLOAD: &[u8] = b"data123";
/// C: `CheckCHAD` matrix (`{ 0, .1, .2, .3, .4, .5, .6, .7, .8 }`).
const CHAD: [f64; 9] = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];

/// Per-group check function signatures: Pass 1 writes one tag, Pass 2 reads and verifies it.
type WriteFn = fn(&mut Profile, TagSig) -> TestResult;
type ReadFn = fn(&mut Harness, &Profile, TagSig) -> TestResult;

/// One C driver block: a title (the `SubTest` name), its tags, and the Pass 1 and Pass 2 functions.
struct Group {
    title: &'static str,
    tags: &'static [TagSig],
    write: WriteFn,
    read: ReadFn,
}

/// C: `cmsCreateProfilePlaceholder` followed by `cmsSetProfileVersion(h, 4.3)`, as in `CheckProfileCreation`.
fn new_profile(h: &Harness) -> Profile {
    let mut p = Profile::placeholder(&h.ctx);
    p.set_version(4.3);
    p
}

/// C: `cmsWriteTag` (cooked). Errors become `Err`, which is C's `return 0`.
fn write(p: &mut Profile, sig: TagSig, v: TagValue) -> TestResult {
    p.write_tag(sig, Some(v)).map_err(|e| format!("cmsWriteTag({:08x}) failed: {e}", sig.0))
}

/// C: `cmsReadTag` (cooked). A NULL result is `Err`.
fn read(p: &Profile, sig: TagSig) -> Result<Arc<TagValue>, String> {
    match p.read_tag(sig) {
        Ok(Some(v)) => Ok(v),
        Ok(None) => Err(format!("cmsReadTag({:08x}) returned NULL", sig.0)),
        Err(e) => Err(format!("cmsReadTag({:08x}) failed: {e}", sig.0)),
    }
}

/// C: `cmsSaveProfileToFile` followed by `cmsOpenProfileFromFileTHR` (the hand-over between the two passes).
fn reopen(h: &Harness, p: &Profile) -> Result<Profile, String> {
    let bytes = p.save_to_vec(&FixedClock(DateTime::default())).map_err(|e| format!("save failed: {e}"))?;
    Profile::open_mem(&h.ctx, &bytes).map_err(|e| format!("reopen failed: {e}"))
}

/// C: `SetMHC2Matrix`.
fn mhc2_matrix() -> [[f64; 4]; 3] {
    [[0.5, 0.1, 0.1, 0.0], [0.0, 1.0, 0.0, 0.0], [0.3, 0.2, 0.4, 0.0]]
}

/// C: `CloseEnough`. Tolerance 1/65535.
fn close_enough(a: f64, b: f64) -> bool {
    (b - a).abs() < 1.0 / 65535.0
}

/// C: `IsOriginalMHC2Matrix` (file-scope in C, but private to the testbed).
fn is_original_mhc2_matrix(m: &[[f64; 4]; 3]) -> bool {
    let want = mhc2_matrix();
    for i in 0..3 {
        for j in 0..4 {
            if !close_enough(m[i][j], want[i][j]) {
                return false;
            }
        }
    }
    true
}

/// C: `strcmp(Buffer, ...)` on a `cmsMLUgetASCII` result. The bytes up to the first NUL.
fn ascii(m: &Mlu, language: &[u8], country: &[u8]) -> Vec<u8> {
    let mut buf = [0u8; 256];
    m.get_ascii(language, country, Some(&mut buf));
    let n = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    buf[..n].to_vec()
}

/// C: `cmsMLUsetASCII`. Returns `Err` when the setter fails.
fn set_ascii(m: &mut Mlu, language: &[u8], country: &[u8], s: &[u8]) -> TestResult {
    if m.set_ascii(language, country, s) {
        Ok(())
    } else {
        Err(format!("cmsMLUsetASCII({:?}) failed", String::from_utf8_lossy(s)))
    }
}

/// C: `CheckNamedColor` Pass 1. `max_check` colors named "#i", PCS (i, i, i), colorant (max-i) x 4.
fn named_color_list(max_check: u32) -> Result<NamedColorList, String> {
    let mut nc = NamedColorList::alloc(0, 4, b"prefix", b"suffix")
        .ok_or_else(|| "cmsAllocNamedColorList failed".to_string())?;
    for i in 0..max_check {
        let pcs = [i as u16; 3];
        let colorant = [(max_check - i) as u16; 4];
        let name = format!("#{i}");
        if !nc.append(Some(name.as_bytes()), Some(&pcs), Some(&colorant)) {
            return Err("cmsAppendNamedColor failed".into());
        }
    }
    Ok(nc)
}

// ---- XYZ -------------------------------------------------------------------------------------------

/// C: `CheckXYZ` Pass 1.
fn write_xyz(p: &mut Profile, tag: TagSig) -> TestResult {
    write(p, tag, TagValue::Xyz(CieXyz { X: 1.0, Y: 1.1, Z: 1.2 }))
}

/// C: `CheckXYZ` Pass 2. The values are s15Fixed16, so each is within 1/65535.
fn read_xyz(h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Xyz(x) = &*v else { return Err(format!("{:08x}: not an XYZ value", tag.0)) };
    h.is_good_fixed15_16("X", 1.0, x.X)?;
    h.is_good_fixed15_16("Y", 1.1, x.Y)?;
    h.is_good_fixed15_16("Z", 1.2, x.Z)
}

const XYZ: Group = Group {
    title: "Tags holding XYZ",
    tags: &[
        TagSig::BLUE_COLORANT,
        TagSig::GREEN_COLORANT,
        TagSig::RED_COLORANT,
        TagSig::MEDIA_BLACK_POINT,
        TagSig::MEDIA_WHITE_POINT,
        TagSig::LUMINANCE,
    ],
    write: write_xyz,
    read: read_xyz,
};

// ---- Curves ----------------------------------------------------------------------------------------

/// C: `CheckGamma` Pass 1. `cmsBuildGamma(DbgThread(), 1.0)` written as a tone curve.
fn write_gamma(p: &mut Profile, tag: TagSig) -> TestResult {
    let curve = ToneCurve::build_gamma(p.context(), 1.0).map_err(|e| format!("cmsBuildGamma failed: {e}"))?;
    write(p, tag, TagValue::Curve(curve))
}

/// C: `CheckGamma` Pass 2. `cmsIsToneCurveLinear`.
fn read_gamma(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    match &*v {
        TagValue::Curve(c) if c.is_linear() => Ok(()),
        TagValue::Curve(_) => Err(format!("{:08x}: curve is not linear", tag.0)),
        _ => Err(format!("{:08x}: not a curve", tag.0)),
    }
}

const GAMMA: Group = Group {
    title: "Tags holding curves",
    tags: &[TagSig::BLUE_TRC, TagSig::GRAY_TRC, TagSig::GREEN_TRC, TagSig::RED_TRC],
    write: write_gamma,
    read: read_gamma,
};

// ---- Text (MLU) ------------------------------------------------------------------------------------

/// C: `CheckTextSingle` Pass 1. One "no language, no country" string.
fn write_text_single(p: &mut Profile, tag: TagSig) -> TestResult {
    let mut m = Mlu::alloc(0);
    set_ascii(&mut m, b"", b"", b"Test test")?;
    write(p, tag, TagValue::Mlu(m))
}

/// C: `CheckTextSingle` Pass 2.
fn read_text_single(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Mlu(m) = &*v else { return Err(format!("{:08x}: not an MLU", tag.0)) };
    if ascii(m, b"", b"") != b"Test test" {
        return Err(format!("{:08x}: text differs", tag.0));
    }
    Ok(())
}

const TEXT_SINGLE: Group = Group {
    title: "Single text",
    tags: &[TagSig::CHAR_TARGET, TagSig::SCREENING_DESC],
    write: write_text_single,
    read: read_text_single,
};

/// C: `CheckText` Pass 1. The default string plus four localized strings.
fn write_text(p: &mut Profile, tag: TagSig) -> TestResult {
    let mut m = Mlu::alloc(0);
    set_ascii(&mut m, b"", b"", b"Test test")?;
    set_ascii(&mut m, b"en", b"US", b"1 1 1 1")?;
    set_ascii(&mut m, b"es", b"ES", b"2 2 2 2")?;
    set_ascii(&mut m, b"ct", b"ES", b"3 3 3 3")?;
    set_ascii(&mut m, b"en", b"GB", b"444444444")?;
    write(p, tag, TagValue::Mlu(m))
}

/// C: `CheckText` Pass 2.
fn read_text(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Mlu(m) = &*v else { return Err(format!("{:08x}: not an MLU", tag.0)) };
    let expect: [(&[u8], &[u8], &[u8]); 5] = [
        (b"", b"", b"Test test"),
        (b"en", b"US", b"1 1 1 1"),
        (b"es", b"ES", b"2 2 2 2"),
        (b"ct", b"ES", b"3 3 3 3"),
        (b"en", b"GB", b"444444444"),
    ];
    for (lang, country, want) in expect {
        if ascii(m, lang, country) != want {
            return Err(format!("{:08x}: localized text differs", tag.0));
        }
    }
    Ok(())
}

const TEXT: Group = Group {
    title: "Localized text",
    tags: &[
        TagSig::COPYRIGHT,
        TagSig::PROFILE_DESCRIPTION,
        TagSig::DEVICE_MFG_DESC,
        TagSig::DEVICE_MODEL_DESC,
        TagSig::VIEWING_COND_DESC,
    ],
    write: write_text,
    read: read_text,
};

// ---- Data ------------------------------------------------------------------------------------------

/// C: `CheckData` Pass 1. `cmsICCData d = { 1, 0, { '?' } }`: length 1, flag 0.
fn write_data(p: &mut Profile, tag: TagSig) -> TestResult {
    write(p, tag, TagValue::IccData(IccData { flag: 0, data: vec![b'?'] }))
}

/// C: `CheckData` Pass 2.
fn read_data(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::IccData(d) = &*v else { return Err(format!("{:08x}: not ICC data", tag.0)) };
    if d.data.first() == Some(&b'?') && d.flag == 0 && d.data.len() == 1 {
        Ok(())
    } else {
        Err(format!("{:08x}: ICC data differs", tag.0))
    }
}

const DATA: Group = Group {
    title: "Tags holding data",
    tags: &[
        TagSig::PS2_CRD0,
        TagSig::PS2_CRD1,
        TagSig::PS2_CRD2,
        TagSig::PS2_CRD3,
        TagSig::PS2_CSA,
        TagSig::PS2_RENDERING_INTENT,
    ],
    write: write_data,
    read: read_data,
};

// ---- Signature -------------------------------------------------------------------------------------

/// C: `CheckSignature` Pass 1.
fn write_signature(p: &mut Profile, tag: TagSig) -> TestResult {
    write(p, tag, TagValue::Signature(PERCEPTUAL_REFERENCE_MEDIUM_GAMUT))
}

/// C: `CheckSignature` Pass 2.
fn read_signature(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    match &*v {
        TagValue::Signature(s) if *s == PERCEPTUAL_REFERENCE_MEDIUM_GAMUT => Ok(()),
        _ => Err(format!("{:08x}: signature differs", tag.0)),
    }
}

const SIGNATURE: Group = Group {
    title: "Tags holding signatures",
    tags: &[
        TagSig::COLORIMETRIC_INTENT_IMAGE_STATE,
        TagSig::PERCEPTUAL_RENDERING_INTENT_GAMUT,
        TagSig::SATURATION_RENDERING_INTENT_GAMUT,
        TagSig::TECHNOLOGY,
    ],
    write: write_signature,
    read: read_signature,
};

// ---- Date and time ---------------------------------------------------------------------------------

/// C: `CheckDateTime` Pass 1. `struct tm` {hour 1, min 2, sec 3, mday 4, mon 5 (0-based), year 2009}.
/// The ICC month is 1-based, so tm_mon 5 is stored as month 6. Pass 2 maps it back.
fn write_date_time(p: &mut Profile, tag: TagSig) -> TestResult {
    let d = DateTime { year: 2009, month: 6, day: 4, hours: 1, minutes: 2, seconds: 3 };
    write(p, tag, TagValue::DateTime(d))
}

/// C: `CheckDateTime` Pass 2.
fn read_date_time(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::DateTime(d) = &*v else { return Err(format!("{:08x}: not a date", tag.0)) };
    let ok = d.hours == 1 && d.minutes == 2 && d.seconds == 3 && d.day == 4 && d.month == 6 && d.year == 2009;
    if ok {
        Ok(())
    } else {
        Err(format!("{:08x}: date differs", tag.0))
    }
}

const DATE_TIME: Group = Group {
    title: "Tags holding date_time",
    tags: &[TagSig::CALIBRATION_DATE_TIME, TagSig::DATE_TIME],
    write: write_date_time,
    read: read_date_time,
};

// ---- Named colors ----------------------------------------------------------------------------------

/// C: `CheckNamedColor(Pass, h, tag, 15, FALSE)`: colorant tables. Colorants are not stored, only the PCS and names.
fn write_colorant_table(p: &mut Profile, tag: TagSig) -> TestResult {
    write(p, tag, TagValue::NamedColors(named_color_list(15)?))
}

/// C: `CheckNamedColor` Pass 2 without the colorant check.
fn read_colorant_table(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    read_named_color(p, tag, 15, false)
}

/// C: `CheckNamedColor(Pass, h, tag, 4096, TRUE)`: NamedColor2 with the colorant check.
fn write_named_color2(p: &mut Profile, tag: TagSig) -> TestResult {
    write(p, tag, TagValue::NamedColors(named_color_list(4096)?))
}

/// C: `CheckNamedColor` Pass 2 with the colorant check.
fn read_named_color2(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    read_named_color(p, tag, 4096, true)
}

/// C: `CheckNamedColor` Pass 2. `cmsNamedColorInfo` for each index, then PCS, colorant (optional) and name.
fn read_named_color(p: &Profile, tag: TagSig, max_check: u32, colorant_check: bool) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::NamedColors(nc) = &*v else { return Err(format!("{:08x}: not a named color list", tag.0)) };
    if nc.count() != max_check {
        return Err(format!("{:08x}: color count {} != {max_check}", tag.0, nc.count()));
    }
    for i in 0..max_check {
        let Some(info) = nc.info(i) else { return Err("Invalid string".into()) };
        let pcs = [i as u16; 3];
        if info.pcs != pcs {
            return Err("Invalid PCS".into());
        }
        if colorant_check {
            let want = (max_check - i) as u16;
            for j in 0..4 {
                if info.colorant.get(j) != Some(&want) {
                    return Err("Invalid Colorant".into());
                }
            }
        }
        if info.name != format!("#{i}").as_bytes() {
            return Err("Invalid Name".into());
        }
    }
    Ok(())
}

const NAMED_COLOR_TABLE: Group = Group {
    title: "Tags holding named color lists",
    tags: &[TagSig::COLORANT_TABLE, TagSig::COLORANT_TABLE_OUT],
    write: write_colorant_table,
    read: read_colorant_table,
};

const NAMED_COLOR2: Group = Group {
    title: "NamedColor2 with 4096 colors",
    tags: &[TagSig::NAMED_COLOR2],
    write: write_named_color2,
    read: read_named_color2,
};

// ---- CHAD, chromaticity, colorant order, measurement, screening -------------------------------------

/// C: `CheckCHAD` Pass 1. Nine doubles, written as s15Fixed16.
fn write_chad(p: &mut Profile, tag: TagSig) -> TestResult {
    write(p, tag, TagValue::F64Array(CHAD.to_vec()))
}

/// C: `CheckCHAD` Pass 2.
fn read_chad(h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::F64Array(a) = &*v else { return Err(format!("{:08x}: not an s15Fixed16 array", tag.0)) };
    for (i, want) in CHAD.iter().enumerate() {
        let got = a.get(i).copied().ok_or_else(|| format!("{:08x}: CHAD too short", tag.0))?;
        h.is_good_fixed15_16("CHAD", got, *want)?;
    }
    Ok(())
}

const CHROMATIC_ADAPTATION: Group = Group {
    title: "Tags holding chromatic adaptation",
    tags: &[TagSig::CHROMATIC_ADAPTATION],
    write: write_chad,
    read: read_chad,
};

/// C: `CheckChromaticity` Pass 1. Red (0, .1), Green (.3, .4), Blue (.6, .7), all with Y = 1.
fn write_chromaticity(p: &mut Profile, tag: TagSig) -> TestResult {
    let c = CieXyYTriple {
        Red: CieXyY { x: 0.0, y: 0.1, Y: 1.0 },
        Green: CieXyY { x: 0.3, y: 0.4, Y: 1.0 },
        Blue: CieXyY { x: 0.6, y: 0.7, Y: 1.0 },
    };
    write(p, tag, TagValue::Chromaticity(c))
}

/// C: `CheckChromaticity` Pass 2.
fn read_chromaticity(h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Chromaticity(t) = &*v else { return Err(format!("{:08x}: not a chromaticity", tag.0)) };
    h.is_good_fixed15_16("xyY", t.Red.x, 0.0)?;
    h.is_good_fixed15_16("xyY", t.Red.y, 0.1)?;
    h.is_good_fixed15_16("xyY", t.Green.x, 0.3)?;
    h.is_good_fixed15_16("xyY", t.Green.y, 0.4)?;
    h.is_good_fixed15_16("xyY", t.Blue.x, 0.6)?;
    h.is_good_fixed15_16("xyY", t.Blue.y, 0.7)
}

const CHROMATICITY: Group = Group {
    title: "Tags holding chromaticity",
    tags: &[TagSig::CHROMATICITY],
    write: write_chromaticity,
    read: read_chromaticity,
};

/// C: `CheckColorantOrder` Pass 1. `cmsMAXCHANNELS` bytes, 15 down to 0.
fn write_colorant_order(p: &mut Profile, tag: TagSig) -> TestResult {
    let order: Vec<u8> = (0..16).map(|i| (16 - i - 1) as u8).collect();
    write(p, tag, TagValue::ColorantOrder(order))
}

/// C: `CheckColorantOrder` Pass 2.
fn read_colorant_order(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::ColorantOrder(o) = &*v else { return Err(format!("{:08x}: not a colorant order", tag.0)) };
    for i in 0..16 {
        if o.get(i) != Some(&((16 - i - 1) as u8)) {
            return Err(format!("{:08x}: colorant order differs at {i}", tag.0));
        }
    }
    Ok(())
}

const COLORANT_ORDER: Group = Group {
    title: "Tags holding colorant order",
    tags: &[TagSig::COLORANT_ORDER],
    write: write_colorant_order,
    read: read_colorant_order,
};

/// C: `CheckMeasurement` Pass 1. Backing (0.1, 0.2, 0.3), flare 1.0, geometry 1, D50, observer 1.
fn write_measurement(p: &mut Profile, tag: TagSig) -> TestResult {
    let m = MeasurementConditions {
        observer: 1,
        backing: CieXyz { X: 0.1, Y: 0.2, Z: 0.3 },
        geometry: 1,
        flare: 1.0,
        illuminant_type: ILLUMINANT_TYPE_D50,
    };
    write(p, tag, TagValue::Measurement(m))
}

/// C: `CheckMeasurement` Pass 2.
fn read_measurement(h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Measurement(m) = &*v else { return Err(format!("{:08x}: not a measurement", tag.0)) };
    h.is_good_fixed15_16("Backing", m.backing.X, 0.1)?;
    h.is_good_fixed15_16("Backing", m.backing.Y, 0.2)?;
    h.is_good_fixed15_16("Backing", m.backing.Z, 0.3)?;
    h.is_good_fixed15_16("Flare", m.flare, 1.0)?;
    if m.geometry != 1 || m.illuminant_type != ILLUMINANT_TYPE_D50 || m.observer != 1 {
        return Err(format!("{:08x}: geometry, illuminant or observer differs", tag.0));
    }
    Ok(())
}

const MEASUREMENT: Group = Group {
    title: "Tags holding measurement",
    tags: &[TagSig::MEASUREMENT],
    write: write_measurement,
    read: read_measurement,
};

/// C: `CheckScreening` Pass 1. One channel: frequency 2.0, angle 3.0, ellipse spot.
fn write_screening(p: &mut Profile, tag: TagSig) -> TestResult {
    let sc = Screening {
        flag: 0,
        channels: vec![ScreeningChannel { frequency: 2.0, screen_angle: 3.0, spot_shape: SPOT_ELLIPSE }],
    };
    write(p, tag, TagValue::Screening(sc))
}

/// C: `CheckScreening` Pass 2.
fn read_screening(h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Screening(s) = &*v else { return Err(format!("{:08x}: not a screening", tag.0)) };
    if s.channels.len() != 1 || s.flag != 0 {
        return Err(format!("{:08x}: channel count or flag differs", tag.0));
    }
    let ch = s.channels[0];
    h.is_good_fixed15_16("Freq", ch.frequency, 2.0)?;
    h.is_good_fixed15_16("Angle", ch.screen_angle, 3.0)?;
    if ch.spot_shape != SPOT_ELLIPSE {
        return Err(format!("{:08x}: spot shape differs", tag.0));
    }
    Ok(())
}

const SCREENING: Group = Group {
    title: "Tags using screening",
    tags: &[TagSig::SCREENING],
    write: write_screening,
    read: read_screening,
};

// ---- Raw tags, cicp, MHC2 --------------------------------------------------------------------------

/// C: `CheckRAWtags` Pass 1. `cmsWriteRawTag(h, 0x31323334, "data123", 7)`.
fn write_raw(p: &mut Profile, tag: TagSig) -> TestResult {
    p.write_raw_tag(tag, RAW_PAYLOAD).map_err(|e| format!("cmsWriteRawTag failed: {e}"))
}

/// C: `CheckRAWtags` Pass 2. `cmsReadRawTag` returns the seven bytes.
fn read_raw(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    match p.read_raw_tag(tag) {
        Ok(Some(v)) if v == RAW_PAYLOAD => Ok(()),
        Ok(Some(v)) => Err(format!("raw payload differs: {v:?}")),
        Ok(None) => Err("cmsReadRawTag returned no data".into()),
        Err(e) => Err(format!("cmsReadRawTag failed: {e}")),
    }
}

const RAW: Group = Group { title: "RAW tags", tags: &[RAW_SIG], write: write_raw, read: read_raw };

/// C: `Check_cicp` Pass 1. Primaries 1, transfer 13, matrix 0, full range.
fn write_cicp(p: &mut Profile, tag: TagSig) -> TestResult {
    let s = VideoSignalType {
        colour_primaries: 1,
        transfer_characteristics: 13,
        matrix_coefficients: 0,
        video_full_range_flag: 1,
    };
    write(p, tag, TagValue::VideoSignal(s))
}

/// C: `Check_cicp` Pass 2.
fn read_cicp(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::VideoSignal(s) = &*v else { return Err(format!("{:08x}: not a video signal", tag.0)) };
    if s.colour_primaries == 1 && s.transfer_characteristics == 13 && s.matrix_coefficients == 0 && s.video_full_range_flag == 1
    {
        Ok(())
    } else {
        Err("cicp fields differ".into())
    }
}

const CICP: Group = Group { title: "cicp Video Signal Type", tags: &[TagSig::CICP], write: write_cicp, read: read_cicp };

/// C: `Check_MHC2` Pass 1. Matrix from `SetMHC2Matrix`, three curves {0, 0.5, 1}, luminance 0.1 and 100.
fn write_mhc2(p: &mut Profile, tag: TagSig) -> TestResult {
    let curve = vec![0.0, 0.5, 1.0];
    let m = Mhc2 {
        curve_entries: 3,
        red_curve: curve.clone(),
        green_curve: curve.clone(),
        blue_curve: curve,
        min_luminance: 0.1,
        peak_luminance: 100.0,
        xyz2xyz_matrix: mhc2_matrix(),
    };
    write(p, tag, TagValue::Mhc2(m))
}

/// C: `Check_MHC2` Pass 2. Matrix up to 1/65535 and three curve entries.
fn read_mhc2(_h: &mut Harness, p: &Profile, tag: TagSig) -> TestResult {
    let v = read(p, tag)?;
    let TagValue::Mhc2(m) = &*v else { return Err(format!("{:08x}: not an MHC2 value", tag.0)) };
    if !is_original_mhc2_matrix(&m.xyz2xyz_matrix) {
        return Err("MHC2 matrix differs".into());
    }
    if m.curve_entries != 3 {
        return Err("MHC2 curve entries differ".into());
    }
    Ok(())
}

const MHC2: Group = Group { title: "Microsoft MHC2 tag", tags: &[TagSig::MHC2], write: write_mhc2, read: read_mhc2 };

/// Every simple group, in the order `CheckProfileCreation` runs them.
const GROUPS: &[Group] = &[
    XYZ,
    GAMMA,
    TEXT_SINGLE,
    TEXT,
    DATA,
    SIGNATURE,
    DATE_TIME,
    NAMED_COLOR_TABLE,
    NAMED_COLOR2,
    CHROMATIC_ADAPTATION,
    CHROMATICITY,
    COLORANT_ORDER,
    MEASUREMENT,
    SCREENING,
    RAW,
    CICP,
    MHC2,
];

/// Runs one group in its own profile: Pass 1 writes, save and reopen, Pass 2 reads.
fn run_group(g: &Group) {
    check(g.title, |h| {
        let mut p = new_profile(h);
        for &t in g.tags {
            (g.write)(&mut p, t)?;
        }
        let q = reopen(h, &p)?;
        for &t in g.tags {
            (g.read)(h, &q, t)?;
        }
        Ok(())
    });
}

#[test]
fn xyz_tags() {
    run_group(&XYZ);
}

#[test]
fn gamma_tags() {
    run_group(&GAMMA);
}

#[test]
fn single_text_tags() {
    run_group(&TEXT_SINGLE);
}

#[test]
fn localized_text_tags() {
    run_group(&TEXT);
}

#[test]
fn data_tags() {
    run_group(&DATA);
}

#[test]
fn signature_tags() {
    run_group(&SIGNATURE);
}

#[test]
fn date_time_tags() {
    run_group(&DATE_TIME);
}

#[test]
fn colorant_table_tags() {
    run_group(&NAMED_COLOR_TABLE);
}

#[test]
fn named_color2_tag_4096() {
    run_group(&NAMED_COLOR2);
}

#[test]
fn chad_tag() {
    run_group(&CHROMATIC_ADAPTATION);
}

#[test]
fn chromaticity_tag() {
    run_group(&CHROMATICITY);
}

#[test]
fn colorant_order_tag() {
    run_group(&COLORANT_ORDER);
}

#[test]
fn measurement_tag() {
    run_group(&MEASUREMENT);
}

#[test]
fn screening_tag() {
    run_group(&SCREENING);
}

#[test]
fn raw_tag_unknown_signature() {
    run_group(&RAW);
}

#[test]
fn cicp_tag() {
    run_group(&CICP);
}

#[test]
fn mhc2_tag() {
    run_group(&MHC2);
}

/// C: the simple-tag part of `CheckProfileCreation`. All groups share one profile, and one save and reopen
/// takes it from Pass 1 to Pass 2.
#[test]
fn all_simple_tags_in_one_profile() {
    check("Simple tags in one profile", |h| {
        let mut p = new_profile(h);
        for g in GROUPS {
            for &t in g.tags {
                (g.write)(&mut p, t)?;
            }
        }
        let q = reopen(h, &p)?;
        for g in GROUPS {
            h.sub_test(g.title);
            for &t in g.tags {
                (g.read)(h, &q, t)?;
            }
        }
        Ok(())
    });
}

/// C: `IsOriginalMHC2Matrix` must reject a changed element and accept the original matrix.
#[test]
fn mhc2_matrix_helpers() {
    let mut m = mhc2_matrix();
    assert!(is_original_mhc2_matrix(&m));
    assert!(close_enough(1.0, 1.0 + 0.5 / 65535.0));
    assert!(!close_enough(1.0, 1.0 + 2.0 / 65535.0));
    m[2][1] += 0.001;
    assert!(!is_original_mhc2_matrix(&m));
}

/// Pass 2 must fail on a profile that lacks the tag (C: `cmsReadTag` returns NULL and the check returns 0).
#[test]
fn missing_tag_fails_pass_two() {
    check("Missing tag", |h| {
        let p = new_profile(h);
        if read_xyz(h, &p, TagSig::LUMINANCE).is_ok() {
            return Err("reading an absent tag must fail".into());
        }
        Ok(())
    });
}
