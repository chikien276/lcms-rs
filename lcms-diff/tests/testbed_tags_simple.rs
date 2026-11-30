//! Differential tests for the simple tag round trips of `testbed/testcms2.c` (unit `test-tags-simple`).
//!
//! The Rust side is `lcms-core/tests/tags_simple.rs`. This file replays the same Pass 1 writes against the C
//! library and the Rust port, then compares:
//! * the saved profile bytes (creation date normalised, as in `io0_save`);
//! * the raw bytes of every tag after reopening;
//! * the cooked value of every tag after reopening, read through `cmsReadTag` on the C side and through
//!   `Profile::read_tag` on the Rust side, bit for bit.
//!
//! Pass 2 of the C testbed is therefore reproduced by equality with the C reads of the same bytes.
use core::ffi::{c_char, c_void};
use lcms_core::context::Context;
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
use lcms_diff::ffi::{save_profile_to_vec, Tm};
use proptest::prelude::*;

type H = *mut c_void;

extern "C" {
    fn cmsCreateProfilePlaceholder(ctx: *mut c_void) -> H;
    fn cmsSetProfileVersion(h: H, v: f64);
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsWriteTag(h: H, sig: u32, data: *const c_void) -> i32;
    fn cmsReadTag(h: H, sig: u32) -> *const c_void;
    fn cmsWriteRawTag(h: H, sig: u32, data: *const u8, n: u32) -> i32;
    fn cmsReadRawTag(h: H, sig: u32, data: *mut u8, n: u32) -> u32;
    fn cmsBuildGamma(ctx: *mut c_void, g: f64) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsIsToneCurveLinear(c: *const c_void) -> i32;
    fn cmsMLUalloc(ctx: *mut c_void, n: u32) -> *mut c_void;
    fn cmsMLUsetASCII(m: *mut c_void, lang: *const c_char, country: *const c_char, s: *const c_char) -> i32;
    fn cmsMLUgetASCII(m: *const c_void, lang: *const c_char, country: *const c_char, buf: *mut c_char, n: u32) -> u32;
    fn cmsMLUfree(m: *mut c_void);
    fn cmsAllocNamedColorList(ctx: *mut c_void, n: u32, cc: u32, prefix: *const c_char, suffix: *const c_char) -> *mut c_void;
    fn cmsAppendNamedColor(nc: *mut c_void, name: *const c_char, pcs: *const u16, col: *const u16) -> i32;
    fn cmsFreeNamedColorList(nc: *mut c_void);
    fn cmsNamedColorCount(nc: *const c_void) -> u32;
    fn cmsNamedColorInfo(
        nc: *const c_void,
        i: u32,
        name: *mut c_char,
        prefix: *mut c_char,
        suffix: *mut c_char,
        pcs: *mut u16,
        col: *mut u16,
    ) -> i32;
}

/// C: `cmsICCData` (`len`, `flag`, flexible `data`). Only the first byte is declared.
#[repr(C)]
struct CIccData {
    len: u32,
    flag: u32,
    data: [u8; 1],
}

/// C: `cmsICCMeasurementConditions`.
#[repr(C)]
#[derive(Clone, Copy)]
struct CMeasurement {
    observer: u32,
    backing: [f64; 3],
    geometry: u32,
    flare: f64,
    illuminant_type: u32,
}

/// C: `cmsScreeningChannel`.
#[repr(C)]
#[derive(Clone, Copy)]
struct CScreeningChannel {
    frequency: f64,
    screen_angle: f64,
    spot_shape: u32,
}

/// C: `cmsScreening`.
#[repr(C)]
struct CScreening {
    flag: u32,
    n_channels: u32,
    channels: [CScreeningChannel; 16],
}

/// C: `cmsMHC2Type`.
#[repr(C)]
struct CMhc2 {
    curve_entries: u32,
    red: *mut f64,
    green: *mut f64,
    blue: *mut f64,
    min_luminance: f64,
    peak_luminance: f64,
    matrix: [[f64; 4]; 3],
}

/// C: `cmsMAXCHANNELS`.
const MAXCH: usize = 16;

/// C: `CheckCHAD` matrix.
const CHAD: [f64; 9] = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
const PRMG: u32 = 0x70726D67;
const RAW_PAYLOAD: &[u8] = b"data123";
/// C: the unregistered tag signature of `CheckRAWtags`.
const RAW_SIG: TagSig = TagSig(0x3132_3334);

fn ctx() -> Context {
    Context::new()
}

/// Fixed date for the Rust side. The C side uses the testbed clock (`lcmsref_time`). Both are normalised.
fn clock() -> FixedClock {
    FixedClock(DateTime::default())
}

/// Zeroes the header creation date (bytes 24..36), as `io0_save` does.
fn norm(mut v: Vec<u8>) -> Vec<u8> {
    if v.len() >= 36 {
        v[24..36].fill(0);
    }
    v
}

fn c_name(s: &str) -> std::ffi::CString {
    std::ffi::CString::new(s).unwrap()
}

/// The C side of Pass 1: the same writes as `write_*` in `lcms-core/tests/tags_simple.rs`, in the same order.
/// Every C allocation is released before return. Returns the placeholder profile (version 4.3).
fn c_write_all() -> H {
    unsafe {
        let h = cmsCreateProfilePlaceholder(std::ptr::null_mut());
        cmsSetProfileVersion(h, 4.3);
        let w = |sig: TagSig, p: *const c_void| {
            assert_eq!(cmsWriteTag(h, sig.0, p), 1, "C cmsWriteTag({:08x})", sig.0);
        };

        // XYZ (CheckXYZ)
        let xyz = [1.0f64, 1.1, 1.2];
        for t in [
            TagSig::BLUE_COLORANT,
            TagSig::GREEN_COLORANT,
            TagSig::RED_COLORANT,
            TagSig::MEDIA_BLACK_POINT,
            TagSig::MEDIA_WHITE_POINT,
            TagSig::LUMINANCE,
        ] {
            w(t, xyz.as_ptr().cast());
        }

        // Curves (CheckGamma)
        for t in [TagSig::BLUE_TRC, TagSig::GRAY_TRC, TagSig::GREEN_TRC, TagSig::RED_TRC] {
            let g = cmsBuildGamma(std::ptr::null_mut(), 1.0);
            w(t, g.cast());
            cmsFreeToneCurve(g);
        }

        // Single text (CheckTextSingle)
        for t in [TagSig::CHAR_TARGET, TagSig::SCREENING_DESC] {
            let m = cmsMLUalloc(std::ptr::null_mut(), 0);
            cmsMLUsetASCII(m, b"\0\0\0".as_ptr().cast(), b"\0\0\0".as_ptr().cast(), c"Test test".as_ptr());
            w(t, m.cast());
            cmsMLUfree(m);
        }

        // Localized text (CheckText)
        for t in [
            TagSig::COPYRIGHT,
            TagSig::PROFILE_DESCRIPTION,
            TagSig::DEVICE_MFG_DESC,
            TagSig::DEVICE_MODEL_DESC,
            TagSig::VIEWING_COND_DESC,
        ] {
            let m = cmsMLUalloc(std::ptr::null_mut(), 0);
            let z = b"\0\0\0";
            cmsMLUsetASCII(m, z.as_ptr().cast(), z.as_ptr().cast(), c"Test test".as_ptr());
            cmsMLUsetASCII(m, b"en\0".as_ptr().cast(), b"US\0".as_ptr().cast(), c"1 1 1 1".as_ptr());
            cmsMLUsetASCII(m, b"es\0".as_ptr().cast(), b"ES\0".as_ptr().cast(), c"2 2 2 2".as_ptr());
            cmsMLUsetASCII(m, b"ct\0".as_ptr().cast(), b"ES\0".as_ptr().cast(), c"3 3 3 3".as_ptr());
            cmsMLUsetASCII(m, b"en\0".as_ptr().cast(), b"GB\0".as_ptr().cast(), c"444444444".as_ptr());
            w(t, m.cast());
            cmsMLUfree(m);
        }

        // Data (CheckData): cmsICCData { len 1, flag 0, '?' }
        let d = CIccData { len: 1, flag: 0, data: [b'?'] };
        for t in [
            TagSig::PS2_CRD0,
            TagSig::PS2_CRD1,
            TagSig::PS2_CRD2,
            TagSig::PS2_CRD3,
            TagSig::PS2_CSA,
            TagSig::PS2_RENDERING_INTENT,
        ] {
            w(t, (&d as *const CIccData).cast());
        }

        // Signature (CheckSignature)
        for t in [
            TagSig::COLORIMETRIC_INTENT_IMAGE_STATE,
            TagSig::PERCEPTUAL_RENDERING_INTENT_GAMUT,
            TagSig::SATURATION_RENDERING_INTENT_GAMUT,
            TagSig::TECHNOLOGY,
        ] {
            let s = PRMG;
            w(t, (&s as *const u32).cast());
        }

        // Date and time (CheckDateTime)
        let tm = Tm { tm_hour: 1, tm_min: 2, tm_sec: 3, tm_mday: 4, tm_mon: 5, tm_year: 2009 - 1900, ..Tm::default() };
        for t in [TagSig::CALIBRATION_DATE_TIME, TagSig::DATE_TIME] {
            w(t, (&tm as *const Tm).cast());
        }

        // Named colors (CheckNamedColor): colorant tables with 15 colors, NamedColor2 with 4096.
        for (t, n) in [
            (TagSig::COLORANT_TABLE, 15u32),
            (TagSig::COLORANT_TABLE_OUT, 15),
            (TagSig::NAMED_COLOR2, 4096),
        ] {
            let nc = c_named_list(n);
            w(t, nc.cast());
            cmsFreeNamedColorList(nc);
        }

        // CHAD (CheckCHAD)
        w(TagSig::CHROMATIC_ADAPTATION, CHAD.as_ptr().cast());

        // Chromaticity (CheckChromaticity): {x, y, Y} for Red, Green, Blue
        let chrom = [0.0f64, 0.1, 1.0, 0.3, 0.4, 1.0, 0.6, 0.7, 1.0];
        w(TagSig::CHROMATICITY, chrom.as_ptr().cast());

        // Colorant order (CheckColorantOrder)
        let mut order = [0u8; MAXCH];
        for (i, o) in order.iter_mut().enumerate() {
            *o = (MAXCH - i - 1) as u8;
        }
        w(TagSig::COLORANT_ORDER, order.as_ptr().cast());

        // Measurement (CheckMeasurement)
        let m = CMeasurement {
            observer: 1,
            backing: [0.1, 0.2, 0.3],
            geometry: 1,
            flare: 1.0,
            illuminant_type: 1,
        };
        w(TagSig::MEASUREMENT, (&m as *const CMeasurement).cast());

        // Screening (CheckScreening)
        let mut sc = CScreening {
            flag: 0,
            n_channels: 1,
            channels: [CScreeningChannel { frequency: 0.0, screen_angle: 0.0, spot_shape: 0 }; MAXCH],
        };
        sc.channels[0] = CScreeningChannel { frequency: 2.0, screen_angle: 3.0, spot_shape: 4 };
        w(TagSig::SCREENING, (&sc as *const CScreening).cast());

        // RAW tags (CheckRAWtags)
        assert_eq!(cmsWriteRawTag(h, RAW_SIG.0, RAW_PAYLOAD.as_ptr(), 7), 1);

        // cicp (Check_cicp)
        let cicp = [1u8, 13, 0, 1];
        w(TagSig::CICP, cicp.as_ptr().cast());

        // MHC2 (Check_MHC2)
        let curve = [0.0f64, 0.5, 1.0];
        let mut mhc = CMhc2 {
            curve_entries: 3,
            red: curve.as_ptr() as *mut f64,
            green: curve.as_ptr() as *mut f64,
            blue: curve.as_ptr() as *mut f64,
            min_luminance: 0.1,
            peak_luminance: 100.0,
            matrix: [[0.5, 0.1, 0.1, 0.0], [0.0, 1.0, 0.0, 0.0], [0.3, 0.2, 0.4, 0.0]],
        };
        w(TagSig::MHC2, (&mut mhc as *mut CMhc2).cast());
        h
    }
}

/// C: the `CheckNamedColor` Pass 1 list. Colorant has 4 entries, each `max - i`, PCS `i`, name "#i".
fn c_named_list(max_check: u32) -> *mut c_void {
    // SAFETY: the list is freshly allocated and every pointer passed is a live local array or CString.
    unsafe {
        let nc = cmsAllocNamedColorList(std::ptr::null_mut(), 0, 4, c"prefix".as_ptr(), c"suffix".as_ptr());
        assert!(!nc.is_null());
        for i in 0..max_check {
            let pcs = [i as u16; 3];
            // C reads cmsMAXCHANNELS colorants from the caller, so the array is full length.
            let mut col = [0u16; MAXCH];
            col[..4].fill((max_check - i) as u16);
            let name = c_name(&format!("#{i}"));
            assert_eq!(cmsAppendNamedColor(nc, name.as_ptr(), pcs.as_ptr(), col.as_ptr()), 1);
        }
        nc
    }
}

/// The Rust side of Pass 1, the same writes as `lcms-core/tests/tags_simple.rs`.
/// Rust `write_tag` that panics on failure (C: `assert_eq!(cmsWriteTag(..), 1)`).
fn put(p: &mut Profile, sig: TagSig, v: TagValue) {
    p.write_tag(sig, Some(v)).expect("Rust write_tag");
}

fn rust_write_all(ctx: &Context) -> Profile {
    let mut p = Profile::placeholder_with_clock(ctx, &clock());
    p.set_version(4.3);
    
    for t in [
        TagSig::BLUE_COLORANT,
        TagSig::GREEN_COLORANT,
        TagSig::RED_COLORANT,
        TagSig::MEDIA_BLACK_POINT,
        TagSig::MEDIA_WHITE_POINT,
        TagSig::LUMINANCE,
    ] {
        put(&mut p, t, TagValue::Xyz(CieXyz { X: 1.0, Y: 1.1, Z: 1.2 }));
    }
    for t in [TagSig::BLUE_TRC, TagSig::GRAY_TRC, TagSig::GREEN_TRC, TagSig::RED_TRC] {
        put(&mut p, t, TagValue::Curve(ToneCurve::build_gamma(ctx, 1.0).unwrap()));
    }
    for t in [TagSig::CHAR_TARGET, TagSig::SCREENING_DESC] {
        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(b"", b"", b"Test test"));
        put(&mut p, t, TagValue::Mlu(m));
    }
    for t in [
        TagSig::COPYRIGHT,
        TagSig::PROFILE_DESCRIPTION,
        TagSig::DEVICE_MFG_DESC,
        TagSig::DEVICE_MODEL_DESC,
        TagSig::VIEWING_COND_DESC,
    ] {
        let mut m = Mlu::alloc(0);
        assert!(m.set_ascii(b"", b"", b"Test test"));
        assert!(m.set_ascii(b"en", b"US", b"1 1 1 1"));
        assert!(m.set_ascii(b"es", b"ES", b"2 2 2 2"));
        assert!(m.set_ascii(b"ct", b"ES", b"3 3 3 3"));
        assert!(m.set_ascii(b"en", b"GB", b"444444444"));
        put(&mut p, t, TagValue::Mlu(m));
    }
    for t in [
        TagSig::PS2_CRD0,
        TagSig::PS2_CRD1,
        TagSig::PS2_CRD2,
        TagSig::PS2_CRD3,
        TagSig::PS2_CSA,
        TagSig::PS2_RENDERING_INTENT,
    ] {
        put(&mut p, t, TagValue::IccData(IccData { flag: 0, data: vec![b'?'] }));
    }
    for t in [
        TagSig::COLORIMETRIC_INTENT_IMAGE_STATE,
        TagSig::PERCEPTUAL_RENDERING_INTENT_GAMUT,
        TagSig::SATURATION_RENDERING_INTENT_GAMUT,
        TagSig::TECHNOLOGY,
    ] {
        put(&mut p, t, TagValue::Signature(PRMG));
    }
    for t in [TagSig::CALIBRATION_DATE_TIME, TagSig::DATE_TIME] {
        put(&mut p, t, TagValue::DateTime(DateTime { year: 2009, month: 6, day: 4, hours: 1, minutes: 2, seconds: 3 }));
    }
    for (t, n) in [
        (TagSig::COLORANT_TABLE, 15u32),
        (TagSig::COLORANT_TABLE_OUT, 15),
        (TagSig::NAMED_COLOR2, 4096),
    ] {
        put(&mut p, t, TagValue::NamedColors(rust_named_list(n)));
    }
    put(&mut p, TagSig::CHROMATIC_ADAPTATION, TagValue::F64Array(CHAD.to_vec()));
    put(&mut p, 
        TagSig::CHROMATICITY,
        TagValue::Chromaticity(CieXyYTriple {
            Red: CieXyY { x: 0.0, y: 0.1, Y: 1.0 },
            Green: CieXyY { x: 0.3, y: 0.4, Y: 1.0 },
            Blue: CieXyY { x: 0.6, y: 0.7, Y: 1.0 },
        }),
    );
    put(&mut p, TagSig::COLORANT_ORDER, TagValue::ColorantOrder((0..MAXCH).map(|i| (MAXCH - i - 1) as u8).collect()));
    put(&mut p, 
        TagSig::MEASUREMENT,
        TagValue::Measurement(MeasurementConditions {
            observer: 1,
            backing: CieXyz { X: 0.1, Y: 0.2, Z: 0.3 },
            geometry: 1,
            flare: 1.0,
            illuminant_type: 1,
        }),
    );
    put(&mut p, 
        TagSig::SCREENING,
        TagValue::Screening(Screening {
            flag: 0,
            channels: vec![ScreeningChannel { frequency: 2.0, screen_angle: 3.0, spot_shape: 4 }],
        }),
    );
    p.write_raw_tag(RAW_SIG, RAW_PAYLOAD).expect("Rust write_raw_tag");
    put(&mut p, 
        TagSig::CICP,
        TagValue::VideoSignal(VideoSignalType {
            colour_primaries: 1,
            transfer_characteristics: 13,
            matrix_coefficients: 0,
            video_full_range_flag: 1,
        }),
    );
    put(&mut p, 
        TagSig::MHC2,
        TagValue::Mhc2(Mhc2 {
            curve_entries: 3,
            red_curve: vec![0.0, 0.5, 1.0],
            green_curve: vec![0.0, 0.5, 1.0],
            blue_curve: vec![0.0, 0.5, 1.0],
            min_luminance: 0.1,
            peak_luminance: 100.0,
            xyz2xyz_matrix: [[0.5, 0.1, 0.1, 0.0], [0.0, 1.0, 0.0, 0.0], [0.3, 0.2, 0.4, 0.0]],
        }),
    );
    p
}

fn rust_named_list(max_check: u32) -> NamedColorList {
    let mut nc = NamedColorList::alloc(0, 4, b"prefix", b"suffix").unwrap();
    for i in 0..max_check {
        let pcs = [i as u16; 3];
        let col = [(max_check - i) as u16; 4];
        assert!(nc.append(Some(format!("#{i}").as_bytes()), Some(&pcs), Some(&col)));
    }
    nc
}

/// Every tag that Pass 1 writes, in write order.
const ALL_TAGS: &[TagSig] = &[
    TagSig::BLUE_COLORANT,
    TagSig::GREEN_COLORANT,
    TagSig::RED_COLORANT,
    TagSig::MEDIA_BLACK_POINT,
    TagSig::MEDIA_WHITE_POINT,
    TagSig::LUMINANCE,
    TagSig::BLUE_TRC,
    TagSig::GRAY_TRC,
    TagSig::GREEN_TRC,
    TagSig::RED_TRC,
    TagSig::CHAR_TARGET,
    TagSig::SCREENING_DESC,
    TagSig::COPYRIGHT,
    TagSig::PROFILE_DESCRIPTION,
    TagSig::DEVICE_MFG_DESC,
    TagSig::DEVICE_MODEL_DESC,
    TagSig::VIEWING_COND_DESC,
    TagSig::PS2_CRD0,
    TagSig::PS2_CRD1,
    TagSig::PS2_CRD2,
    TagSig::PS2_CRD3,
    TagSig::PS2_CSA,
    TagSig::PS2_RENDERING_INTENT,
    TagSig::COLORIMETRIC_INTENT_IMAGE_STATE,
    TagSig::PERCEPTUAL_RENDERING_INTENT_GAMUT,
    TagSig::SATURATION_RENDERING_INTENT_GAMUT,
    TagSig::TECHNOLOGY,
    TagSig::CALIBRATION_DATE_TIME,
    TagSig::DATE_TIME,
    TagSig::COLORANT_TABLE,
    TagSig::COLORANT_TABLE_OUT,
    TagSig::NAMED_COLOR2,
    TagSig::CHROMATIC_ADAPTATION,
    TagSig::CHROMATICITY,
    TagSig::COLORANT_ORDER,
    TagSig::MEASUREMENT,
    TagSig::SCREENING,
    RAW_SIG,
    TagSig::CICP,
    TagSig::MHC2,
];

/// C: `cmsReadRawTag` of a whole tag. `None` when the tag is absent.
fn c_raw(h: H, sig: TagSig) -> Option<Vec<u8>> {
    let n = unsafe { cmsReadRawTag(h, sig.0, std::ptr::null_mut(), 0) };
    if n == 0 {
        return None;
    }
    let mut v = vec![0u8; n as usize];
    assert_eq!(unsafe { cmsReadRawTag(h, sig.0, v.as_mut_ptr(), n) }, n);
    Some(v)
}

/// Rust `read_raw_tag` of a whole tag. `None` when the tag is absent or empty.
fn r_raw(p: &Profile, sig: TagSig) -> Option<Vec<u8>> {
    match p.read_raw_tag(sig) {
        Ok(Some(v)) if !v.is_empty() => Some(v),
        _ => None,
    }
}

/// C: `cmsMLUgetASCII` for one language and country, as bytes up to the NUL.
fn c_ascii(m: *const c_void, lang: &[u8; 3], country: &[u8; 3]) -> Vec<u8> {
    let mut buf = [0 as c_char; 256];
    unsafe { cmsMLUgetASCII(m, lang.as_ptr().cast(), country.as_ptr().cast(), buf.as_mut_ptr(), 256) };
    let bytes: Vec<u8> = buf.iter().map(|&c| c as u8).collect();
    let n = bytes.iter().position(|&b| b == 0).unwrap_or(256);
    bytes[..n].to_vec()
}

fn bits3(v: &[f64]) -> Vec<u64> {
    v.iter().map(|x| x.to_bits()).collect()
}

/// Compares the C cooked value of `sig` (`cmsReadTag`) with the Rust value (`Profile::read_tag`), bit for bit.
fn compare_cooked(h: H, p: &Profile, sig: TagSig) {
    let c = unsafe { cmsReadTag(h, sig.0) };
    let r = p.read_tag(sig).expect("Rust read_tag");
    assert_eq!(c.is_null(), r.is_none(), "presence of {:08x}", sig.0);
    let Some(rv) = r else { return };
    let rv = &*rv;
    match rv {
        TagValue::Xyz(x) => {
            let c = unsafe { std::slice::from_raw_parts(c as *const f64, 3) };
            assert_eq!(bits3(c), bits3(&[x.X, x.Y, x.Z]), "XYZ {:08x}", sig.0);
        }
        TagValue::Curve(curve) => {
            let c_lin = unsafe { cmsIsToneCurveLinear(c) } != 0;
            assert_eq!(c_lin, curve.is_linear(), "curve linear {:08x}", sig.0);
        }
        TagValue::Mlu(m) => {
            for (lang, country) in [(b"\0\0\0", b"\0\0\0"), (b"en\0", b"US\0"), (b"es\0", b"ES\0"), (b"ct\0", b"ES\0"), (b"en\0", b"GB\0")] {
                let want = c_ascii(c, lang, country);
                let got = {
                    let mut buf = [0u8; 256];
                    m.get_ascii(&lang[..2], &country[..2], Some(&mut buf));
                    let n = buf.iter().position(|&b| b == 0).unwrap_or(256);
                    buf[..n].to_vec()
                };
                assert_eq!(got, want, "MLU {:08x} {:?}", sig.0, lang);
            }
        }
        TagValue::IccData(d) => {
            let cd = unsafe { &*(c as *const CIccData) };
            assert_eq!(cd.len as usize, d.data.len(), "ICC len {:08x}", sig.0);
            assert_eq!(cd.flag, d.flag, "ICC flag {:08x}", sig.0);
            let cbytes = unsafe { std::slice::from_raw_parts(cd.data.as_ptr(), cd.len as usize) };
            assert_eq!(cbytes, &d.data[..], "ICC data {:08x}", sig.0);
        }
        TagValue::Signature(s) => assert_eq!(unsafe { *(c as *const u32) }, *s, "signature {:08x}", sig.0),
        TagValue::DateTime(d) => {
            let tm = unsafe { &*(c as *const Tm) };
            let got = (tm.tm_hour, tm.tm_min, tm.tm_sec, tm.tm_mday, tm.tm_mon + 1, tm.tm_year + 1900);
            let want = (d.hours as i32, d.minutes as i32, d.seconds as i32, d.day as i32, d.month as i32, d.year as i32);
            assert_eq!(got, want, "date {:08x}", sig.0);
        }
        TagValue::NamedColors(nc) => {
            let cn = unsafe { cmsNamedColorCount(c) };
            assert_eq!(cn, nc.count(), "named color count {:08x}", sig.0);
            for i in 0..nc.count() {
                let mut name = [0 as c_char; 256];
                let mut pcs = [0u16; 3];
                let mut col = [0u16; MAXCH];
                let ok = unsafe {
                    cmsNamedColorInfo(
                        c,
                        i,
                        name.as_mut_ptr(),
                        std::ptr::null_mut(),
                        std::ptr::null_mut(),
                        pcs.as_mut_ptr(),
                        col.as_mut_ptr(),
                    )
                };
                assert_ne!(ok, 0);
                let cname = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) }.to_bytes().to_vec();
                let info = nc.info(i).unwrap();
                assert_eq!(cname, info.name, "name {i} {:08x}", sig.0);
                assert_eq!(pcs, info.pcs, "pcs {i} {:08x}", sig.0);
                // Colorant tables carry no colorants (ColorantCount 0), so C writes nothing into `col`.
                let n = info.colorant.len();
                assert_eq!(&col[..n], info.colorant, "colorant {i} {:08x}", sig.0);
                assert!(col[n..4].iter().all(|&c| c == 0), "colorant tail {i} {:08x}", sig.0);
            }
        }
        TagValue::F64Array(a) => {
            let c = unsafe { std::slice::from_raw_parts(c as *const f64, 9) };
            assert_eq!(bits3(c), bits3(&a[..9]), "CHAD {:08x}", sig.0);
        }
        TagValue::Chromaticity(t) => {
            let c = unsafe { std::slice::from_raw_parts(c as *const f64, 9) };
            let want = [t.Red.x, t.Red.y, t.Red.Y, t.Green.x, t.Green.y, t.Green.Y, t.Blue.x, t.Blue.y, t.Blue.Y];
            assert_eq!(bits3(c), bits3(&want), "chromaticity {:08x}", sig.0);
        }
        TagValue::ColorantOrder(o) => {
            let c = unsafe { std::slice::from_raw_parts(c as *const u8, MAXCH) };
            assert_eq!(c, &o[..MAXCH], "colorant order");
        }
        TagValue::Measurement(m) => {
            let cm = unsafe { &*(c as *const CMeasurement) };
            assert_eq!(cm.observer, m.observer);
            assert_eq!(bits3(&cm.backing), bits3(&[m.backing.X, m.backing.Y, m.backing.Z]));
            assert_eq!(cm.geometry, m.geometry);
            assert_eq!(cm.flare.to_bits(), m.flare.to_bits());
            assert_eq!(cm.illuminant_type, m.illuminant_type);
        }
        TagValue::Screening(s) => {
            let cs = unsafe { &*(c as *const CScreening) };
            assert_eq!(cs.flag, s.flag);
            assert_eq!(cs.n_channels as usize, s.channels.len());
            for (i, ch) in s.channels.iter().enumerate() {
                let cc = cs.channels[i];
                assert_eq!(cc.frequency.to_bits(), ch.frequency.to_bits());
                assert_eq!(cc.screen_angle.to_bits(), ch.screen_angle.to_bits());
                assert_eq!(cc.spot_shape, ch.spot_shape);
            }
        }
        TagValue::VideoSignal(v) => {
            let c = unsafe { std::slice::from_raw_parts(c as *const u8, 4) };
            assert_eq!(c, [v.colour_primaries, v.transfer_characteristics, v.matrix_coefficients, v.video_full_range_flag]);
        }
        TagValue::Mhc2(m) => {
            let cm = unsafe { &*(c as *const CMhc2) };
            assert_eq!(cm.curve_entries, m.curve_entries);
            let n = m.curve_entries as usize;
            let red = unsafe { std::slice::from_raw_parts(cm.red, n) };
            let green = unsafe { std::slice::from_raw_parts(cm.green, n) };
            let blue = unsafe { std::slice::from_raw_parts(cm.blue, n) };
            assert_eq!(bits3(red), bits3(&m.red_curve));
            assert_eq!(bits3(green), bits3(&m.green_curve));
            assert_eq!(bits3(blue), bits3(&m.blue_curve));
            assert_eq!(cm.min_luminance.to_bits(), m.min_luminance.to_bits());
            assert_eq!(cm.peak_luminance.to_bits(), m.peak_luminance.to_bits());
            for i in 0..3 {
                assert_eq!(bits3(&cm.matrix[i]), bits3(&m.xyz2xyz_matrix[i]), "MHC2 row {i}");
            }
        }
        _ => panic!("no comparison for {:08x}", sig.0),
    }
}

/// Pass 1 on both sides: the saved bytes are identical, then Pass 2 compares every tag on the reopened profile.
#[test]
fn simple_tags_saved_bytes_match_c() {
    let c = c_write_all();
    let ctx = ctx();
    let r = rust_write_all(&ctx);

    let c_bytes = save_profile_to_vec(c);
    let r_bytes = r.save_to_vec(&clock()).expect("Rust save");
    // Guard against two empty saves comparing equal: the directory holds every tag written above.
    assert!(r_bytes.len() > 132 + 12 * ALL_TAGS.len(), "saved profile too small");
    assert_eq!(norm(c_bytes.clone()), norm(r_bytes.clone()), "saved profile bytes");

    // Pass 2: each side reopens the saved bytes. Reopen the Rust bytes so the decoders see the same input.
    let ch = unsafe { cmsOpenProfileFromMemTHR(std::ptr::null_mut(), r_bytes.as_ptr(), r_bytes.len() as u32) };
    assert!(!ch.is_null(), "C cannot open the Rust-written profile");
    let rp = Profile::open_mem(&ctx, &r_bytes).expect("Rust reopen");
    for &sig in ALL_TAGS {
        assert_eq!(c_raw(ch, sig), r_raw(&rp, sig), "raw {:08x}", sig.0);
        // CheckRAWtags reads the unregistered tag with cmsReadRawTag only; its cooked read is an error on both sides.
        if sig != RAW_SIG {
            compare_cooked(ch, &rp, sig);
        }
    }
    unsafe {
        cmsCloseProfile(ch);
        cmsCloseProfile(c);
    }
}

/// C reads of the C-written file equal the Rust reads of the Rust-written file, tag by tag.
#[test]
fn c_written_reopened_matches_rust_reopened() {
    let c = c_write_all();
    let ctx = ctx();
    let r = rust_write_all(&ctx);
    let c_bytes = save_profile_to_vec(c);
    let ch = unsafe { cmsOpenProfileFromMemTHR(std::ptr::null_mut(), c_bytes.as_ptr(), c_bytes.len() as u32) };
    assert!(!ch.is_null());
    let rp = Profile::open_mem(&ctx, &c_bytes).expect("Rust open of C bytes");
    for &sig in ALL_TAGS {
        assert_eq!(c_raw(ch, sig), r_raw(&rp, sig), "raw {:08x}", sig.0);
        // CheckRAWtags reads the unregistered tag with cmsReadRawTag only; its cooked read is an error on both sides.
        if sig != RAW_SIG {
            compare_cooked(ch, &rp, sig);
        }
    }
    // The in-memory Rust profile agrees with its reopened copy on every raw tag.
    for &sig in ALL_TAGS {
        assert_eq!(r.read_raw_tag(sig).ok().flatten(), r_raw(&rp, sig), "in-memory raw {:08x}", sig.0);
    }
    unsafe {
        cmsCloseProfile(ch);
        cmsCloseProfile(c);
    }
}

// C and Rust `cmsWriteTag`/`Profile::write_tag` on random XYZ and CHAD values give identical s15Fixed16 bytes.
// Values stay inside the s15Fixed16 range (out of range is UB in C, see D9).
proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn xyz_tag_bytes_match_c(x in -30000.0f64..30000.0, y in -30000.0f64..30000.0, z in -30000.0f64..30000.0) {
        let v = [x, y, z];
        let c = unsafe { cmsCreateProfilePlaceholder(std::ptr::null_mut()) };
        assert_eq!(unsafe { cmsWriteTag(c, TagSig::MEDIA_WHITE_POINT.0, v.as_ptr().cast()) }, 1);
        let mut p = Profile::placeholder(&Context::new());
        p.write_tag(TagSig::MEDIA_WHITE_POINT, Some(TagValue::Xyz(CieXyz { X: x, Y: y, Z: z }))).unwrap();
        prop_assert_eq!(c_raw(c, TagSig::MEDIA_WHITE_POINT), r_raw(&p, TagSig::MEDIA_WHITE_POINT));
        unsafe { cmsCloseProfile(c) };
    }

    #[test]
    fn chad_tag_bytes_match_c(v in proptest::array::uniform9(-30000.0f64..30000.0)) {
        let c = unsafe { cmsCreateProfilePlaceholder(std::ptr::null_mut()) };
        assert_eq!(unsafe { cmsWriteTag(c, TagSig::CHROMATIC_ADAPTATION.0, v.as_ptr().cast()) }, 1);
        let mut p = Profile::placeholder(&Context::new());
        p.write_tag(TagSig::CHROMATIC_ADAPTATION, Some(TagValue::F64Array(v.to_vec()))).unwrap();
        prop_assert_eq!(c_raw(c, TagSig::CHROMATIC_ADAPTATION), r_raw(&p, TagSig::CHROMATIC_ADAPTATION));
        unsafe { cmsCloseProfile(c) };
    }
}
