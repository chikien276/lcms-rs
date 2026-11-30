//! Differential tests for src/cmsio1.c, unit io1-info-whitepoint: `_cmsReadMediaWhitePoint`, `_cmsReadCHAD`, the
//! static `ReadICCMatrixRGB2XYZ`, the static tag tables and gray constants (both through c/shim_io1_info.c),
//! `cmsIsMatrixShaper`, `cmsIsCLUT`, `cmsIsIntentSupported`, and `cmsGetProfileInfo{,ASCII,UTF8}`.
//!
//! Profiles are raw byte images (header, directory, random tag blobs) opened on both sides. Every f64 result is
//! compared bit for bit.
use core::ffi::{c_char, c_void};
use lcms_core::context::Context;
use lcms_core::iccio::info::{self, InfoType};
use lcms_core::profile::Profile;
use lcms_core::sig::TagSig;
use lcms_core::types::{CieXyz, Mat3};
use lcms_diff::cmp::bits_eq;
use lcms_diff as _;
use proptest::prelude::*;
use std::ptr::null_mut;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn _cmsReadMediaWhitePoint(dest: *mut f64, h: H) -> i32;
    fn _cmsReadCHAD(dest: *mut f64, h: H) -> i32;
    fn cmsIsMatrixShaper(h: H) -> i32;
    fn cmsIsCLUT(h: H, intent: u32, used_as: u32) -> i32;
    fn cmsIsIntentSupported(h: H, intent: u32, used_as: u32) -> i32;
    fn cmsGetProfileInfo(h: H, info: u32, lang: *const c_char, country: *const c_char, buf: *mut i32, size: u32) -> u32;
    fn cmsGetProfileInfoASCII(h: H, info: u32, lang: *const c_char, country: *const c_char, buf: *mut c_char, size: u32) -> u32;
    fn cmsGetProfileInfoUTF8(h: H, info: u32, lang: *const c_char, country: *const c_char, buf: *mut c_char, size: u32) -> u32;
    // c/shim_io1_info.c
    fn ref_ReadICCMatrixRGB2XYZ(h: H, out9: *mut f64) -> i32;
    fn ref_io1_tables(out: *mut u32);
    fn ref_io1_consts(out: *mut f64);
}

/// Tag directory pool. Each slot of a generated profile is `None` (absent) or a random blob.
const POOL: [TagSig; 25] = [
    TagSig::A_TO_B0,
    TagSig::A_TO_B1,
    TagSig::A_TO_B2,
    TagSig::B_TO_A0,
    TagSig::B_TO_A1,
    TagSig::B_TO_A2,
    TagSig::D_TO_B0,
    TagSig::D_TO_B1,
    TagSig::D_TO_B2,
    TagSig::D_TO_B3,
    TagSig::B_TO_D0,
    TagSig::B_TO_D1,
    TagSig::B_TO_D2,
    TagSig::B_TO_D3,
    TagSig::GRAY_TRC,
    TagSig::RED_TRC,
    TagSig::GREEN_TRC,
    TagSig::BLUE_TRC,
    TagSig::RED_COLORANT,
    TagSig::GREEN_COLORANT,
    TagSig::BLUE_COLORANT,
    TagSig::MEDIA_WHITE_POINT,
    TagSig::CHROMATIC_ADAPTATION,
    TagSig::PROFILE_DESCRIPTION,
    TagSig::PROFILE_DESCRIPTION_ML,
];
const VERSIONS: [u32; 6] = [0x0210_0000, 0x0220_0000, 0x0340_0000, 0x0400_0000, 0x0420_0000, 0x0430_0000];
const CLASSES: [[u8; 4]; 7] = [*b"mntr", *b"scnr", *b"link", *b"prtr", *b"abst", *b"nmcl", *b"spac"];
const SPACES: [[u8; 4]; 6] = [*b"GRAY", *b"RGB ", *b"Lab ", *b"CMYK", *b"XYZ ", *b"MCH5"];
const PCSS: [[u8; 4]; 2] = [*b"XYZ ", *b"Lab "];
const LANGS: [[u8; 3]; 4] = [[b'e', b'n', 0], [b'f', b'r', 0], [b'd', b'e', 0], [b'x', b'x', 0]];
const COUNTRIES: [[u8; 3]; 4] = [[b'U', b'S', 0], [b'G', b'B', 0], [0, 0, 0], [b'F', b'R', 0]];

#[derive(Clone, Debug)]
struct Spec {
    version: u32,
    class: [u8; 4],
    cs: [u8; 4],
    pcs: [u8; 4],
    intent: u32,
    /// one per POOL slot
    tags: Vec<Option<Vec<u8>>>,
    /// copyright tag (optional)
    copyright: Option<Vec<u8>>,
    /// device manufacturer tag (optional)
    mfg: Option<Vec<u8>>,
}

impl Spec {
    fn set(&mut self, sig: TagSig, blob: Option<Vec<u8>>) {
        let i = POOL.iter().position(|s| *s == sig).expect("sig in pool");
        self.tags[i] = blob;
    }

    /// Header, directory and blobs at 4-byte aligned offsets, as the io0 tests build them.
    fn image(&self) -> Vec<u8> {
        let mut tags: Vec<(u32, Vec<u8>)> = Vec::new();
        for (sig, b) in POOL.iter().zip(&self.tags) {
            if let Some(b) = b {
                tags.push((sig.0, b.clone()));
            }
        }
        if let Some(b) = &self.copyright {
            tags.push((TagSig::COPYRIGHT.0, b.clone()));
        }
        if let Some(b) = &self.mfg {
            tags.push((TagSig::DEVICE_MFG_DESC.0, b.clone()));
        }
        let dir_end = 132 + 12 * tags.len();
        let mut b = vec![0u8; dir_end];
        b[4..8].copy_from_slice(b"lcms");
        b[8..12].copy_from_slice(&self.version.to_be_bytes());
        b[12..16].copy_from_slice(&self.class);
        b[16..20].copy_from_slice(&self.cs);
        b[20..24].copy_from_slice(&self.pcs);
        b[36..40].copy_from_slice(b"acsp");
        b[64..68].copy_from_slice(&self.intent.to_be_bytes());
        b[128..132].copy_from_slice(&(tags.len() as u32).to_be_bytes());
        for (i, (sig, blob)) in tags.iter().enumerate() {
            while b.len() % 4 != 0 {
                b.push(0);
            }
            let off = b.len() as u32;
            b.extend_from_slice(blob);
            let at = 132 + 12 * i;
            b[at..at + 4].copy_from_slice(&sig.to_be_bytes());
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
}

/// A profile opened on both sides. Closes the C handle on drop.
struct Both {
    c: H,
    r: Profile,
}

impl Drop for Both {
    fn drop(&mut self) {
        unsafe { cmsCloseProfile(self.c) };
    }
}

fn open_both(bytes: &[u8]) -> Option<Both> {
    let c = unsafe { cmsOpenProfileFromMemTHR(null_mut(), bytes.as_ptr(), bytes.len() as u32) };
    let r = Profile::open_mem(&Context::new(), bytes);
    assert_eq!(c.is_null(), r.is_err(), "open agreement");
    match r {
        Ok(p) if !c.is_null() => Some(Both { c, r: p }),
        _ => {
            if !c.is_null() {
                unsafe { cmsCloseProfile(c) };
            }
            None
        }
    }
}

fn flat(m: &Mat3) -> [f64; 9] {
    let mut out = [0.0; 9];
    for i in 0..3 {
        for j in 0..3 {
            out[3 * i + j] = m.0[i].0[j];
        }
    }
    out
}

fn xyz_vec(x: &CieXyz) -> [f64; 3] {
    [x.X, x.Y, x.Z]
}

// ---------------------------------------------------------------------------------------------------------------
// Strategies

fn xyz_num() -> impl Strategy<Value = i32> {
    prop_oneof![Just(0i32), any::<i32>(), 50_000i32..70_000i32]
}

fn xyz_blob(v: [i32; 3]) -> Vec<u8> {
    let mut b = b"XYZ \0\0\0\0".to_vec();
    for x in v {
        b.extend_from_slice(&x.to_be_bytes());
    }
    b
}

fn xyz_strat() -> impl Strategy<Value = Vec<u8>> {
    [xyz_num(), xyz_num(), xyz_num()].prop_map(xyz_blob)
}

fn sf32_blob(v: &[i32]) -> Vec<u8> {
    let mut b = b"sf32\0\0\0\0".to_vec();
    for x in v {
        b.extend_from_slice(&x.to_be_bytes());
    }
    b
}

fn ascii_strat() -> impl Strategy<Value = String> {
    "[ -~]{0,10}"
}

fn mlu_entries() -> impl Strategy<Value = Vec<(usize, usize, String)>> {
    prop::collection::vec((0..LANGS.len(), 0..COUNTRIES.len(), "[ -~\u{e9}\u{20ac}]{0,8}"), 0..4)
}

/// `mluc` blob. Offsets are relative to the start of the tag, as in C.
fn mluc(entries: &[(usize, usize, String)]) -> Vec<u8> {
    let n = entries.len();
    let mut out = b"mluc\0\0\0\0".to_vec();
    out.extend_from_slice(&(n as u32).to_be_bytes());
    out.extend_from_slice(&12u32.to_be_bytes());
    let mut recs = Vec::new();
    let mut pool = Vec::new();
    let mut off = (16 + 12 * n) as u32;
    for (l, c, s) in entries {
        let units: Vec<u8> = s.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        recs.extend_from_slice(&[LANGS[*l][0], LANGS[*l][1], COUNTRIES[*c][0], COUNTRIES[*c][1]]);
        recs.extend_from_slice(&(units.len() as u32).to_be_bytes());
        recs.extend_from_slice(&off.to_be_bytes());
        off += units.len() as u32;
        pool.extend_from_slice(&units);
    }
    out.extend_from_slice(&recs);
    out.extend_from_slice(&pool);
    out
}

/// `desc` (textDescription) blob with an empty Unicode and ScriptCode part.
fn desc_blob(s: &str) -> Vec<u8> {
    let mut b = b"desc\0\0\0\0".to_vec();
    b.extend_from_slice(&((s.len() + 1) as u32).to_be_bytes());
    b.extend_from_slice(s.as_bytes());
    b.push(0);
    b.extend_from_slice(&[0u8; 8 + 2 + 1 + 67]);
    b
}

fn text_blob(s: &str) -> Vec<u8> {
    let mut b = b"text\0\0\0\0".to_vec();
    b.extend_from_slice(s.as_bytes());
    b.push(0);
    b
}

/// A random tag payload: mostly valid types, sometimes a wrong or unknown type.
fn blob_strat() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![
        3 => xyz_strat(),
        1 => prop::collection::vec(any::<i32>(), 9).prop_map(|v| sf32_blob(&v)),
        3 => mlu_entries().prop_map(|e| mluc(&e)),
        2 => ascii_strat().prop_map(|s| desc_blob(&s)),
        2 => ascii_strat().prop_map(|s| text_blob(&s)),
        1 => Just(b"curv\0\0\0\0\0\0\0\0".to_vec()),
        1 => Just(b"XXXX\0\0\0\0\0\0\0\0".to_vec()),
    ]
}

fn spec_strat() -> impl Strategy<Value = Spec> {
    (
        prop::sample::select(VERSIONS.to_vec()),
        prop::sample::select(CLASSES.to_vec()),
        prop::sample::select(SPACES.to_vec()),
        prop::sample::select(PCSS.to_vec()),
        prop_oneof![0u32..=5, Just(0xFFFF_FFFFu32), any::<u32>()],
        prop::collection::vec(prop::option::weighted(0.6, blob_strat()), POOL.len()),
        prop::option::weighted(0.5, blob_strat()),
        prop::option::weighted(0.5, blob_strat()),
    )
        .prop_map(|(version, class, cs, pcs, intent, tags, copyright, mfg)| Spec {
            version,
            class,
            cs,
            pcs,
            intent,
            tags,
            copyright,
            mfg,
        })
}

/// Profiles whose white point tag (and optionally CHAD) is a real matrix.
fn wp_spec_strat() -> impl Strategy<Value = Spec> {
    (
        spec_strat(),
        prop::option::weighted(0.8, xyz_strat()),
        prop::option::weighted(0.5, prop::collection::vec(any::<i32>(), 9)),
    )
        .prop_map(|(mut s, wp, chad)| {
            s.set(TagSig::MEDIA_WHITE_POINT, wp);
            s.set(TagSig::CHROMATIC_ADAPTATION, chad.map(|v| sf32_blob(&v)));
            s
        })
}

/// Profiles with colorant tags that are usually real XYZ values.
fn colorant_spec_strat() -> impl Strategy<Value = Spec> {
    (spec_strat(), xyz_strat(), xyz_strat(), xyz_strat(), prop::array::uniform3(prop::bool::weighted(0.8))).prop_map(
        |(mut s, r, g, b, present)| {
            let slots = [(TagSig::RED_COLORANT, r), (TagSig::GREEN_COLORANT, g), (TagSig::BLUE_COLORANT, b)];
            for (k, (sig, blob)) in slots.into_iter().enumerate() {
                s.set(sig, if present[k] { Some(blob) } else { None });
            }
            s
        },
    )
}

// ---------------------------------------------------------------------------------------------------------------
// Deterministic checks

/// Guard against vacuous property tests: a plain profile must open on both sides.
#[test]
fn generated_profiles_open_on_both_sides() {
    let spec = Spec {
        version: 0x0420_0000,
        class: *b"mntr",
        cs: *b"RGB ",
        pcs: *b"XYZ ",
        intent: 0,
        tags: POOL.iter().map(|_| None).collect(),
        copyright: Some(text_blob("(c)")),
        mfg: None,
    };
    let b = open_both(&spec.image()).expect("opens");
    assert!(unsafe { cmsIsMatrixShaper(b.c) } == 0);
    assert!(info::get_profile_info_utf8(&b.r, InfoType::Copyright, &LANGS[3], &COUNTRIES[2], None) == 4);
}

#[test]
fn tables_and_constants_match_c() {
    let mut t = [0u32; 16];
    unsafe { ref_io1_tables(t.as_mut_ptr()) };
    let mine: Vec<u32> = [info::DEVICE2PCS16, info::DEVICE2PCS_FLOAT, info::PCS2DEVICE16, info::PCS2DEVICE_FLOAT]
        .iter()
        .flat_map(|a| a.iter().map(|s| s.0))
        .collect();
    assert_eq!(mine, t.to_vec());

    let mut k = [0f64; 14];
    unsafe { ref_io1_consts(k.as_mut_ptr()) };
    let mut mine = vec![info::INP_ADJ, info::OUTP_ADJ];
    mine.extend_from_slice(&info::GRAY_INPUT_MATRIX);
    mine.extend_from_slice(&info::ONE_TO_THREE_INPUT_MATRIX);
    mine.extend_from_slice(&info::PICK_Y_MATRIX);
    mine.extend_from_slice(&info::PICK_LSTAR_MATRIX);
    bits_eq(&mine, &k).unwrap();
}

// ---------------------------------------------------------------------------------------------------------------
// Property checks

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    /// C: `ReadICCMatrixRGB2XYZ` (static, via shim). Colorants are the columns.
    #[test]
    fn icc_matrix_rgb2xyz_matches_c(spec in colorant_spec_strat()) {
        let bytes = spec.image();
        if let Some(b) = open_both(&bytes) {
            let mut out = [0f64; 9];
            let ok = unsafe { ref_ReadICCMatrixRGB2XYZ(b.c, out.as_mut_ptr()) };
            let r = info::read_icc_matrix_rgb2xyz(&b.r);
            prop_assert_eq!(ok != 0, r.is_some());
            if let Some(m) = r {
                bits_eq(&flat(&m), &out).map_err(TestCaseError::fail)?;
            }
        }
    }

    /// C: `_cmsReadMediaWhitePoint`. Always TRUE.
    #[test]
    fn media_white_point_matches_c(spec in wp_spec_strat()) {
        let bytes = spec.image();
        if let Some(b) = open_both(&bytes) {
            let mut out = [0f64; 3];
            let ok = unsafe { _cmsReadMediaWhitePoint(out.as_mut_ptr(), b.c) };
            prop_assert_eq!(ok, 1);
            let r = info::read_media_white_point(&b.r);
            bits_eq(&xyz_vec(&r), &out).map_err(TestCaseError::fail)?;
        }
    }

    /// C: `_cmsReadCHAD`. FALSE only when the Bradford adaptation fails. Matrices are compared bit for bit.
    #[test]
    fn chad_matches_c(spec in wp_spec_strat()) {
        let bytes = spec.image();
        if let Some(b) = open_both(&bytes) {
            let mut out = [0f64; 9];
            let ok = unsafe { _cmsReadCHAD(out.as_mut_ptr(), b.c) };
            let r = info::read_chad(&b.r);
            prop_assert_eq!(ok != 0, r.is_some());
            if let Some(m) = r {
                bits_eq(&flat(&m), &out).map_err(TestCaseError::fail)?;
            }
        }
    }

    /// C: `cmsIsMatrixShaper`, `cmsIsCLUT` (every direction, including unknown ones, and the devicelink header
    /// intent), `cmsIsIntentSupported`.
    #[test]
    fn capability_queries_match_c(
        spec in spec_strat(),
        intent in prop_oneof![0u32..=6, Just(0xFFFF_FFFFu32), any::<u32>()],
        used_as in prop_oneof![0u32..=3, any::<u32>()],
    ) {
        let bytes = spec.image();
        if let Some(b) = open_both(&bytes) {
            let c_shaper = unsafe { cmsIsMatrixShaper(b.c) };
            prop_assert_eq!(info::is_matrix_shaper(&b.r), c_shaper != 0);

            let c_clut = unsafe { cmsIsCLUT(b.c, intent, used_as) };
            match info::is_clut(&b.r, intent, used_as) {
                Ok(v) => prop_assert_eq!(c_clut, v as i32),
                // C logs the unknown direction and returns FALSE
                Err(_) => prop_assert_eq!(c_clut, 0),
            }

            let c_supported = unsafe { cmsIsIntentSupported(b.c, intent, used_as) };
            prop_assert_eq!(info::is_intent_supported(&b.r, intent, used_as), c_supported != 0);
        }
    }

    /// C: `cmsGetProfileInfo`, `cmsGetProfileInfoASCII`, `cmsGetProfileInfoUTF8`. Return values and every byte of the
    /// buffer, for NULL size queries and buffers of several sizes. The buffers are pre-filled with a sentinel.
    #[test]
    fn profile_info_matches_c(spec in spec_strat(), lang in 0..LANGS.len(), country in 0..COUNTRIES.len()) {
        let mut spec = spec;
        // Also run every profile with a real `dscm` description, which takes precedence over `desc`.
        let bytes = spec.image();
        spec.set(TagSig::PROFILE_DESCRIPTION_ML, Some(mluc(&[(lang, country, "Hello".to_string())])));
        let bytes2 = spec.image();
        for bytes in [bytes, bytes2] {
            let Some(b) = open_both(&bytes) else { continue };
            let lp = LANGS[lang].as_ptr().cast::<c_char>();
            let cp = COUNTRIES[country].as_ptr().cast::<c_char>();
            let langs = &LANGS[lang][..];
            let countries = &COUNTRIES[country][..];
            for kind in 0..4u32 {
                let it = [InfoType::Description, InfoType::Manufacturer, InfoType::Model, InfoType::Copyright][kind as usize];

                // size queries
                let c_asc = unsafe { cmsGetProfileInfoASCII(b.c, kind, lp, cp, null_mut(), 0) };
                prop_assert_eq!(c_asc, info::get_profile_info_ascii(&b.r, it, langs, countries, None));
                let c_utf = unsafe { cmsGetProfileInfoUTF8(b.c, kind, lp, cp, null_mut(), 0) };
                prop_assert_eq!(c_utf, info::get_profile_info_utf8(&b.r, it, langs, countries, None));
                let c_wide = unsafe { cmsGetProfileInfo(b.c, kind, lp, cp, null_mut(), 0) };
                prop_assert_eq!(c_wide, info::get_profile_info(&b.r, it, langs, countries, None));

                for size in [0usize, 1, 2, 3, 4, 5, 6, 7, 8, 12, 16, 24, 40] {
                    let mut cb = vec![0xAAu8; size];
                    let cn = unsafe { cmsGetProfileInfoASCII(b.c, kind, lp, cp, cb.as_mut_ptr().cast(), size as u32) };
                    let mut rb = vec![0xAAu8; size];
                    let rn = info::get_profile_info_ascii(&b.r, it, langs, countries, Some(&mut rb[..]));
                    prop_assert_eq!(cn, rn, "ascii size {}", size);
                    bits_eq(&rb, &cb).map_err(TestCaseError::fail)?;

                    let mut cb = vec![0xAAu8; size];
                    let cn = unsafe { cmsGetProfileInfoUTF8(b.c, kind, lp, cp, cb.as_mut_ptr().cast(), size as u32) };
                    let mut rb = vec![0xAAu8; size];
                    let rn = info::get_profile_info_utf8(&b.r, it, langs, countries, Some(&mut rb[..]));
                    prop_assert_eq!(cn, rn, "utf8 size {}", size);
                    bits_eq(&rb, &cb).map_err(TestCaseError::fail)?;

                    // wide: BufferSize is `4 * elements` bytes
                    let mut cw = vec![0x5555_5555i32; size];
                    let cn = unsafe { cmsGetProfileInfo(b.c, kind, lp, cp, cw.as_mut_ptr(), (size * 4) as u32) };
                    let mut rw = vec![0x5555_5555i32; size];
                    let rn = info::get_profile_info(&b.r, it, langs, countries, Some(&mut rw[..]));
                    prop_assert_eq!(cn, rn, "wide size {}", size);
                    bits_eq(&rw, &cw).map_err(TestCaseError::fail)?;
                }
            }
        }
    }
}
