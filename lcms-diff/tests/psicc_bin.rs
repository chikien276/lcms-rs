//! Differential tests for unit psicc-bin (`lcms_std::cli::psicc::run`) against `utils/psicc/psicc.c`, compiled through
//! `c/shim_psicc.c`. Each case runs the C `main` and the Rust tool on the same argv with the same fixed clock, and
//! compares the exit status, stdout and stderr bytes, and the bytes of the output file when one is named.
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
use lcms_std::cli::psicc::run;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

extern "C" {
    // c/shim_psicc.c
    fn tzset();
    fn ref_psicc_run(argc: i32, argv: *mut *mut c_char) -> i32;
    fn ref_psicc_stdout(dst: *mut c_char, cap: usize) -> usize;
    // c/shim_utils_common.c
    fn ref_captured_err(dst: *mut c_char, cap: usize) -> usize;
}

static C_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const CAP: usize = 1 << 20;

fn fixed_clock() -> FixedClock {
    FixedClock(unix_to_datetime(FIXED_TIME_DEFAULT).expect("in range"))
}

fn c_run(argv: &[String]) -> (i32, Vec<u8>, Vec<u8>) {
    let _g = lock();
    // ctime() in the CRD header is local time; the Rust port writes UTC.
    std::env::set_var("TZ", "UTC");
    unsafe { tzset() };
    let cs: Vec<CString> = argv.iter().map(|a| CString::new(a.as_bytes()).expect("no NUL")).collect();
    let mut ptrs: Vec<*mut c_char> = cs.iter().map(|c| c.as_ptr() as *mut c_char).collect();
    ptrs.push(core::ptr::null_mut());
    let rc = unsafe { ref_psicc_run(argv.len() as i32, ptrs.as_mut_ptr()) };
    let mut out = vec![0u8; CAP];
    let mut err = vec![0u8; 1 << 16];
    let n = unsafe { ref_psicc_stdout(out.as_mut_ptr() as *mut c_char, CAP) };
    let m = unsafe { ref_captured_err(err.as_mut_ptr() as *mut c_char, 1 << 16) };
    out.truncate(n.min(CAP));
    err.truncate(m.min((1 << 16) - 1));
    (rc, out, err)
}

fn rust_run(argv: &[String]) -> (i32, Vec<u8>, Vec<u8>) {
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let rc = run(argv, &fixed_clock(), &mut out, &mut err);
    (rc, out, err)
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

struct Fixture {
    dir: PathBuf,
}

impl Fixture {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("lcms_psicc_{}_{}", std::process::id(), tag));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("cmyk.icc"), cmyk_profile(1.0, ProfileClassSig::OUTPUT)).unwrap();
        std::fs::write(dir.join("rgb.icc"), srgb_profile()).unwrap();
        std::fs::write(dir.join("garbage.icc"), "this is not an ICC profile ".repeat(8)).unwrap();
        Self { dir }
    }

    fn out(&self) -> PathBuf {
        self.dir.join("out.ps")
    }

    fn argv(&self, tail: &[&str]) -> Vec<String> {
        let dir = self.dir.to_str().expect("utf-8 temp dir");
        let out = self.out();
        let out = out.to_str().expect("utf-8 temp dir");
        std::iter::once("psicc".to_string())
            .chain(tail.iter().map(|s| s.replace("$DIR", dir).replace("$OUT", out)))
            .collect()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn check(fx: &Fixture, tail: &[&str]) {
    let argv = fx.argv(tail);
    let out = fx.out();
    let _ = std::fs::remove_file(&out);
    let (c_rc, c_out, c_err) = c_run(&argv);
    let c_file = std::fs::read(&out).ok();
    let _ = std::fs::remove_file(&out);
    let (r_rc, r_out, r_err) = rust_run(&argv);
    let r_file = std::fs::read(&out).ok();
    let _ = std::fs::remove_file(&out);

    let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
    assert_eq!(r_rc, c_rc, "exit status for {tail:?}");
    assert!(r_out == c_out, "stdout for {tail:?}\nrust: {}\nc: {}", text(&r_out), text(&c_out));
    assert_eq!(text(&r_err), text(&c_err), "stderr for {tail:?}");
    assert_eq!(r_file.is_some(), c_file.is_some(), "output file written for {tail:?}");
    assert!(r_file == c_file, "output file bytes differ for {tail:?}");
}

#[test]
fn help_and_usage_match_c() {
    let fx = Fixture::new("help");
    for tail in [vec![], vec!["--help"], vec!["-b"], vec!["-i*sRGB", "a", "b"], vec!["-"], vec!["-Z"], vec!["--foo"], vec!["-i"]] {
        check(&fx, &tail);
    }
}

#[test]
fn option_errors_match_c() {
    let fx = Fixture::new("opts");
    for tail in [
        vec!["-c9", "-o*sRGB"],
        vec!["-c", "-1"],
        vec!["-c0", "-n33", "-o*sRGB"],
        vec!["-n33", "-c0", "-o*sRGB"],
        vec!["-o$DIR/missing.icc"],
        vec!["-i$DIR/missing.icc"],
        vec!["-i$DIR/garbage.icc", "-o$DIR/garbage.icc"],
    ] {
        check(&fx, &tail);
    }
}

#[test]
fn csa_matches_c() {
    let fx = Fixture::new("csa");
    for tail in [
        vec!["-i*sRGB"],
        vec!["-i*Lab4"],
        vec!["-i*Lab2", "-t1"],
        vec!["-i*Gray22"],
        vec!["-i*XYZ"],
        vec!["-i$DIR/rgb.icc", "-t3"],
        vec!["-i$DIR/cmyk.icc"],
        vec!["-i$DIR/cmyk.icc", "-t2", "$OUT"],
        vec!["-I", "*sRGB", "-t9"],
        vec!["-I", "*sRGB", "-t-3"],
    ] {
        check(&fx, &tail);
    }
}

#[test]
fn crd_matches_c() {
    let fx = Fixture::new("crd");
    for tail in [
        vec!["-o*sRGB"],
        vec!["-o*sRGB", "-b"],
        vec!["-o*sRGB", "-u"],
        vec!["-o*sRGB", "-t1", "-b", "-u"],
        vec!["-o*sRGB", "-t3"],
        vec!["-o*sRGB", "-c0"],
        vec!["-o*sRGB", "-c2"],
        vec!["-o*sRGB", "-n", "9"],
        vec!["-o*sRGB", "-n9", "-c1"],
        vec!["-o*Lab4"],
        vec!["-o*Gray22"],
        vec!["-o$DIR/rgb.icc", "-t2"],
        vec!["-o$DIR/cmyk.icc"],
        vec!["-o$DIR/cmyk.icc", "-t1", "-b", "$OUT"],
        vec!["-o", "*sRGB", "-O*Lab4"],
    ] {
        check(&fx, &tail);
    }
}

#[test]
fn csa_and_crd_together_match_c() {
    let fx = Fixture::new("both");
    for tail in [
        vec!["-i*sRGB", "-o*Lab4"],
        vec!["-i$DIR/cmyk.icc", "-o$DIR/cmyk.icc", "-t1", "-b", "$OUT"],
        vec!["-i*sRGB", "-o$DIR/missing.icc"],
        vec!["-i$DIR/missing.icc", "-o*sRGB"],
    ] {
        check(&fx, &tail);
    }
}
