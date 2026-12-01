//! Differential tests for unit utils-common-core (`lcms_std::cli::common`) against `utils/common/vprf.c` and the static
//! `ComponentNames` / `SetRange` of `utils/transicc/transicc.c`, both compiled through `c/shim_utils_common.c`.
//!
//! The C tools print through capture buffers, and `exit` is caught by a longjmp, so a fatal error comes back as a
//! status. The C globals (capture buffers, `Verbose`, `InputRange`/`OutputRange`) are shared, so every test takes
//! `C_LOCK`.
//!
//! Profiles that both sides print are built on the Rust side, saved with the fixed clock, and reopened on the C side
//! from the same bytes. That way the test does not depend on which side created the tags.
use core::ffi::{c_char, c_void};
use lcms_core::context::Context;
use lcms_core::format::{
    PT_LabV2, PT_Yxy, PT_ANY, PT_CMYK, PT_GRAY, PT_HLS, PT_HSV, PT_MCH1, PT_MCH13, PT_MCH3, PT_XYZ, PT_YUVK,
};
use lcms_core::iccio::info::InfoType;
use lcms_core::io::codec::unix_to_datetime;
use lcms_core::io::FixedClock;
use lcms_core::named::NamedColorList;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, TagSig};
use lcms_core::tagtypes::TagValue;
use lcms_core::virt::rgb::create_srgb_profile_with_clock;
use lcms_core::virt::simple::{create_lab4_profile_with_clock, create_xyz_profile_with_clock};
use lcms_core::wtpnt::white_point_from_temp;
use lcms_diff as _;
use lcms_diff::cmp::bytes_eq;
use lcms_diff::FIXED_TIME_DEFAULT;
use lcms_std::cli::common::{
    chan_count_from_pixel_type, component_names, pixel_type_from_chan_count, print_colorant_table,
    print_info, print_profile_information, stock_profile, write_builtins, write_rendering_intents, Ranges,
};
use proptest::prelude::*;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;

    // c/shim_utils_common.c
    fn ref_captured_out(dst: *mut c_char, cap: usize) -> usize;
    fn ref_captured_err(dst: *mut c_char, cap: usize) -> usize;
    fn ref_PixelTypeFromChanCount(n: i32, result: *mut i32) -> i32;
    fn ref_ChanCountFromPixelType(pt: i32, result: *mut i32) -> i32;
    fn ref_stock_save(name: *const c_char, out: *mut u8, cap: u32, len: *mut u32) -> i32;
    fn ref_PrintProfileInformation(h: H, verbose: i32);
    fn ref_PrintBuiltins();
    fn ref_PrintRenderingIntents();
    fn ref_PrintInfo(h: H, info: u32);
    fn ref_PrintColorantTable(h: H, sig: u32, title: *const c_char);
    fn ref_ComponentNames(space: u32, is_input: i32, range: *mut f64, out: *mut c_char, cap: usize) -> i32;
    fn ref_SetRange(range: f64, is_input: i32, in_out: *mut f64, out_out: *mut f64);
}

static C_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const CAP: usize = 1 << 16;

/// The stdout and stderr text the last C call wrote.
fn captured() -> (Vec<u8>, Vec<u8>) {
    let mut out = vec![0u8; CAP];
    let mut err = vec![0u8; CAP];
    let n = unsafe { ref_captured_out(out.as_mut_ptr() as *mut c_char, CAP) };
    let m = unsafe { ref_captured_err(err.as_mut_ptr() as *mut c_char, CAP) };
    out.truncate(n.min(CAP - 1));
    err.truncate(m.min(CAP - 1));
    (out, err)
}

fn fixed_clock() -> FixedClock {
    FixedClock(unix_to_datetime(FIXED_TIME_DEFAULT).expect("in range"))
}

/// Opens a profile from bytes on the C side. Null when C cannot open it.
fn c_open(bytes: &[u8]) -> H {
    unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), bytes.as_ptr(), bytes.len() as u32) }
}

/// Runs a Rust writer and returns the bytes it wrote.
fn rust_text(f: impl FnOnce(&mut Vec<u8>) -> std::io::Result<()>) -> Vec<u8> {
    let mut buf = Vec::new();
    f(&mut buf).expect("write to Vec cannot fail");
    buf
}

/// Every built-in profile of the tools, saved with the fixed clock. Some have extra colorant tables.
fn profile_images() -> Vec<(&'static str, Vec<u8>)> {
    let ctx = Context::default();
    let clock = fixed_clock();
    let save = |p: &Profile| p.save_to_vec(&clock).expect("save");

    let srgb = create_srgb_profile_with_clock(&ctx, &clock).unwrap();
    let wp = white_point_from_temp(6504.0).unwrap();
    let lab4 = create_lab4_profile_with_clock(&ctx, &clock, Some(&wp)).unwrap();
    let xyz = create_xyz_profile_with_clock(&ctx, &clock).unwrap();
    let placeholder = Profile::placeholder_with_clock(&ctx, &clock);

    let mut named = create_srgb_profile_with_clock(&ctx, &clock).unwrap();
    let colorants = |names: &[(&[u8], [u16; 3])]| {
        let mut l = NamedColorList::alloc(0, 3, b"", b"").unwrap();
        for (name, pcs) in names {
            assert!(l.append(Some(name), Some(pcs), Some(&[pcs[0], pcs[1], pcs[2]])));
        }
        l
    };
    named
        .write_tag(
            TagSig::COLORANT_TABLE,
            Some(TagValue::NamedColors(colorants(&[(b"Cyan", [1, 2, 3]), (b"Magenta", [4, 5, 6])]))),
        )
        .unwrap();
    named
        .write_tag(
            TagSig::COLORANT_TABLE_OUT,
            Some(TagValue::NamedColors(colorants(&[(b"Ink-A", [7, 8, 9])]))),
        )
        .unwrap();

    // A colorant table whose bytes are not a named color list. C cmsReadTag fails, so the tool prints (Unavailable).
    let mut garbage = create_srgb_profile_with_clock(&ctx, &clock).unwrap();
    garbage.write_raw_tag(TagSig::COLORANT_TABLE, b"junk\0\0\0\0\0\0\0\0").unwrap();

    vec![
        ("srgb", save(&srgb)),
        ("lab4", save(&lab4)),
        ("xyz", save(&xyz)),
        ("placeholder", save(&placeholder)),
        ("named_colorants", save(&named)),
        ("garbage_colorant", save(&garbage)),
    ]
}

// ------------------------------------------------------------------------------------------------------------------
// Pixel types

#[test]
fn pixel_type_from_chan_count_matches_c() {
    let _g = lock();
    for n in -2..=20 {
        let mut r: i32 = 0;
        let fatal = unsafe { ref_PixelTypeFromChanCount(n, &mut r) };
        let (_, err) = captured();
        match pixel_type_from_chan_count(n) {
            Ok(pt) => {
                assert_eq!(fatal, 0, "n={n}");
                assert_eq!(r as u32, pt, "n={n}");
            }
            Err(e) => {
                assert_eq!(fatal, 1, "n={n}");
                // C prints "[<prog> fatal error]: msg" with an empty program name.
                assert_eq!(err, format!("[ fatal error]: {}\n", e.message).into_bytes(), "n={n}");
            }
        }
    }
}

#[test]
fn chan_count_from_pixel_type_matches_c() {
    let _g = lock();
    // Every PT_* value and its neighbours, plus negative and out-of-range values.
    for pt in -2..=40i32 {
        let mut r: i32 = 0;
        let fatal = unsafe { ref_ChanCountFromPixelType(pt, &mut r) };
        let (_, err) = captured();
        match chan_count_from_pixel_type(pt) {
            Ok(n) => {
                assert_eq!(fatal, 0, "pt={pt}");
                assert_eq!(r as u32, n, "pt={pt}");
            }
            Err(e) => {
                assert_eq!(fatal, 1, "pt={pt}");
                assert_eq!(err, format!("[ fatal error]: {}\n", e.message).into_bytes(), "pt={pt}");
            }
        }
    }
}

#[test]
fn chan_count_replicates_mch13_quirk() {
    // C vprf.c: `case PT_MCH13: return 12;`. The quirk is kept on purpose (see the doc comment).
    assert_eq!(chan_count_from_pixel_type(PT_MCH13 as i32), Ok(12));
    assert_eq!(pixel_type_from_chan_count(3), Ok(PT_MCH3));
    assert_eq!(pixel_type_from_chan_count(4), Ok(PT_CMYK));
    assert_eq!(pixel_type_from_chan_count(1), Ok(PT_GRAY));
    // The pixel types that C's switch leaves out.
    for pt in [PT_XYZ, PT_YUVK, PT_HSV, PT_HLS, PT_Yxy, PT_LabV2, PT_MCH1, PT_ANY] {
        assert!(chan_count_from_pixel_type(pt as i32).is_err(), "pt={pt}");
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Stock profiles

/// Built-in names with case variants, a trailing space, an empty name, unknown names, and names that are files.
const STOCK_NAMES: &[&str] = &[
    "*Lab2", "*lab2", "*Lab4", "*LAB4", "*Lab", "*LAB", "*LabD65", "*labd65", "*XYZ", "*xyz", "*Gray22",
    "*GRAY30", "*gray22", "*gray30", "*srgb", "*SRGB", "*null", "*NULL", "*oklab", "*OkLab", "*Lin2222",
    "*lin2222", "*foo", "*Lab2 ", "*Lab5", "", "sRGB",
];

#[test]
fn stock_profiles_match_c() {
    let _g = lock();
    let ctx = Context::default();
    let clock = fixed_clock();

    // The NULL name is sRGB on both sides.
    let mut c_buf = vec![0u8; 1 << 20];
    let mut len = 0u32;
    let st = unsafe { ref_stock_save(core::ptr::null(), c_buf.as_mut_ptr(), c_buf.len() as u32, &mut len) };
    assert_eq!(st, 1, "C sRGB for NULL");
    let rust = stock_profile(&ctx, &clock, None).expect("sRGB").unwrap().save_to_vec(&clock).unwrap();
    bytes_eq(&rust, &c_buf[..len as usize]).unwrap_or_else(|e| panic!("NULL name: {e}"));

    for name in STOCK_NAMES {
        let cname = CString::new(*name).unwrap();
        let mut len = 0u32;
        let st = unsafe { ref_stock_save(cname.as_ptr(), c_buf.as_mut_ptr(), c_buf.len() as u32, &mut len) };
        let _ = captured();
        match stock_profile(&ctx, &clock, Some(name.as_bytes())) {
            None => assert_eq!(st, 0, "name {name:?}: C opened a profile for a non-built-in name"),
            Some(Err(e)) => panic!("name {name:?}: Rust failed: {e:?}"),
            Some(Ok(p)) => match p.save_to_vec(&clock) {
                Ok(bytes) => {
                    assert_eq!(st, 1, "name {name:?}: C save status");
                    bytes_eq(&bytes, &c_buf[..len as usize]).unwrap_or_else(|e| panic!("name {name:?}: {e}"));
                }
                Err(e) => {
                    assert_eq!(st, 2, "name {name:?}: Rust save failed ({e:?}) but C status is {st}");
                }
            },
        }
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Help texts

#[test]
fn print_builtins_matches_c() {
    let _g = lock();
    unsafe { ref_PrintBuiltins() };
    let (out, err) = captured();
    assert!(out.is_empty());
    assert_eq!(rust_text(|w| write_builtins(w)), err);
}

#[test]
fn print_rendering_intents_matches_c() {
    let _g = lock();
    unsafe { ref_PrintRenderingIntents() };
    let (out, err) = captured();
    assert!(out.is_empty());
    let ctx = Context::default();
    assert_eq!(rust_text(|w| write_rendering_intents(&ctx, w)), err);
}

// ------------------------------------------------------------------------------------------------------------------
// Profile information

#[test]
fn print_info_matches_c() {
    let _g = lock();
    for (name, bytes) in profile_images() {
        let h = c_open(&bytes);
        assert!(!h.is_null(), "{name}");
        let ctx = Context::default();
        let p = Profile::open_mem(&ctx, &bytes).unwrap();
        for info in [InfoType::Description, InfoType::Manufacturer, InfoType::Model, InfoType::Copyright] {
            unsafe { ref_PrintInfo(h, info as u32) };
            let (c_out, c_err) = captured();
            assert!(c_err.is_empty(), "{name}");
            let rust = rust_text(|w| print_info(&p, info, w));
            bytes_eq(&rust, &c_out).unwrap_or_else(|e| panic!("{name} {info:?}: {e}"));
        }
        unsafe { cmsCloseProfile(h) };
    }
}

#[test]
fn print_profile_information_matches_c() {
    let _g = lock();
    let ctx = Context::default();
    for (name, bytes) in profile_images() {
        let h = c_open(&bytes);
        let p = Profile::open_mem(&ctx, &bytes).unwrap();
        for verbose in -1..=4 {
            unsafe { ref_PrintProfileInformation(h, verbose) };
            let (c_out, c_err) = captured();
            let mut out = Vec::new();
            let mut err = Vec::new();
            print_profile_information(Some(&p), verbose, &mut out, &mut err).unwrap();
            bytes_eq(&out, &c_out).unwrap_or_else(|e| panic!("{name} verbose={verbose} stdout: {e}"));
            bytes_eq(&err, &c_err).unwrap_or_else(|e| panic!("{name} verbose={verbose} stderr: {e}"));
            if name == "named_colorants" && verbose == 3 {
                let text = String::from_utf8_lossy(&out);
                assert!(text.contains("Input colorant table:\n\tCyan\n\tMagenta\n\n"), "{text}");
                assert!(text.contains("Input colorant out table:\n\tInk-A\n\n"), "{text}");
            }
        }
        unsafe { cmsCloseProfile(h) };
    }
}

#[test]
fn print_profile_information_null_profile_matches_c() {
    let _g = lock();
    for verbose in [0, 3] {
        unsafe { ref_PrintProfileInformation(core::ptr::null_mut(), verbose) };
        let (c_out, c_err) = captured();
        let mut out = Vec::new();
        let mut err = Vec::new();
        print_profile_information(None, verbose, &mut out, &mut err).unwrap();
        assert_eq!(out, c_out);
        assert_eq!(err, c_err);
        assert_eq!(err, b"*Wrong or corrupted profile*\n");
    }
}

#[test]
fn print_colorant_table_matches_c() {
    let _g = lock();
    let ctx = Context::default();
    for (name, bytes) in profile_images() {
        let h = c_open(&bytes);
        let p = Profile::open_mem(&ctx, &bytes).unwrap();
        for (sig, title) in [
            (TagSig::COLORANT_TABLE, "Input colorant table"),
            (TagSig::COLORANT_TABLE_OUT, "Input colorant out table"),
        ] {
            let ct = CString::new(title).unwrap();
            unsafe { ref_PrintColorantTable(h, sig.0, ct.as_ptr()) };
            let (c_out, _) = captured();
            let rust = rust_text(|w| print_colorant_table(&p, sig, title, w));
            bytes_eq(&rust, &c_out).unwrap_or_else(|e| panic!("{name} {title}: {e}"));
            // The fixtures must exercise each branch, not just agree on empty output.
            let text = String::from_utf8_lossy(&rust);
            match (name, sig) {
                ("named_colorants", TagSig::COLORANT_TABLE) => {
                    assert!(text.contains("\tCyan\n\tMagenta\n\n"), "{text}")
                }
                ("named_colorants", _) => assert!(text.contains("\tInk-A\n"), "{text}"),
                ("garbage_colorant", TagSig::COLORANT_TABLE) => {
                    assert!(text.ends_with("(Unavailable)\n"), "{text}")
                }
                ("srgb", _) => assert!(text.is_empty(), "{text}"),
                _ => {}
            }
        }
        unsafe { cmsCloseProfile(h) };
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Channel names and ranges

/// Calls the C ComponentNames, returning (names with '\n' after each, range, count).
fn c_component_names(space: u32, is_input: bool) -> (Vec<u8>, f64, i32) {
    let mut out = vec![0u8; 4096];
    let mut range = 0.0f64;
    let n = unsafe {
        ref_ComponentNames(space, is_input as i32, &mut range, out.as_mut_ptr() as *mut c_char, out.len())
    };
    let end = out.iter().position(|&b| b == 0).unwrap_or(out.len());
    out.truncate(end);
    (out, range, n)
}

fn check_component_names(space: u32, is_input: bool) {
    let (c_text, c_range, c_n) = c_component_names(space, is_input);
    let mut ranges = Ranges::default();
    let names = component_names(ColorSpaceSig(space), is_input, &mut ranges);
    let rust_text: String = names.iter().map(|n| format!("{n}\n")).collect();
    assert_eq!(c_n, names.len() as i32, "space {space:#x} count");
    assert_eq!(c_text, rust_text.as_bytes(), "space {space:#x} names");
    let rust_range = if is_input { ranges.input } else { ranges.output };
    assert_eq!(c_range.to_bits(), rust_range.to_bits(), "space {space:#x} range");
}

#[test]
fn component_names_known_spaces_match_c() {
    let _g = lock();
    let spaces = [
        ColorSpaceSig::XYZ,
        ColorSpaceSig::LAB,
        ColorSpaceSig::LUV,
        ColorSpaceSig::YCBCR,
        ColorSpaceSig::YXY,
        ColorSpaceSig::RGB,
        ColorSpaceSig::GRAY,
        ColorSpaceSig::HSV,
        ColorSpaceSig::HLS,
        ColorSpaceSig::CMYK,
        ColorSpaceSig::CMY,
        ColorSpaceSig::MCH1,
        ColorSpaceSig::MCH2,
        ColorSpaceSig::MCH3,
        ColorSpaceSig::MCH4,
        ColorSpaceSig::MCH5,
        ColorSpaceSig::MCH6,
        ColorSpaceSig::MCH7,
        ColorSpaceSig::MCH8,
        ColorSpaceSig::MCH9,
        ColorSpaceSig::MCHA,
        ColorSpaceSig::MCHB,
        ColorSpaceSig::MCHC,
        ColorSpaceSig::MCHD,
        ColorSpaceSig::MCHE,
        ColorSpaceSig::MCHF,
        ColorSpaceSig::NAMED,
        ColorSpaceSig::COLOR_1,
        ColorSpaceSig::COLOR_2,
        ColorSpaceSig::COLOR_3,
        ColorSpaceSig::COLOR_4,
        ColorSpaceSig::COLOR_5,
        ColorSpaceSig::COLOR_15,
        ColorSpaceSig::LUV_K,
        ColorSpaceSig(0),
        ColorSpaceSig(0xFFFF_FFFF),
    ];
    for s in spaces {
        for is_input in [true, false] {
            check_component_names(s.0, is_input);
        }
    }
}

#[test]
fn set_range_matches_c() {
    let _g = lock();
    for (range, is_input) in [(100.0f64, true), (255.0, false), (1.0, true), (0.5, false)] {
        let mut in_v = 0.0f64;
        let mut out_v = 0.0f64;
        unsafe { ref_SetRange(range, is_input as i32, &mut in_v, &mut out_v) };
        // C keeps the other global from earlier calls, so only the field that SetRange writes is compared.
        let mut ranges = Ranges::default();
        ranges.set(range, is_input);
        if is_input {
            assert_eq!(ranges.input.to_bits(), in_v.to_bits());
        } else {
            assert_eq!(ranges.output.to_bits(), out_v.to_bits());
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    /// Random signatures take the default branch, which uses `cmsChannelsOfColorSpace`.
    #[test]
    fn component_names_random_spaces_match_c(space in any::<u32>(), is_input in any::<bool>()) {
        let _g = lock();
        check_component_names(space, is_input);
    }

    #[test]
    fn chan_count_from_pixel_type_random_match_c(pt in -1000i32..1000) {
        let _g = lock();
        let mut r: i32 = 0;
        let fatal = unsafe { ref_ChanCountFromPixelType(pt, &mut r) };
        let _ = captured();
        match chan_count_from_pixel_type(pt) {
            Ok(n) => {
                prop_assert_eq!(fatal, 0);
                prop_assert_eq!(r as u32, n);
            }
            Err(_) => prop_assert_eq!(fatal, 1),
        }
    }
}
