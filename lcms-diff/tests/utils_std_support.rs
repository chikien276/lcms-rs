//! Differential tests for unit utils-std-support (`lcms_std::cli::support`) against `utils/common/xgetopt.c`,
//! `SaveMemoryBlock` and the file fallback of `OpenStockProfile` (compiled via c/shim_utils_common.c), plus libc
//! `atof` / `atoi` for the `c_atof` / `c_atoi` helpers.
use core::ffi::{c_char, c_void};
use lcms_core::context::Context;
use lcms_core::io::codec::unix_to_datetime;
use lcms_core::io::FixedClock;
use lcms_diff as _;
use lcms_diff::FIXED_TIME_DEFAULT;
use lcms_std::cli::support::{c_atof, c_atoi, open_stock_profile_with_clock, save_memory_block, Opt, XGetOpt};
use proptest::prelude::*;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};

extern "C" {
    fn ref_xgetopt_run(
        argc: i32,
        argv: *mut *mut c_char,
        spec: *const c_char,
        max: i32,
        ret: *mut i32,
        optind: *mut i32,
        has_arg: *mut i32,
        args: *mut c_char,
        argcap: i32,
    ) -> i32;
    fn ref_SaveMemoryBlock(buf: *const u8, len: u32, name: *const c_char) -> i32;
    fn ref_atof(s: *const c_char) -> f64;
    fn ref_us_atoi(s: *const c_char) -> i32;
    fn ref_stock_save(name: *const c_char, out: *mut u8, cap: u32, len: *mut u32) -> i32;
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> *mut c_void;
}

static C_LOCK: Mutex<()> = Mutex::new(());
fn lock() -> MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const CAP: usize = 64;

/// Calls the C xgetopt until EOF/error stop; the C loop stops after the first -1 only, so Rust mirrors it.
fn check_getopt(args: &[String], spec: &str) {
    let _g = lock();
    let cs: Vec<CString> = args.iter().map(|a| CString::new(a.as_str()).unwrap()).collect();
    let mut ptrs: Vec<*mut c_char> = cs.iter().map(|c| c.as_ptr() as *mut c_char).collect();
    ptrs.push(core::ptr::null_mut());
    let cspec = CString::new(spec).unwrap();
    const MAX: usize = 64;
    let mut ret = [0i32; MAX];
    let mut oi = [0i32; MAX];
    let mut ha = [0i32; MAX];
    let mut buf = vec![0u8; MAX * CAP];
    let n = unsafe {
        ref_xgetopt_run(
            args.len() as i32,
            ptrs.as_mut_ptr(),
            cspec.as_ptr(),
            MAX as i32,
            ret.as_mut_ptr(),
            oi.as_mut_ptr(),
            ha.as_mut_ptr(),
            buf.as_mut_ptr() as *mut c_char,
            CAP as i32,
        )
    } as usize;

    let mut g = XGetOpt::new(args);
    for i in 0..n {
        let r = g.next_opt(spec);
        assert_eq!(r.as_c_int(), ret[i], "call {i} return, argv {args:?} spec {spec:?}");
        assert_eq!(g.optind as i32, oi[i], "call {i} optind, argv {args:?} spec {spec:?}");
        assert_eq!(g.optarg.is_some(), ha[i] != 0, "call {i} optarg presence, argv {args:?}");
        if let Some(a) = g.optarg {
            let end = buf[i * CAP..(i + 1) * CAP].iter().position(|&b| b == 0).unwrap();
            let want = &buf[i * CAP..i * CAP + end];
            let got = &a[..a.len().min(CAP - 1)];
            assert_eq!(got, want, "call {i} optarg text, argv {args:?}");
        }
        if r == Opt::Eof {
            assert_eq!(i, n - 1);
        }
    }
}

fn sv(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn xgetopt_table() {
    let spec = "i:o:b:v:t:c:d:s:q-:";
    let cases: &[&[&str]] = &[
        &["p", "-i", "a", "-o", "b"],
        &["p", "-ia", "-ob"],
        &["p", "-bv2"],
        &["p", "-v"],
        &["p", "-i"],
        &["p", "-"],
        &["p", "--help"],
        &["p", "--foo"],
        &["p", "x", "-i", "a"],
        &["p", "-5"],
        &["p", "-qq", "-q"],
        &["p", "-z"],
        &["p", "-:"],
        &["p", "-i", "-o", "x"],
        &["p", "-q", "file1", "file2"],
        &["p"],
        &["p", ""],
        &["p", "-i", ""],
        &["p", "-q-"],
        &["p", "-qi"],
    ];
    for c in cases {
        check_getopt(&sv(c), spec);
        check_getopt(&sv(c), "");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn xgetopt_random(words in proptest::collection::vec(
        prop::sample::select(vec!["-", "--", "-i", "-o", "-q", "-iq", "-qi", "-qo", "x", "abc", "-z", "-:", "-b2", "", "--help", "-5", "-i-q", "q"]),
        0..8)) {
        let mut a = vec!["prog".to_string()];
        a.extend(words.iter().map(|s| s.to_string()));
        check_getopt(&a, "i:o:b:qd:-:");
    }
}

#[test]
fn atoi_matches_c() {
    let _g = lock();
    let cases = [
        "", " ", "0", "-0", "42", "  -42xyz", "+7", "abc", "\t\n 12", "- 5", "2147483647", "2147483648", "-2147483648",
        "-2147483649", "4294967296", "4294967297", "9223372036854775807", "9223372036854775808",
        "99999999999999999999999", "-99999999999999999999999", "0x10", "1e3", "3.9", "00012",
    ];
    for s in cases {
        let c = CString::new(s).unwrap();
        assert_eq!(c_atoi(s), unsafe { ref_us_atoi(c.as_ptr()) }, "atoi({s:?})");
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn atoi_random(s in "[ \t+\\-0-9a-z.]{0,24}") {
        let _g = lock();
        let c = CString::new(s.as_str()).unwrap();
        prop_assert_eq!(c_atoi(&s), unsafe { ref_us_atoi(c.as_ptr()) }, "atoi({:?})", s);
    }

    #[test]
    fn atof_random(s in "[ \t+\\-0-9.eExXpPa-fA-FinfINFnatyNAT]{0,24}") {
        let _g = lock();
        let c = CString::new(s.as_str()).unwrap();
        let r = unsafe { ref_atof(c.as_ptr()) };
        let m = c_atof(&s);
        prop_assert!(r.to_bits() == m.to_bits() || (r.is_nan() && m.is_nan()), "atof({:?}): c {:?} rust {:?}", s, r, m);
    }

    #[test]
    fn atof_doubles(v in any::<f64>()) {
        let _g = lock();
        for s in [format!("{v}"), format!("{v:e}"), format!("{:.4}xyz", v)] {
            let c = CString::new(s.as_str()).unwrap();
            let r = unsafe { ref_atof(c.as_ptr()) };
            let m = c_atof(&s);
            prop_assert!(r.to_bits() == m.to_bits() || (r.is_nan() && m.is_nan()), "atof({:?}): c {:?} rust {:?}", s, r, m);
        }
    }
}

#[test]
fn atof_table() {
    let _g = lock();
    for s in [
        "", "1", " 2.2", "2.2.3", ".5", "5.", ".", "-.", "+.5e1", "1e", "1e+", "1e-2", "1E5x", "0x", "0x1p", "0x1.8p1",
        "0xA", "0x.8", "0X1P-2", "0xg", "inf", "-INF", "infinity", "infx", "nan", "NaN(abc)", "1e400", "-1e400", "1e-400",
        "4.9e-324", "2.2250738585072014e-308", "0x1p-1074", "0x1p1024", "123456789012345678901234567890",
    ] {
        let c = CString::new(s).unwrap();
        let r = unsafe { ref_atof(c.as_ptr()) };
        let m = c_atof(s);
        assert!(r.to_bits() == m.to_bits() || (r.is_nan() && m.is_nan()), "atof({s:?}): c {r:?} rust {m:?}");
    }
}

fn tmp(name: &str) -> std::path::PathBuf {
    std::env::temp_dir().join(format!("lcms_uss_{}_{}", std::process::id(), name))
}

#[test]
fn save_memory_block_matches_c() {
    let _g = lock();
    let data: Vec<u8> = (0..5000u32).map(|i| (i * 7) as u8).collect();
    let (pr, pc) = (tmp("rust.bin"), tmp("c.bin"));
    save_memory_block(&data, pr.to_str().unwrap()).unwrap();
    let cn = CString::new(pc.to_str().unwrap()).unwrap();
    assert_eq!(unsafe { ref_SaveMemoryBlock(data.as_ptr(), data.len() as u32, cn.as_ptr()) }, 1);
    assert_eq!(std::fs::read(&pr).unwrap(), std::fs::read(&pc).unwrap());
    // empty block
    save_memory_block(&[], pr.to_str().unwrap()).unwrap();
    assert!(std::fs::read(&pr).unwrap().is_empty());
    let _ = std::fs::remove_file(pr);
    let _ = std::fs::remove_file(pc);
}

#[test]
fn stock_file_fallback_matches_c() {
    let _g = lock();
    let clock = FixedClock(unix_to_datetime(FIXED_TIME_DEFAULT).expect("in range"));
    let ctx = Context::default();
    // A profile file produced by the Rust side, then opened by both through the fallback.
    let bytes = open_stock_profile_with_clock(&ctx, &clock, Some("*Lab4")).unwrap().save_to_vec(&clock).unwrap();
    let path = tmp("prof.icc");
    std::fs::write(&path, &bytes).unwrap();
    let p = path.to_str().unwrap();

    let cn = CString::new(p).unwrap();
    let mut out = vec![0u8; 1 << 20];
    let mut len = 0u32;
    let st = unsafe { ref_stock_save(cn.as_ptr(), out.as_mut_ptr(), out.len() as u32, &mut len) };
    assert_eq!(st, 1);
    let rust = open_stock_profile_with_clock(&ctx, &clock, Some(p)).unwrap().save_to_vec(&clock).unwrap();
    assert_eq!(rust, &out[..len as usize]);
    let _ = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), bytes.as_ptr(), 0) };

    // Unknown "*name" and missing files fall to the file open on both sides, and fail on both.
    for name in ["*foo", "/nonexistent_dir_zz/none.icc"] {
        let cn = CString::new(name).unwrap();
        let st = unsafe { ref_stock_save(cn.as_ptr(), out.as_mut_ptr(), out.len() as u32, &mut len) };
        assert_eq!(st, 0, "C {name}");
        assert!(open_stock_profile_with_clock(&ctx, &clock, Some(name)).is_err(), "Rust {name}");
    }
    let _ = std::fs::remove_file(path);
}
