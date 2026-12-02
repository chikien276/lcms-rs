//! Differential tests for unit linkicc-bin (`lcms_std::cli::linkicc::run`) against `utils/linkicc/linkicc.c`, compiled
//! through `c/shim_linkicc.c`. Each case runs the C `main` and the Rust tool on the same argv, with the same fixed clock
//! (`ref_libm.h` routes C `time()` to it). It then compares the exit status, the stdout and stderr bytes, and the bytes
//! of the device link written by `-o`.
//!
//! The C tool keeps its state in process globals, and so do the capture buffers, so every C run takes `C_LOCK`.
use core::ffi::c_char;
use lcms_core::context::Context;
use lcms_core::io::codec::unix_to_datetime;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::sig::*;
use lcms_core::tagtypes::TagValue;
use lcms_core::virt::rgb;
use lcms_diff::FIXED_TIME_DEFAULT;
use lcms_std::cli::linkicc::run;
use proptest::prelude::*;
use std::ffi::CString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

extern "C" {
    // c/shim_linkicc.c
    fn ref_linkicc_run(argc: i32, argv: *mut *mut c_char) -> i32;
    // c/shim_utils_common.c
    fn ref_captured_out(dst: *mut c_char, cap: usize) -> usize;
    fn ref_captured_err(dst: *mut c_char, cap: usize) -> usize;
}

static C_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const CAP: usize = 1 << 16;

fn fixed_clock() -> FixedClock {
    FixedClock(unix_to_datetime(FIXED_TIME_DEFAULT).expect("in range"))
}

/// Runs the C tool on `argv` (with `argv[0]` the program name). Returns the status and the captured stdout and stderr.
fn c_run(argv: &[String]) -> (i32, Vec<u8>, Vec<u8>) {
    let _g = lock();
    let cs: Vec<CString> = argv.iter().map(|a| CString::new(a.as_bytes()).expect("no NUL")).collect();
    let mut ptrs: Vec<*mut c_char> = cs.iter().map(|c| c.as_ptr() as *mut c_char).collect();
    ptrs.push(core::ptr::null_mut());
    let rc = unsafe { ref_linkicc_run(argv.len() as i32, ptrs.as_mut_ptr()) };

    let mut out = vec![0u8; CAP];
    let mut err = vec![0u8; CAP];
    let n = unsafe { ref_captured_out(out.as_mut_ptr() as *mut c_char, CAP) };
    let m = unsafe { ref_captured_err(err.as_mut_ptr() as *mut c_char, CAP) };
    out.truncate(n.min(CAP - 1));
    err.truncate(m.min(CAP - 1));
    (rc, out, err)
}

/// Runs the Rust tool on `argv`, with the same clock the C side sees.
fn rust_run(argv: &[String]) -> (i32, Vec<u8>, Vec<u8>) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let rc = run(argv, &fixed_clock(), &mut out, &mut err);
    (rc, out, err)
}

fn read_opt(p: &Path) -> Option<Vec<u8>> {
    std::fs::read(p).ok()
}

/// Fake CMYK profile: a smooth, monotone-in-K CLUT. Same construction as the gamut-check test.
fn cmyk_profile(gain: f64, class: ProfileClassSig) -> Vec<u8> {
    let ctx = Context::new();
    let ck = fixed_clock();
    let mut p = Profile::placeholder_with_clock(&ctx, &ck);
    p.set_version(4.3);
    p.set_device_class(class);
    p.set_color_space(ColorSpaceSig::CMYK);
    p.set_pcs(ColorSpaceSig::LAB);
    let g = 9usize;
    let f = |i: usize| i as f64 / (g - 1) as f64;
    let mut a2b = Vec::new();
    for c in 0..g {
        for m in 0..g {
            for y in 0..g {
                for k in 0..g {
                    let (c, m, y, k) = (f(c), f(m), f(y), f(k));
                    let l = (1.0 - gain * k) * (1.0 - 0.1 * (c + m + y) / 3.0);
                    let a = 0.5 + 0.3 * (m - c);
                    let b = 0.5 + 0.3 * (y - c);
                    for v in [l, a, b] {
                        a2b.push((v * 65535.0 + 0.5) as u16);
                    }
                }
            }
        }
    }
    let n = 17usize;
    let mut b2a = Vec::new();
    for l in 0..n {
        for a in 0..n {
            for b in 0..n {
                let (l, a, b) = (l as f64 / 16.0, a as f64 / 16.0, b as f64 / 16.0);
                let k = ((1.0 - l) / gain).min(1.0);
                for v in [(0.5 - a) * 0.4 + 0.2, (0.5 - b) * 0.4 + 0.2, 0.1, k] {
                    b2a.push((v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16);
                }
            }
        }
    }
    let mk = |nin: u32, nout: u32, grid: u32, tab: &[u16]| {
        let mut lut = Pipeline::new(nin, nout).unwrap();
        lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(&ctx, nin).unwrap()).unwrap();
        lut.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(&ctx, grid, nin, nout, Some(tab)).unwrap())
            .unwrap();
        lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(&ctx, nout).unwrap()).unwrap();
        lut
    };
    for (a, b) in [
        (TagSig::A_TO_B0, TagSig::B_TO_A0),
        (TagSig::A_TO_B1, TagSig::B_TO_A1),
        (TagSig::A_TO_B2, TagSig::B_TO_A2),
    ] {
        p.write_tag(a, Some(TagValue::Lut(mk(4, 3, 9, &a2b)))).unwrap();
        p.write_tag(b, Some(TagValue::Lut(mk(3, 4, 17, &b2a)))).unwrap();
    }
    p.save_to_vec(&ck).unwrap()
}

fn srgb_profile() -> Vec<u8> {
    let ctx = Context::new();
    let ck = fixed_clock();
    rgb::create_srgb_profile_with_clock(&ctx, &ck).unwrap().save_to_vec(&ck).unwrap()
}

/// A scratch directory holding the profile files the cases name with `$DIR/...`.
struct Fixture {
    dir: PathBuf,
}

/// The profile files every fixture gets. Built once, since the CMYK CLUTs take a while to build.
struct Blobs {
    cmyk_out: Vec<u8>,
    cmyk_in: Vec<u8>,
    rgb: Vec<u8>,
}

fn blobs() -> &'static Blobs {
    static BLOBS: std::sync::OnceLock<Blobs> = std::sync::OnceLock::new();
    BLOBS.get_or_init(|| Blobs {
        cmyk_out: cmyk_profile(1.0, ProfileClassSig::OUTPUT),
        cmyk_in: cmyk_profile(0.8, ProfileClassSig::INPUT),
        rgb: srgb_profile(),
    })
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("lcms_linkicc_{}_{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let b = blobs();
        std::fs::write(dir.join("cmyk.icc"), &b.cmyk_out).unwrap();
        std::fs::write(dir.join("cmyk_in.icc"), &b.cmyk_in).unwrap();
        std::fs::write(dir.join("rgb.icc"), &b.rgb).unwrap();
        // Longer than one 128-byte header, so the read succeeds and the signature check rejects it. A file shorter
        // than the header gives a different read-error count (see port/progress/linkicc-bin.md).
        std::fs::write(dir.join("garbage.icc"), "this is not an ICC profile ".repeat(8)).unwrap();
        Self { dir }
    }

    fn out(&self) -> PathBuf {
        self.dir.join("out.icc")
    }

    /// The argv for `tail`, with `$DIR` and `$OUT` replaced. `argv[0]` is the program name.
    fn argv(&self, tail: &[&str]) -> Vec<String> {
        let dir = self.dir.to_str().expect("utf-8 temp dir");
        let out = self.out();
        let out = out.to_str().expect("utf-8 temp dir");
        std::iter::once("linkicc".to_string())
            .chain(tail.iter().map(|s| s.replace("$DIR", dir).replace("$OUT", out)))
            .collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Runs both tools on `tail` and asserts that they agree on everything observable.
fn check(fx: &Fixture, tail: &[&str]) {
    let argv = fx.argv(tail);
    let out = fx.out();

    let _ = std::fs::remove_file(&out);
    let (c_rc, c_out, c_err) = c_run(&argv);
    let c_file = read_opt(&out);
    let _ = std::fs::remove_file(&out);

    let (r_rc, r_out, r_err) = rust_run(&argv);
    let r_file = read_opt(&out);
    let _ = std::fs::remove_file(&out);

    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    assert_eq!(r_rc, c_rc, "exit status for {tail:?}");
    assert_eq!(text(&r_out), text(&c_out), "stdout for {tail:?}");
    assert_eq!(text(&r_err), text(&c_err), "stderr for {tail:?}");
    assert_eq!(r_file.is_some(), c_file.is_some(), "output file written for {tail:?}");
    if let (Some(r), Some(c)) = (&r_file, &c_file) {
        assert_eq!(r.len(), c.len(), "device link size for {tail:?}");
        assert!(r == c, "device link bytes differ for {tail:?}");
    }
}

#[test]
fn help_and_usage_match_c() {
    let fx = Fixture::new("help");
    for tail in [
        vec![],
        vec!["-h"],
        vec!["--help"],
        vec!["-h", "-Z"],
        vec!["-h9", "*sRGB"],
        vec!["-"],
        vec!["-x", "--help", "*sRGB"],
    ] {
        check(&fx, &tail);
    }
}

#[test]
fn stock_profile_devicelinks_match_c() {
    let fx = Fixture::new("stock");
    let cases: Vec<Vec<&str>> = vec![
        vec!["-o", "$OUT", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-x", "*sRGB", "*Lab"],
        vec!["-o", "$OUT", "-x", "*XYZ", "*sRGB"],
        vec!["-o", "$OUT", "-t1", "-x", "*Lab", "*Lab"],
        vec!["-o", "$OUT", "-t0", "-b", "*sRGB", "*Lab2"],
        vec!["-o", "$OUT", "-t2", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-t3", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-c0", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-c2", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-n", "17", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-n17", "-c1", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-r", "2.1", "*sRGB", "*Lab2"],
        vec!["-o", "$OUT", "-r4.2", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-r5.0", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-r1.0", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-8", "-l", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-a0.5", "-t3", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-a", "0", "-t3", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-d", "Desc text", "-y", "Copy text", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-d", "", "*Lab4", "*Lab4"],
        vec!["-o", "$OUT", "-x", "*Gray22", "*Lab4"],
        vec!["-o", "$OUT", "-x", "*Gray30", "*Lab4"],
        vec!["-o", "$OUT", "*LabD65", "*LabD65"],
        vec!["-o", "$OUT", "*oklab", "*Lab4"],
        vec!["-o", "$OUT", "*Lin2222", "*Lin2222"],
        vec!["-o", "$OUT", "*srgb", "*SRGB"],
        vec!["-o", "$OUT", "-v2", "-x", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-t9", "*sRGB", "*Lab4"],
        // `-t -1` is left out: lcms-core prints the intent unsigned ('4294967295') where C's '%d' prints '-1'. The
        // message is signalled inside intents/link.rs, outside this unit. See port/progress/linkicc-bin.md.
        vec!["-o", "$OUT", "-t", "1", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "$DIR/rgb.icc", "$DIR/rgb.icc"],
        vec!["-o", "$OUT", "-x", "$DIR/rgb.icc", "*Lab4"],
    ];
    for tail in &cases {
        check(&fx, tail);
    }
}

#[test]
fn option_parsing_matches_c() {
    let fx = Fixture::new("parse");
    let cases: Vec<Vec<&str>> = vec![
        vec!["-xo$OUT", "*sRGB", "*Lab4"],
        vec!["-ld", "dsc", "-o$OUT", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "--", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "*sRGB", "-x", "*Lab4"],
        vec!["-o", "$OUT", "*sRGB", "*Lab4", "-x"],
        vec!["-o"],
        vec!["-d"],
        vec!["-Z"],
        vec!["-a", "1.5"],
        vec!["-a", "-0.1"],
        vec!["-a", "nan"],
        vec!["-c9"],
        vec!["-c", "-1"],
        vec!["-c0", "-n33"],
        vec!["-n33", "-c0"],
        vec!["-k", "500"],
        vec!["-k", "-1"],
        vec!["-v9"],
        vec!["-v", "-1"],
        vec!["--foo"],
        vec!["--help", "-Z"],
        vec!["-x", "$DIR/missing.icc"],
        vec!["-o", "$DIR/nodir/x.icc", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "$DIR/garbage.icc", "*Lab4"],
    ];
    for tail in &cases {
        check(&fx, tail);
    }
}

#[test]
fn verbose_profile_information_matches_c() {
    let fx = Fixture::new("verbose");
    for tail in [
        vec!["-v1", "-o", "$OUT", "*sRGB", "*Lab4"],
        vec!["-v2", "-o", "$OUT", "$DIR/rgb.icc", "*Lab4"],
        vec!["-v3", "-o", "$OUT", "$DIR/cmyk.icc", "*Lab4"],
        vec!["-v3", "-o", "$OUT", "$DIR/cmyk_in.icc", "$DIR/cmyk.icc"],
        vec!["-v0", "-o", "$OUT", "*sRGB", "*Lab4"],
    ] {
        check(&fx, &tail);
    }
}

#[test]
fn ink_limiting_matches_c() {
    let fx = Fixture::new("ink");
    for tail in [
        // A Lab ending makes the ink-limiting device link NULL, and the transform fails.
        vec!["-o", "$OUT", "-k", "250", "$DIR/cmyk.icc", "*Lab4"],
        vec!["-o", "$OUT", "-k", "250", "$DIR/cmyk.icc", "$DIR/cmyk.icc"],
        vec!["-o", "$OUT", "-k", "250", "*Lin2222"],
        vec!["-o", "$OUT", "-k", "400", "*Lin2222"],
        vec!["-o", "$OUT", "-k", "0", "*Lin2222"],
        vec!["-o", "$OUT", "-k", "0", "*sRGB", "*Lab4"],
        vec!["-o", "$OUT", "-k", "99.5", "-x", "*Lin2222", "*Lin2222"],
    ] {
        check(&fx, &tail);
    }
}

#[test]
fn profile_count_limits_match_c() {
    let fx = Fixture::new("count");
    let mut many: Vec<&str> = vec!["-o", "$OUT"];
    many.extend(std::iter::repeat("*sRGB").take(256));
    check(&fx, &many);

    // 255 profiles plus an ink-limiting device link is 256, which the transform rejects.
    let mut ink: Vec<&str> = vec!["-o", "$OUT", "-k", "250"];
    ink.extend(std::iter::repeat("*Lin2222").take(255));
    check(&fx, &ink);
}

#[test]
fn saved_device_link_bytes_match_c() {
    let fx = Fixture::new("saved");
    // A small chain with several options set, so the saved header, tags and version all carry them.
    check(
        &fx,
        &["-o", "$OUT", "-x", "-t1", "-c0", "-d", "Saved", "-y", "Saved copyright", "$DIR/cmyk.icc", "*Lab4"],
    );
    check(&fx, &["-o", "$OUT", "-r", "2.1", "-t2", "-8", "*sRGB", "*Lab2"]);
    check(&fx, &["-o", "$OUT", "-b", "-a", "0.25", "-t3", "*sRGB", "*Lab4"]);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Random numeric switch arguments, including the odd ones atof and atoi accept or reject.
    #[test]
    fn numeric_switches_match_c(
        s1 in 0usize..6,
        v1 in 0usize..15,
        s2 in 0usize..6,
        v2 in 0usize..15,
    ) {
        // `-n` is left out: values such as 250 make grids of hundreds of points per axis. Grid counts are covered by
        // the fixed cases in `option_parsing_matches_c` and `stock_profile_devicelinks_match_c`.
        let switches = ["-a", "-c", "-k", "-r", "-t", "-v"];
        let values = [
            "0", "1", "0.5", "2", "3", "-1", "4.3", "2.1", "400", "250", "1e2", "abc", "2.2x", "nan", "inf",
        ];
        // Negative intents are left out, see `option_parsing`: the intent's message text differs (lcms-core).
        prop_assume!(!(switches[s1] == "-t" && values[v1] == "-1"));
        prop_assume!(!(switches[s2] == "-t" && values[v2] == "-1"));
        // `-r` values whose `floor(v * 100 + 0.5)` is out of u32 range hit UB in C's cmsSetProfileVersion
        // ((cmsUInt32Number) cast of a negative/NaN/inf double): x86-64 wraps and fails, arm64 saturates like Rust.
        // PLAN D9 keeps UB inputs out of the differential corpus; see DIVERGENCES.md (io0-version).
        let ub_version = |s: usize, v: usize| switches[s] == "-r" && matches!(values[v], "-1" | "nan" | "inf");
        prop_assume!(!ub_version(s1, v1) && !ub_version(s2, v2));
        let fx = Fixture::new(&format!("prop_{s1}_{v1}_{s2}_{v2}"));
        let tail = [
            "-o", "$OUT", switches[s1], values[v1], switches[s2], values[v2], "*sRGB", "*Lab4",
        ];
        check(&fx, &tail);
    }
}
