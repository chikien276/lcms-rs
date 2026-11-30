//! Differential tests for the file layer (unit std-file-io): lcms-std `io`, `cgats` and `clock` against the C
//! reference. Covered C functions: `cmsOpenProfileFromFile`, `cmsSaveProfileToFile`, `cmsOpenProfileFromStream`,
//! `cmsSaveProfileToStream`, `cmsCloseProfile` (the write-mode hook), `cmsfilelength`, `cmsIT8LoadFromFile`,
//! `cmsIT8SaveToFile`, `cmsCreateDeviceLinkFromCubeFile`, and libc `gmtime_r` for `SystemClock`.
//!
//! Profiles built on either side carry the fixed clock of the reference build (`time()` -> `lcmsref_time`), so
//! every saved byte is compared.
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::fs::{self, File};
use std::io::{Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use lcms_core::context::Context;
use lcms_core::io::FixedClock;
use lcms_core::sig::TagSig;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyz, DateTime};
use lcms_diff::ffi::{save_profile_to_vec, Tm};
use lcms_diff::FIXED_TIME_DEFAULT;
use lcms_std::clock::datetime_from_unix;
use lcms_std::{cgats, io};
use proptest::prelude::*;

type H = *mut c_void;

extern "C" {
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
    fn fclose(f: *mut c_void) -> i32;
    fn cmsfilelength(f: *mut c_void) -> i64;
    fn cmsOpenProfileFromFile(name: *const c_char, access: *const c_char) -> H;
    fn cmsOpenProfileFromStream(f: *mut c_void, access: *const c_char) -> H;
    fn cmsSaveProfileToFile(h: H, name: *const c_char) -> i32;
    fn cmsSaveProfileToStream(h: H, f: *mut c_void) -> i32;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsCreateProfilePlaceholder(ctx: *mut c_void) -> H;
    fn cmsWriteTag(h: H, sig: u32, data: *const c_void) -> i32;
    fn cmsWriteRawTag(h: H, sig: u32, data: *const u8, n: u32) -> i32;
    fn cmsIT8LoadFromFile(ctx: *mut c_void, name: *const c_char) -> H;
    fn cmsSaveProfileToMem(h: H, mem: *mut c_void, needed: *mut u32) -> i32;
    fn cmsIT8SaveToFile(h: H, name: *const c_char) -> i32;
    fn cmsIT8Free(h: H);
    fn cmsCreateDeviceLinkFromCubeFile(name: *const c_char) -> H;
    fn gmtime_r(t: *const i64, tm: *mut Tm) -> *mut Tm;
}

const WTPT: u32 = 0x77747074;
const VCGT: u32 = 0x76636774;

static LOCK: Mutex<()> = Mutex::new(());
static N: AtomicU32 = AtomicU32::new(0);

fn lock() -> std::sync::MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn tmp(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!("lcms_std_io_diff_{}_{}_{}", std::process::id(), n, name))
}

fn cs(p: &Path) -> CString {
    CString::new(p.to_str().unwrap()).unwrap()
}

fn fixed_clock() -> FixedClock {
    FixedClock(datetime_from_unix(FIXED_TIME_DEFAULT))
}

const XYZ: [f64; 3] = [0.5, 1.0, 0.25];
const RAW: [u8; 12] = [0x76, 0x63, 0x67, 0x74, 0, 0, 0, 0, 1, 2, 3, 4];

/// Writes the same two tags on the C side, then saves it to memory.
fn c_profile_bytes() -> Vec<u8> {
    unsafe {
        let h = cmsCreateProfilePlaceholder(core::ptr::null_mut());
        assert!(!h.is_null());
        assert!(cmsWriteTag(h, WTPT, XYZ.as_ptr().cast()) != 0);
        assert!(cmsWriteRawTag(h, VCGT, RAW.as_ptr(), RAW.len() as u32) != 0);
        let v = save_profile_to_vec(h);
        cmsCloseProfile(h);
        v
    }
}

fn write_bytes(name: &str, data: &[u8]) -> PathBuf {
    let p = tmp(name);
    fs::write(&p, data).unwrap();
    p
}

#[test]
fn file_length_matches_c() {
    let _g = lock();
    for n in [0usize, 1, 3, 4096, 70_000] {
        let p = write_bytes("len.bin", &vec![7u8; n]);
        // C: cmsfilelength keeps the position, as ours does.
        let fp = unsafe { fopen(cs(&p).as_ptr(), c"rb".as_ptr()) };
        assert!(!fp.is_null());
        let c_len = unsafe { cmsfilelength(fp) };
        unsafe { fclose(fp) };
        let mut f = File::open(&p).unwrap();
        let pos = 2u64.min(n as u64);
        f.seek(SeekFrom::Start(pos)).unwrap();
        let r_len = io::file_length(&mut f).map(|v| v as i64).unwrap_or(-1);
        assert_eq!(r_len, c_len, "size {n}");
        assert_eq!(f.stream_position().unwrap(), pos);
        fs::remove_file(&p).unwrap();
    }
}

#[test]
fn open_read_and_resave_match_c() {
    let _g = lock();
    let ctx = Context::new();
    let bytes = c_profile_bytes();
    let src = write_bytes("read.icc", &bytes);

    // C: open, save to memory.
    let h = unsafe { cmsOpenProfileFromFile(cs(&src).as_ptr(), c"r".as_ptr()) };
    assert!(!h.is_null());
    let c_mem = save_profile_to_vec(h);
    unsafe { cmsCloseProfile(h) };

    // Rust: the same open, save to memory.
    let p = io::open_profile_from_file(&ctx, &src, "r", &fixed_clock()).unwrap();
    let r_mem = p.save_to_vec(&fixed_clock()).unwrap();
    lcms_diff::assert_bits_eq!(r_mem, c_mem);
    lcms_diff::assert_bits_eq!(c_mem, bytes);

    // Both sides save to a file.
    let out_c = tmp("read_c.icc");
    let out_r = tmp("read_r.icc");
    let h = unsafe { cmsOpenProfileFromFile(cs(&src).as_ptr(), c"r".as_ptr()) };
    assert!(unsafe { cmsSaveProfileToFile(h, cs(&out_c).as_ptr()) } != 0);
    unsafe { cmsCloseProfile(h) };
    assert!(io::save_profile_to_file(&p, &out_r, &fixed_clock()));
    lcms_diff::assert_bits_eq!(fs::read(&out_r).unwrap(), fs::read(&out_c).unwrap());
    lcms_diff::assert_bits_eq!(fs::read(&out_r).unwrap(), bytes);
    for f in [src, out_c, out_r] {
        fs::remove_file(f).unwrap();
    }
}

#[test]
fn open_failures_match_c() {
    let _g = lock();
    let ctx = Context::new();
    let src = write_bytes("fail_src.icc", &c_profile_bytes());
    let garbage = write_bytes("fail_garbage.icc", b"this is not an ICC profile, not even close to one at all");
    let missing = tmp("missing.icc");
    let nodir = tmp("no_such_dir").join("x.icc");
    let cases: Vec<(&Path, &str)> = vec![
        (&missing, "r"),
        (&missing, "w"),
        (&src, "x"),
        (&src, "rw"),
        (&src, ""),
        (&src, "e"),
        (&src, "rb"),
        (&garbage, "r"),
        (&nodir, "w"),
    ];
    for (path, access) in cases {
        // A successful "w" open is closed, which saves an (empty) profile to the file, on both sides.
        let acc = CString::new(access).unwrap();
        let h = unsafe { cmsOpenProfileFromFile(cs(path).as_ptr(), acc.as_ptr()) };
        let c_ok = !h.is_null() && unsafe { cmsCloseProfile(h) } != 0;
        let r_ok = match io::open_profile_from_file(&ctx, path, access, &fixed_clock()) {
            Ok(p) => io::close_profile(p, &fixed_clock()),
            Err(_) => false,
        };
        assert_eq!(r_ok, c_ok, "path {:?} access {access:?}", path);
    }
    let _ = fs::remove_file(&missing);
    for f in [src, garbage] {
        fs::remove_file(f).unwrap();
    }
}

#[test]
fn stream_open_and_save_match_c() {
    let _g = lock();
    let ctx = Context::new();
    let bytes = c_profile_bytes();
    let src = write_bytes("stream_src.icc", &bytes);

    // C: cmsOpenProfileFromStream, then save to memory.
    let fp = unsafe { fopen(cs(&src).as_ptr(), c"rb".as_ptr()) };
    let h = unsafe { cmsOpenProfileFromStream(fp, c"r".as_ptr()) };
    assert!(!h.is_null());
    let c_mem = save_profile_to_vec(h);
    unsafe { cmsCloseProfile(h) }; // closes fp, as C does

    // Rust: the same, through a File.
    let f = File::open(&src).unwrap();
    let p = io::open_profile_from_stream(&ctx, f, "r", &fixed_clock()).unwrap();
    lcms_diff::assert_bits_eq!(p.save_to_vec(&fixed_clock()).unwrap(), c_mem);

    // Saving to a stream: C cmsSaveProfileToStream vs Rust.
    let out_c = tmp("stream_c.icc");
    let out_r = tmp("stream_r.icc");
    let fp = unsafe { fopen(cs(&out_c).as_ptr(), c"wb".as_ptr()) };
    let h = unsafe { cmsOpenProfileFromStream(fopen(cs(&src).as_ptr(), c"rb".as_ptr()), c"r".as_ptr()) };
    assert!(unsafe { cmsSaveProfileToStream(h, fp) } != 0);
    unsafe { cmsCloseProfile(h) };
    let out = File::create(&out_r).unwrap();
    assert!(io::save_profile_to_stream(&p, out, &fixed_clock()));
    lcms_diff::assert_bits_eq!(fs::read(&out_r).unwrap(), fs::read(&out_c).unwrap());
    lcms_diff::assert_bits_eq!(fs::read(&out_r).unwrap(), bytes);
    for f in [src, out_c, out_r] {
        fs::remove_file(f).unwrap();
    }
}

#[test]
fn write_mode_close_matches_c() {
    let _g = lock();
    let ctx = Context::new();
    let out_c = tmp("wclose_c.icc");
    let out_r = tmp("wclose_r.icc");

    // C: a write-mode profile is saved to its file when it is closed.
    let h = unsafe { cmsOpenProfileFromFile(cs(&out_c).as_ptr(), c"w".as_ptr()) };
    assert!(!h.is_null());
    unsafe {
        assert!(cmsWriteTag(h, WTPT, XYZ.as_ptr().cast()) != 0);
        assert!(cmsWriteRawTag(h, VCGT, RAW.as_ptr(), RAW.len() as u32) != 0);
        assert!(cmsCloseProfile(h) != 0);
    }

    // Rust: the same, with the clock that stamps Created.
    let mut p = io::open_profile_from_file(&ctx, &out_r, "w", &fixed_clock()).unwrap();
    p.write_tag(TagSig(WTPT), Some(TagValue::Xyz(CieXyz { X: XYZ[0], Y: XYZ[1], Z: XYZ[2] }))).unwrap();
    p.write_raw_tag(TagSig(VCGT), &RAW).unwrap();
    assert!(io::close_profile(p, &fixed_clock()));

    lcms_diff::assert_bits_eq!(fs::read(&out_r).unwrap(), fs::read(&out_c).unwrap());
    for f in [out_c, out_r] {
        fs::remove_file(f).unwrap();
    }
}

/// C-side CGATS load and save of `src` to `out`. `None` is a failed load.
fn c_it8_roundtrip(src: &Path, out: &Path) -> Option<bool> {
    let h = unsafe { cmsIT8LoadFromFile(core::ptr::null_mut(), cs(src).as_ptr()) };
    if h.is_null() {
        return None;
    }
    let ok = unsafe { cmsIT8SaveToFile(h, cs(out).as_ptr()) } != 0;
    unsafe { cmsIT8Free(h) };
    Some(ok)
}

/// Rust-side CGATS load and save of `src` to `out`. `None` is a failed load.
fn r_it8_roundtrip(src: &Path, out: &Path) -> Option<bool> {
    let mut it8 = cgats::load_file(&Context::new(), src).ok()?;
    Some(cgats::save_file(&mut it8, out))
}

fn compare_it8(src: &Path) {
    let out_c = tmp("it8_c.it8");
    let out_r = tmp("it8_r.it8");
    let _ = fs::remove_file(&out_c);
    let _ = fs::remove_file(&out_r);
    let c = c_it8_roundtrip(src, &out_c);
    let r = r_it8_roundtrip(src, &out_r);
    assert_eq!(r.is_some(), c.is_some(), "load outcome for {src:?}");
    if let (Some(c_ok), Some(r_ok)) = (c, r) {
        assert_eq!(r_ok, c_ok, "save outcome for {src:?}");
        let c_bytes = fs::read(&out_c).ok();
        let r_bytes = fs::read(&out_r).ok();
        assert_eq!(r_bytes, c_bytes, "saved file for {src:?}");
    }
    let _ = fs::remove_file(&out_c);
    let _ = fs::remove_file(&out_r);
}

#[test]
fn cgats_fixed_cases_match_c() {
    let _g = lock();
    let good = "CGATS.17\nORIGINATOR \"me\"\nNUMBER_OF_FIELDS 2\nNUMBER_OF_SETS 2\nBEGIN_DATA_FORMAT\nSAMPLE_ID X\nEND_DATA_FORMAT\nBEGIN_DATA\nA 1\nB 2\nEND_DATA\n";
    let mismatch = "CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 3\nBEGIN_DATA_FORMAT\nA\nEND_DATA_FORMAT\nBEGIN_DATA\n1\nEND_DATA\n";
    let prose = "this is not an IT8 file at all, just prose";
    for text in [good, mismatch, prose] {
        let p = write_bytes("fixed.it8", text.as_bytes());
        compare_it8(&p);
        fs::remove_file(&p).unwrap();
    }
    // A missing file fails on both sides.
    compare_it8(&tmp("nope.it8"));

    // $INCLUDE resolved relative to the including file.
    let dir = tmp("inc");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("part.txt"), "BEGIN_DATA_FORMAT\nSAMPLE_ID X\nEND_DATA_FORMAT\nBEGIN_DATA\nA 1\nB 2\nEND_DATA\n").unwrap();
    let main = dir.join("main.it8");
    fs::write(&main, "CGATS.17\nNUMBER_OF_FIELDS 2\nNUMBER_OF_SETS 2\n$INCLUDE \"part.txt\"\n").unwrap();
    compare_it8(&main);
    // A missing include fails on both sides.
    let bad_inc = dir.join("bad_inc.it8");
    fs::write(&bad_inc, "CGATS.17\nNUMBER_OF_FIELDS 2\nNUMBER_OF_SETS 2\n$INCLUDE \"absent.txt\"\n").unwrap();
    compare_it8(&bad_inc);
    fs::remove_dir_all(&dir).unwrap();
}

fn it8_text(fields: usize, sets: usize, cells: &[i32]) -> String {
    let mut s = String::from("CGATS.17\nORIGINATOR \"prop\"\n");
    s += &format!("NUMBER_OF_FIELDS {fields}\nNUMBER_OF_SETS {sets}\nBEGIN_DATA_FORMAT\nSAMPLE_ID");
    for f in 0..fields {
        s += &format!(" F{f}");
    }
    s += "\nEND_DATA_FORMAT\nBEGIN_DATA\n";
    for r in 0..sets {
        s += &format!("S{r}");
        for f in 0..fields {
            let v = cells.get(r * fields + f).copied().unwrap_or(0);
            s += &format!(" {}.{:03}", v / 1000, (v % 1000).abs());
        }
        s += "\n";
    }
    s += "END_DATA\n";
    s
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    /// Random well-formed tables, plus occasional count mismatches, load and save identically.
    #[test]
    fn cgats_random_tables_match_c(
        fields in 1usize..=4,
        sets in 1usize..=6,
        extra in 0usize..=1,
        cells in prop::collection::vec(-99_999i32..=99_999, 0..=24),
    ) {
        let _g = lock();
        let text = it8_text(fields, sets + extra, &cells);
        let p = write_bytes("prop.it8", text.as_bytes());
        compare_it8(&p);
        let _ = fs::remove_file(&p);
    }
}

fn cube_c(text: &[u8]) -> Option<Vec<u8>> {
    let p = write_bytes("c.cube", text);
    let h = unsafe { cmsCreateDeviceLinkFromCubeFile(cs(&p).as_ptr()) };
    let _ = fs::remove_file(&p);
    if h.is_null() {
        return None;
    }
    // A C profile that cannot be saved counts as a failed build for the comparison.
    let mut n = 0u32;
    let sized = unsafe { cmsSaveProfileToMem(h, core::ptr::null_mut(), &mut n) } != 0;
    let v = if sized {
        let mut buf = vec![0u8; n as usize];
        (unsafe { cmsSaveProfileToMem(h, buf.as_mut_ptr().cast(), &mut n) } != 0).then_some(buf)
    } else {
        None
    };
    unsafe { cmsCloseProfile(h) };
    v
}

fn cube_r(text: &[u8]) -> Option<Vec<u8>> {
    let p = write_bytes("r.cube", text);
    let r = cgats::load_cube_file(&Context::new(), &p, &fixed_clock());
    let _ = fs::remove_file(&p);
    r.ok().and_then(|prof| prof.save_to_vec(&fixed_clock()).ok())
}

/// The load outcome of a `.cube` file, from either side: does C return a profile, and does Rust load one.
fn cube_outcomes(text: &[u8]) -> (bool, bool) {
    let p = write_bytes("o.cube", text);
    let h = unsafe { cmsCreateDeviceLinkFromCubeFile(cs(&p).as_ptr()) };
    let c_ok = !h.is_null();
    if c_ok {
        unsafe { cmsCloseProfile(h) };
    }
    let r_ok = cgats::load_cube_file(&Context::new(), &p, &fixed_clock()).is_ok();
    let _ = fs::remove_file(&p);
    (c_ok, r_ok)
}

const CUBE_CASES: [&[u8]; 5] = [
    b"TITLE \"t\"\nLUT_1D_SIZE 2\n0 0 0\n1 1 1\n",
    b"LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n",
    b"LUT_3D_SIZE 1\n0 0 0\n",
    b"LUT_1D_SIZE 2\n0 0 0\n1 1 1\n\0trailing\n",
    b"",
];

#[test]
fn cube_outcomes_match_c() {
    let _g = lock();
    for text in CUBE_CASES {
        let (c_ok, r_ok) = cube_outcomes(text);
        assert_eq!(r_ok, c_ok, "load outcome for {:?}", String::from_utf8_lossy(text));
    }
}

/// Byte-exact comparison of the saved link profiles (a save that fails in C, e.g. a float CLUT in `mAB `, must fail
/// in Rust too).
#[test]
fn cube_bytes_match_c() {
    let _g = lock();
    for text in CUBE_CASES {
        let c = cube_c(text);
        let r = cube_r(text);
        assert_eq!(r.is_some(), c.is_some(), "outcome for {:?}", String::from_utf8_lossy(text));
        if let (Some(c), Some(r)) = (c, r) {
            lcms_diff::assert_bits_eq!(r, c);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    /// `datetime_from_unix` agrees with libc `gmtime_r` for every field, over about +-1900 years.
    #[test]
    fn datetime_from_unix_matches_gmtime(t in -60_000_000_000i64..=60_000_000_000i64) {
        let mut tm = Tm::default();
        let r = unsafe { gmtime_r(&t, &mut tm) };
        prop_assert!(!r.is_null());
        let want = DateTime {
            year: (tm.tm_year + 1900) as u16,
            month: (tm.tm_mon + 1) as u16,
            day: tm.tm_mday as u16,
            hours: tm.tm_hour as u16,
            minutes: tm.tm_min as u16,
            seconds: tm.tm_sec as u16,
        };
        prop_assert_eq!(datetime_from_unix(t), want);
    }
}
