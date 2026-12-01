//! Differential tests for the IT8 and PostScript checks of `testbed/testcms2.c` (unit `test-it8-postscript`):
//! `CheckCGATS`, `CheckCGATS2`, `CheckCGATS_Overflow`, `CheckBadCGATS`, `GenerateCSA`, `GenerateCRD`,
//! `CheckPostScript`. The C drivers are static in testcms2.c, so the same call sequences run directly against
//! the public C API (`cmsIT8*`, `cmsGetPostScript*`) and the outputs are compared byte for byte.
#![allow(dead_code)]
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, Once};

#[path = "../../lcms-core/tests/common/mod.rs"]
mod common;

use common::profiles::*;
use common::*;
use lcms_core::cgats::types::It8;
use lcms_core::context::Context;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::ps2::{get_postscript_crd, get_postscript_csa};
use lcms_core::types::DateTime;
use lcms_core::virt::simple::create_lab4_profile;
use lcms_diff::set_fixed_time;

type H = *mut c_void;

extern "C" {
    fn cmsIT8Alloc(ctx: H) -> H;
    fn cmsIT8Free(h: H);
    fn cmsIT8SetSheetType(h: H, s: *const c_char) -> i32;
    fn cmsIT8SetPropertyStr(h: H, k: *const c_char, v: *const c_char) -> i32;
    fn cmsIT8SetPropertyUncooked(h: H, k: *const c_char, v: *const c_char) -> i32;
    fn cmsIT8SetPropertyDbl(h: H, k: *const c_char, v: f64) -> i32;
    fn cmsIT8SetPropertyHex(h: H, k: *const c_char, v: u32) -> i32;
    fn cmsIT8GetPropertyDbl(h: H, k: *const c_char) -> f64;
    fn cmsIT8SetDataFormat(h: H, n: i32, s: *const c_char) -> i32;
    fn cmsIT8SetDataRowCol(h: H, r: i32, c: i32, v: *const c_char) -> i32;
    fn cmsIT8SetDataRowColDbl(h: H, r: i32, c: i32, v: f64) -> i32;
    fn cmsIT8GetDataDbl(h: H, p: *const c_char, s: *const c_char) -> f64;
    fn cmsIT8SaveToMem(h: H, mem: *mut c_void, needed: *mut u32) -> i32;
    fn cmsIT8LoadFromMem(ctx: H, p: *const c_void, n: u32) -> H;
    fn cmsSetLogErrorHandler(f: *const c_void);
    fn cmsOpenProfileFromMem(p: *const c_void, n: u32) -> H;
    fn cmsCreateLab4Profile(wp: *const c_void) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsGetPostScriptCSA(ctx: H, h: H, intent: u32, flags: u32, buf: *mut u8, n: u32) -> u32;
    fn cmsGetPostScriptCRD(ctx: H, h: H, intent: u32, flags: u32, buf: *mut u8, n: u32) -> u32;
    fn ref_set_utc();
}

static C_LOCK: Mutex<()> = Mutex::new(());
static UTC: Once = Once::new();
const T: i64 = 1_700_000_000;

fn lock() -> MutexGuard<'static, ()> {
    let g = C_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    UTC.call_once(|| unsafe { ref_set_utc() });
    set_fixed_time(T);
    g
}

fn clock() -> FixedClock {
    FixedClock(DateTime { year: 2023, month: 11, day: 14, hours: 22, minutes: 13, seconds: 20 })
}

fn cs(s: &str) -> CString {
    CString::new(s).unwrap()
}

fn c_save(h: H) -> Vec<u8> {
    unsafe {
        let mut n = 0u32;
        assert_ne!(cmsIT8SaveToMem(h, std::ptr::null_mut(), &mut n), 0);
        let mut v = vec![0u8; n as usize];
        assert_ne!(cmsIT8SaveToMem(h, v.as_mut_ptr().cast(), &mut n), 0);
        // C counts the terminating NUL
        assert_eq!(v.pop(), Some(0));
        v
    }
}

/// CheckCGATS: build the same table on both sides, compare the saved bytes, reload and re-save, and compare the
/// property and data getters (bit-exact doubles).
#[test]
fn check_cgats_matches_c() {
    let _g = lock();
    let ctx = Context::new();
    unsafe {
        let c = cmsIT8Alloc(std::ptr::null_mut());
        cmsIT8SetSheetType(c, cs("LCMS/TESTING").as_ptr());
        cmsIT8SetPropertyStr(c, cs("ORIGINATOR").as_ptr(), cs("1 2 3 4").as_ptr());
        cmsIT8SetPropertyUncooked(c, cs("DESCRIPTOR").as_ptr(), cs("1234").as_ptr());
        cmsIT8SetPropertyStr(c, cs("MANUFACTURER").as_ptr(), cs("3").as_ptr());
        cmsIT8SetPropertyDbl(c, cs("CREATED").as_ptr(), 4.0);
        cmsIT8SetPropertyDbl(c, cs("SERIAL").as_ptr(), 5.0);
        cmsIT8SetPropertyHex(c, cs("MATERIAL").as_ptr(), 0x123);
        cmsIT8SetPropertyDbl(c, cs("NUMBER_OF_SETS").as_ptr(), 10.0);
        cmsIT8SetPropertyDbl(c, cs("NUMBER_OF_FIELDS").as_ptr(), 4.0);
        for (i, n) in ["SAMPLE_ID", "RGB_R", "RGB_G", "RGB_B"].iter().enumerate() {
            cmsIT8SetDataFormat(c, i as i32, cs(n).as_ptr());
        }
        for i in 0..10 {
            cmsIT8SetDataRowCol(c, i, 0, cs(&format!("P{i}")).as_ptr());
            for col in 1..4 {
                cmsIT8SetDataRowColDbl(c, i, col, i as f64);
            }
        }

        let mut r = It8::new(&ctx);
        r.set_sheet_type(b"LCMS/TESTING");
        r.set_property_str(b"ORIGINATOR", b"1 2 3 4");
        r.set_property_uncooked(b"DESCRIPTOR", Some(b"1234"));
        r.set_property_str(b"MANUFACTURER", b"3");
        r.set_property_dbl(b"CREATED", 4.0);
        r.set_property_dbl(b"SERIAL", 5.0);
        r.set_property_hex(b"MATERIAL", 0x123);
        r.set_property_dbl(b"NUMBER_OF_SETS", 10.0);
        r.set_property_dbl(b"NUMBER_OF_FIELDS", 4.0);
        for (i, n) in ["SAMPLE_ID", "RGB_R", "RGB_G", "RGB_B"].iter().enumerate() {
            r.set_data_format(i as i32, Some(n.as_bytes()));
        }
        for i in 0..10 {
            r.set_data_row_col(i, 0, Some(format!("P{i}").as_bytes()));
            for col in 1..4 {
                r.set_data_row_col_dbl(i, col, i as f64);
            }
        }

        let cb = c_save(c);
        let rb = r.save_to_vec().unwrap();
        assert_eq!(cb, rb, "first save");
        cmsIT8Free(c);

        let c2 = cmsIT8LoadFromMem(std::ptr::null_mut(), cb.as_ptr().cast(), cb.len() as u32);
        assert!(!c2.is_null());
        let mut r2 = It8::load_from_mem(&ctx, &rb).unwrap();
        assert_eq!(c_save(c2), r2.save_to_vec().unwrap(), "re-save");
        assert_eq!(cmsIT8GetPropertyDbl(c2, cs("DESCRIPTOR").as_ptr()), r2.get_property_dbl(b"DESCRIPTOR"));
        assert_eq!(cmsIT8GetDataDbl(c2, cs("P3").as_ptr(), cs("RGB_G").as_ptr()), r2.get_data_dbl(b"P3", b"RGB_G"));

        let vals = [
            ("DESCRIPTOR", 5678.0),
            ("DBL_PROP", 123E+12),
            ("DBL_PROP_NEG", 123E-45),
            ("DBL_NEG_VAL", -123.0),
            ("DBL_TINY", 1e-310),
            ("DBL_BIG", 1.7976931348623157e308),
        ];
        for (k, v) in vals {
            cmsIT8SetPropertyDbl(c2, cs(k).as_ptr(), v);
            r2.set_property_dbl(k.as_bytes(), v);
            let cv = cmsIT8GetPropertyDbl(c2, cs(k).as_ptr());
            assert_eq!(cv.to_bits(), r2.get_property_dbl(k.as_bytes()).to_bits(), "{k}");
        }
        assert_eq!(c_save(c2), r2.save_to_vec().unwrap(), "after property edits");
        cmsIT8Free(c2);
    }
}

/// C `cmsIT8SaveToMem` on the Rust side (the path that writes tables lacking DATA, unlike SaveToFile).
fn r_save(r: &mut It8) -> Vec<u8> {
    let n = r.save_to_mem(None, 0);
    let mut v = vec![0u8; n as usize];
    r.save_to_mem(Some(&mut v), n);
    v.pop();
    v
}

/// Outcome of loading `data` on both sides: accept/reject must agree; if accepted, the saved text too.
fn load_both(data: &[u8]) -> bool {
    let ctx = Context::new();
    unsafe {
        let c = cmsIT8LoadFromMem(std::ptr::null_mut(), data.as_ptr().cast(), data.len() as u32);
        let r = It8::load_from_mem(&ctx, data);
        assert_eq!(c.is_null(), r.is_err(), "accept/reject differs for {:?}", String::from_utf8_lossy(data));
        if let Ok(mut r) = r {
            assert_eq!(c_save(c), r_save(&mut r), "saved text differs for {:?}", String::from_utf8_lossy(data));
            cmsIT8Free(c);
            true
        } else {
            false
        }
    }
}

#[test]
fn junk_inputs_match_c() {
    let _g = lock();
    unsafe { cmsSetLogErrorHandler(std::ptr::null()) };
    let junk: [u8; 15] = [0x0, 0xd, 0xd, 0xa, 0x20, 0xd, 0x20, 0x20, 0x20, 0x3a, 0x31, 0x3d, 0x3d, 0x3d, 0x3d];
    load_both(&junk);
    load_both(b"@\nA 1.e2147483648\n\0");
    load_both(b"@\nA 1.e2147483648\n");
    let bad = b" \"\"\nNUMBER_OF_FIELDS 4\nBEGIN_DATA_FORMAT\nI R G G\nEND_DATA_FORMAT\nNUMBER_OF_FIELDS 9\nNUMBER_OF_SETS 2\nBEGIN_DATA\nd\n0 0Bd\n0Ba\t$ $ t .";
    assert!(!load_both(bad), "bad IT8 accepted");
    // Number lexing corpus.
    for num in ["123E-45", "123E+12", "-123", "0x123", "1.e2147483648", "1e-2147483649", "1.5E3", ".5", "5.", "1e999"] {
        let t = format!("CGATS.17\nNUMBER_OF_FIELDS 1\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nNUMBER_OF_SETS 1\nBEGIN_DATA\n{num}\nEND_DATA\n");
        load_both(t.as_bytes());
    }
    // Mutations of a valid file.
    let valid = b"CGATS.17\nORIGINATOR\t\"x\"\nNUMBER_OF_FIELDS 2\nBEGIN_DATA_FORMAT\nSAMPLE_ID A\nEND_DATA_FORMAT\nNUMBER_OF_SETS 2\nBEGIN_DATA\nP1 1.5\nP2 2e3\nEND_DATA\n";
    assert!(load_both(valid));
    let mut s = 12345u64;
    for _ in 0..3000 {
        let mut m = valid.to_vec();
        for _ in 0..1 + (s % 3) {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let i = (s >> 33) as usize % m.len();
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            match (s >> 40) % 3 {
                0 => m[i] = (s >> 20) as u8,
                1 => {
                    m.remove(i);
                }
                _ => m.insert(i, b"\"\n\t 0e+-.$"[(s >> 20) as usize % 10]),
            }
        }
        load_both(&m);
    }
}

fn c_ps(h: H, crd: bool, intent: u32, flags: u32) -> Vec<u8> {
    unsafe {
        let f = if crd { cmsGetPostScriptCRD } else { cmsGetPostScriptCSA };
        let n = f(std::ptr::null_mut(), h, intent, flags, std::ptr::null_mut(), 0);
        if n == 0 {
            return Vec::new();
        }
        let mut b = vec![0u8; n as usize + 1];
        assert_eq!(f(std::ptr::null_mut(), h, intent, flags, b.as_mut_ptr(), n), n);
        b.truncate(n as usize);
        b
    }
}

fn rust_ps(p: &Profile, crd: bool, intent: u32, flags: u32) -> Vec<u8> {
    let clk = clock();
    let n = if crd { get_postscript_crd(p, intent, flags, None, &clk) } else { get_postscript_csa(p, intent, flags, None) };
    if n == 0 {
        return Vec::new();
    }
    let mut b = vec![0u8; n as usize + 1];
    let w = if crd {
        get_postscript_crd(p, intent, flags, Some(&mut b[..n as usize]), &clk)
    } else {
        get_postscript_csa(p, intent, flags, Some(&mut b[..n as usize]))
    };
    assert_eq!(w, n);
    b.truncate(n as usize);
    b
}

/// GenerateCSA / GenerateCRD / CheckPostScript: the 12 combinations, byte for byte, plus intents and flags.
#[test]
fn postscript_matches_c() {
    let _g = lock();
    let mut h = Harness::new();
    let made = create_test_profiles_opt(&mut h, false).unwrap();
    let get = |n: &str| made.iter().find(|(f, _)| *f == n).unwrap().1.clone();
    let profs: Vec<(&str, Option<Vec<u8>>)> = vec![
        ("test5.icc", Some(fixture("test5.icc").to_vec())),
        ("aRGBlcms2.icc", Some(get("aRGBlcms2.icc"))),
        ("test4.icc", Some(fixture("test4.icc").to_vec())),
        ("test1.icc", Some(fixture("test1.icc").to_vec())),
        ("Lab", None),
        ("graylcms2.icc", Some(get("graylcms2.icc"))),
    ];
    let ctx = Context::new();
    for (name, bytes) in &profs {
        let (rp, cp) = match bytes {
            None => (create_lab4_profile(&ctx, None).unwrap(), unsafe { cmsCreateLab4Profile(std::ptr::null()) }),
            Some(b) => (Profile::open_mem(&ctx, b).unwrap(), unsafe { cmsOpenProfileFromMem(b.as_ptr().cast(), b.len() as u32) }),
        };
        assert!(!cp.is_null(), "{name}");
        // intent 0 / flags 0 are what the testbed uses; the rest widen the comparison.
        let heavy = matches!(*name, "test1.icc");
        let combos: &[(u32, u32)] = if heavy { &[(0, 0)] } else { &[(0, 0), (1, 0), (2, 0), (3, 0), (0, 0x2000), (0, 0x0004)] };
        for &(i, f) in combos {
            for crd in [false, true] {
                let c = c_ps(cp, crd, i, f);
                let r = rust_ps(&rp, crd, i, f);
                assert_eq!(c, r, "{name} {} intent {i} flags {f:#x}", if crd { "CRD" } else { "CSA" });
            }
        }
        unsafe { cmsCloseProfile(cp) };
    }
}
