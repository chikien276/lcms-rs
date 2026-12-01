//! Differential tests for unit samples-tools (`lcms_std::samples`) against the C samples in `utils/samples/`
//! (compiled through c/shim_samples.c, with main() renamed and the same bodies run on memory profiles):
//! roundtrip (VecDist and the statistics loop), mktiff8 (the Lab TIFF8 link profile bytes), vericc (version set and
//! save), the wtpt numeric path and text, and the `--r` argument parsing (libc atof).
use core::ffi::c_char;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};

use lcms_core::cfmt::{fmt_g, format_f64, Spec};
use lcms_core::context::Context;
use lcms_core::io::codec::unix_to_datetime;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::types::CieXyz;
use lcms_core::virt::rgb::create_srgb_profile_with_clock;
use lcms_diff::cmp::bytes_eq;
use lcms_diff::FIXED_TIME_DEFAULT;
use lcms_std::samples::{
    create_tiff8_lab_link, format_white_point, parse_version_arg, roundtrip_over, roundtrip_transform,
    vec_dist, white_point_report, ShowFlags, VersionArg,
};
use lcms_diff::assert_bits_eq;
use proptest::prelude::*;

extern "C" {
    fn ref_vecdist(a: *const u8, b: *const u8) -> f64;
    fn ref_roundtrip_sample_stats(prof: *const u8, len: u32, rmax: i32, out: *mut f64) -> i32;
    fn ref_mktiff8_bytes(out: *mut u8, cap: u32, len: *mut u32) -> i32;
    fn ref_vericc_bytes(inp: *const u8, len: u32, version: f64, out: *mut u8, cap: u32, outlen: *mut u32) -> i32;
    fn ref_wtpt_numbers(x: f64, y: f64, z: f64, out: *mut f64);
    fn ref_fmt_double(fmt: *const c_char, v: f64, out: *mut c_char, cap: u32) -> i32;
    fn ref_atof(s: *const c_char) -> f64;
}

static C_LOCK: Mutex<()> = Mutex::new(());
fn lock() -> MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn clock() -> FixedClock {
    FixedClock(unix_to_datetime(FIXED_TIME_DEFAULT).expect("fixed time is a valid date"))
}

/// C printf of one double with the given conversion, e.g. `c_fmt("%3.1f", v)`.
fn c_fmt(fmt: &str, v: f64) -> String {
    let cf = CString::new(fmt).unwrap();
    let mut buf = vec![0u8; 1024];
    let n = unsafe { ref_fmt_double(cf.as_ptr(), v, buf.as_mut_ptr() as *mut c_char, buf.len() as u32) };
    assert!(n >= 0 && (n as usize) < buf.len(), "snprintf failed for {fmt}");
    String::from_utf8(buf[..n as usize].to_vec()).unwrap()
}

/// The sRGB built-in profile as bytes. Both sides load these same bytes.
fn srgb_bytes(ctx: &Context) -> Vec<u8> {
    let clk = clock();
    let p = create_srgb_profile_with_clock(ctx, &clk).unwrap();
    p.save_to_vec(&clk).unwrap()
}

// ------------------------------------------------------------------------------------------------------------------
// roundtrip

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    /// VecDist over arbitrary RGB8 pairs, bit for bit.
    #[test]
    fn vec_dist_matches_c(a in any::<[u8; 3]>(), b in any::<[u8; 3]>()) {
        let _g = lock();
        let rust = vec_dist(a, b);
        let c = unsafe { ref_vecdist(a.as_ptr(), b.as_ptr()) };
        prop_assert_eq!(rust.to_bits(), c.to_bits());
    }
}

fn check_roundtrip_stats(rmax: usize) {
    let _g = lock();
    let ctx = Context::new();
    let bytes = srgb_bytes(&ctx);
    let p = Profile::open_mem(&ctx, &bytes).unwrap();
    let xf = roundtrip_transform(&ctx, &p).unwrap();
    let triples = (0..rmax).flat_map(|r| {
        (0..256usize).flat_map(move |g| (0..256usize).map(move |b| [r as u8, g as u8, b as u8]))
    });
    let st = roundtrip_over(&xf, triples);
    let rust = [st.average(), st.max(), st.std()];
    let mut c = [0f64; 3];
    let ok = unsafe { ref_roundtrip_sample_stats(bytes.as_ptr(), bytes.len() as u32, rmax as i32, c.as_mut_ptr()) };
    assert_eq!(ok, 1, "C transform did not build");
    assert_bits_eq!(rust, c);
}

#[test]
fn roundtrip_stats_prefix_matches_c() {
    // 3 red planes: 196608 transforms on each side.
    check_roundtrip_stats(3);
}

#[test]
#[ignore = "exhaustive: full 256^3 sweep, nightly job"]
fn roundtrip_stats_full_sweep_matches_c() {
    check_roundtrip_stats(256);
}

// ------------------------------------------------------------------------------------------------------------------
// mktiff8

#[test]
fn mktiff8_profile_bytes_match_c() {
    let _g = lock();
    let ctx = Context::new();
    let clk = clock();
    let p = create_tiff8_lab_link(&ctx, &clk).unwrap();
    let rust = p.save_to_vec(&clk).unwrap();

    let mut out = vec![0u8; 1 << 16];
    let mut len = 0u32;
    let ok = unsafe { ref_mktiff8_bytes(out.as_mut_ptr(), out.len() as u32, &mut len) };
    assert_eq!(ok, 1, "C mktiff8 profile did not fit");
    out.truncate(len as usize);
    bytes_eq(&rust, &out).unwrap();
}

// ------------------------------------------------------------------------------------------------------------------
// vericc

/// Both sides must accept or reject the version together; accepted saves must be byte-identical.
fn check_vericc(version: f64) {
    let _g = lock();
    let ctx = Context::new();
    let bytes = srgb_bytes(&ctx);
    let mut p = Profile::open_mem(&ctx, &bytes).unwrap();
    p.set_version(version);
    let rust = p.save_to_vec(&clock());

    let mut out = vec![0u8; bytes.len() + 4096];
    let mut outlen = 0u32;
    let ok = unsafe {
        ref_vericc_bytes(bytes.as_ptr(), bytes.len() as u32, version, out.as_mut_ptr(), out.len() as u32, &mut outlen)
    };
    match rust {
        Ok(rust) => {
            assert_eq!(ok, 1, "Rust saved version {version} but C failed");
            out.truncate(outlen as usize);
            bytes_eq(&rust, &out).unwrap();
        }
        Err(e) => assert_eq!(ok, 0, "Rust rejected version {version} ({e}) but C saved it"),
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    /// Setting the version and saving gives the same bytes as C for any version in range.
    #[test]
    fn vericc_bytes_match_c(v in 0.0f64..10.0) {
        check_vericc(v);
    }
}

#[test]
fn vericc_common_versions_match_c() {
    for v in [2.1, 2.0, 3.4, 4.2, 4.3, 0.5, 9.99] {
        check_vericc(v);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(5_000))]

    /// The `--r` argument value equals libc `atof` of the text after `--r`, bit for bit.
    #[test]
    fn version_arg_matches_atof(s in "[0-9]{1,3}(\\.[0-9]{0,5})?[a-z ]{0,3}") {
        let _g = lock();
        let arg = format!("--r{}", s);
        let rust = match parse_version_arg(&arg) {
            VersionArg::Version(v) => v,
            other => panic!("expected a version for {arg:?}, got {other:?}"),
        };
        let cs = CString::new(s.as_str()).unwrap();
        let c = unsafe { ref_atof(cs.as_ptr()) };
        prop_assert_eq!(rust.to_bits(), c.to_bits());
    }
}

// ------------------------------------------------------------------------------------------------------------------
// wtpt

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20_000))]

    /// Lab, LCh and Ssens of ShowWhitePoint, bit for bit.
    #[test]
    fn wtpt_numbers_match_c(x in 0.001f64..2.0, y in 0.001f64..2.0, z in 0.001f64..2.0) {
        let _g = lock();
        let r = white_point_report(&CieXyz { X: x, Y: y, Z: z });
        let mut c = [0f64; 7];
        unsafe { ref_wtpt_numbers(x, y, z, c.as_mut_ptr()) };
        let rust = [r.lab.L, r.lab.a, r.lab.b, r.lch.L, r.lch.C, r.lch.h, r.sens];
        assert_bits_eq!(rust, c);
    }

    /// The printed text of ShowWhitePoint equals the C printf lines built from the same numbers.
    #[test]
    fn wtpt_text_matches_c(x in 0.001f64..2.0, y in 0.001f64..2.0, z in 0.001f64..2.0) {
        let _g = lock();
        let rust = format_white_point(&CieXyz { X: x, Y: y, Z: z }, ShowFlags { xyz: true, lab: true, lch: true });
        let mut c = [0f64; 7];
        unsafe { ref_wtpt_numbers(x, y, z, c.as_mut_ptr()) };
        let text = format!(
            "XYZ=({}, {}, {})\nLab=({}, {}, {})\nLCh=({}, {}, {})\nSens = {}\n",
            c_fmt("%3.1f", x), c_fmt("%3.1f", y), c_fmt("%3.1f", z),
            c_fmt("%3.3f", c[0]), c_fmt("%3.3f", c[1]), c_fmt("%3.3f", c[2]),
            c_fmt("%3.3f", c[3]), c_fmt("%3.3f", c[4]), c_fmt("%3.3f", c[5]),
            c_fmt("%f", c[6]),
        );
        prop_assert_eq!(rust, text);
    }
}

// ------------------------------------------------------------------------------------------------------------------
// %g of the roundtrip report

proptest! {
    #![proptest_config(ProptestConfig::with_cases(5_000))]

    #[test]
    fn report_g_format_matches_c(v in prop_oneof![Just(0.0f64), 0.0f64..1.0e6, 1.0e-9f64..1.0e-3]) {
        let _g = lock();
        prop_assert_eq!(fmt_g(v, 6), c_fmt("%g", v));
    }
}

#[test]
fn format_spec_helper_smoke() {
    // Guards the Spec construction used by the wtpt text path against drift in lcms-core.
    let s = format_f64(&Spec { width: 3, ..Spec::with_prec(1, b'f') }, 1.25);
    assert_eq!(s, c_fmt("%3.1f", 1.25));
}
