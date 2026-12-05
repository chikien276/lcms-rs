//! Differential tests for unit transicc-bin (`lcms_std::cli::transicc::run`) against `utils/transicc/transicc.c`, through
//! `c/shim_transicc_bin.c`. Each case runs the tool's own `main` on the C side and the Rust tool on the same argv and
//! stdin. It compares the exit status, the stdout and stderr bytes, and for the CGATS cases the bytes of the output
//! table.
//!
//! The C tool keeps its state in process globals, and so do the capture buffers, so every C run takes `C_LOCK`. The
//! Rust run is stateless. Its stdin is not a terminal, as in the C shim, so no prompts are written on either side.
//!
//! Cases that reach a C library log line (for example a profile that does not open) are not used here, because the
//! library messages are the same text only when the failure is the tool's own.
use core::ffi::c_char;
use lcms_core::context::Context;
use lcms_core::io::FixedClock;
use lcms_core::named::NamedColorList;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::DateTime;
use lcms_diff as _;
use lcms_std::cli::transicc::run::run;
use proptest::prelude::*;
use std::ffi::CString;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, OnceLock};

extern "C" {
    // c/shim_transicc_bin.c
    fn tbin_run(argc: i32, argv: *mut *mut c_char, input: *const u8, len: u32) -> i32;
    fn tbin_captured_out(dst: *mut c_char, cap: usize) -> usize;
    fn tbin_captured_err(dst: *mut c_char, cap: usize) -> usize;
}

static C_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const CAP: usize = 1 << 16;

/// Runs the C tool on `argv` (with `argv[0]` the program name) and `input` as its stdin. Returns the status and the
/// captured stdout and stderr.
fn c_run(argv: &[String], input: &[u8]) -> (i32, Vec<u8>, Vec<u8>) {
    let _g = lock();
    let cs: Vec<CString> = argv.iter().map(|a| CString::new(a.as_bytes()).expect("no NUL")).collect();
    let mut ptrs: Vec<*mut c_char> = cs.iter().map(|c| c.as_ptr() as *mut c_char).collect();
    ptrs.push(core::ptr::null_mut());
    let rc = unsafe { tbin_run(argv.len() as i32, ptrs.as_mut_ptr(), input.as_ptr(), input.len() as u32) };

    let mut out = vec![0u8; CAP];
    let mut err = vec![0u8; CAP];
    let n = unsafe { tbin_captured_out(out.as_mut_ptr() as *mut c_char, CAP) };
    let m = unsafe { tbin_captured_err(err.as_mut_ptr() as *mut c_char, CAP) };
    out.truncate(n.min(CAP - 1));
    err.truncate(m.min(CAP - 1));
    (rc, out, err)
}

/// Runs the Rust tool on `argv` with `input` as stdin. The terminal flag is off, as in the C shim.
fn rust_run(argv: &[String], input: &[u8]) -> (i32, Vec<u8>, Vec<u8>) {
    let mut out = Vec::new();
    let mut err = Vec::new();
    let mut src: &[u8] = input;
    let rc = run(argv, &mut src, false, &mut out, &mut err);
    (rc, out, err)
}

fn args(a: &[&str]) -> Vec<String> {
    std::iter::once("transicc").chain(a.iter().copied()).map(String::from).collect()
}

/// Both sides on the same argv and stdin. Every stream and the status must match byte for byte.
fn assert_same(a: &[&str], input: &[u8]) {
    let argv = args(a);
    let (crc, cout, cerr) = c_run(&argv, input);
    let (rrc, rout, rerr) = rust_run(&argv, input);
    assert_eq!(rrc, crc, "exit status for {:?}", a);
    assert_eq!(String::from_utf8_lossy(&rout), String::from_utf8_lossy(&cout), "stdout for {:?}", a);
    assert_eq!(String::from_utf8_lossy(&rerr), String::from_utf8_lossy(&cerr), "stderr for {:?}", a);
}

/// A named-color profile with three colors, `red`, `green` and `blue`, and the prefix `Pre-` and suffix `-Suf`. The
/// file is written once per test run, and its path is returned.
/// The tests run in parallel, so the file is written under a `OnceLock`: rewriting it while another test reads it
/// would let that reader see a truncated file.
fn named_color_profile_path() -> String {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(write_named_color_profile).clone()
}

fn write_named_color_profile() -> String {
    let ctx = Context::default();
    let clock = FixedClock(DateTime::default());
    let mut p = Profile::placeholder_with_clock(&ctx, &clock);
    p.set_device_class(ProfileClassSig::NAMED_COLOR);
    p.set_color_space(ColorSpaceSig::RGB);
    p.set_pcs(ColorSpaceSig::LAB);
    let mut list = NamedColorList::alloc(3, 3, b"Pre-", b"-Suf").expect("list");
    for (i, name) in [&b"red"[..], b"green", b"blue"].iter().enumerate() {
        let dev = [0x1000u16 * (i as u16 + 1), 0x2000, 0x3000];
        let pcs = [0x6000u16, 0x8000, 0x9000];
        assert!(list.append(Some(name), Some(&pcs), Some(&dev)));
    }
    p.write_tag(TagSig::NAMED_COLOR2, Some(TagValue::NamedColors(list))).expect("write tag");
    let bytes = p.save_to_vec(&clock).expect("save");
    let path = format!("{}/transicc_bin_named.icc", env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(&path, bytes).expect("write named profile");
    path
}

const RGB_CGATS: &str = "CGATS.17\n\
ORIGINATOR \"test\"\n\
NUMBER_OF_FIELDS 4\n\
NUMBER_OF_SETS 4\n\
BEGIN_DATA_FORMAT\n\
SAMPLE_ID RGB_R RGB_G RGB_B\n\
END_DATA_FORMAT\n\
BEGIN_DATA\n\
A1 0 0 0\n\
A2 128 64 255\n\
A3 255 255 255\n\
A4 10 200 30\n\
END_DATA\n";

const LAB_CGATS: &str = "CGATS.17\n\
NUMBER_OF_FIELDS 4\n\
NUMBER_OF_SETS 3\n\
BEGIN_DATA_FORMAT\n\
SAMPLE_ID LAB_L LAB_A LAB_B\n\
END_DATA_FORMAT\n\
BEGIN_DATA\n\
B1 50 10 -20\n\
B2 100 0 0\n\
B3 12.5 -80 60\n\
END_DATA\n";

const NAMED_CGATS: &str = "CGATS.17\n\
NUMBER_OF_FIELDS 1\n\
NUMBER_OF_SETS 2\n\
BEGIN_DATA_FORMAT\n\
SAMPLE_ID\n\
END_DATA_FORMAT\n\
BEGIN_DATA\n\
blue\n\
red\n\
END_DATA\n";

/// Writes `text` to a file under the test's own name, and returns the path.
fn write_input(name: &str, text: &str) -> String {
    let path = format!("{}/transicc_bin_in_{}.cgats", env!("CARGO_TARGET_TMPDIR"), name);
    std::fs::write(&path, text).expect("write cgats input");
    path
}

/// Runs the C tool and the Rust tool on a CGATS conversion. Each writes its own output file, which is compared byte for
/// byte with the other. `flags` are the options before the input path. `extra` are more operands after the output.
fn assert_cgats_same(name: &str, flags: &[&str], input_text: &str, extra: &[&str]) {
    let input = write_input(name, input_text);
    let out_c = PathBuf::from(format!("{}/transicc_bin_c_{}.cgats", env!("CARGO_TARGET_TMPDIR"), name));
    let out_r = PathBuf::from(format!("{}/transicc_bin_r_{}.cgats", env!("CARGO_TARGET_TMPDIR"), name));
    let _ = std::fs::remove_file(&out_c);
    let _ = std::fs::remove_file(&out_r);

    let mk = |out: &PathBuf| -> Vec<String> {
        let mut v: Vec<&str> = flags.to_vec();
        v.push(&input);
        let o = out.to_string_lossy().into_owned();
        let mut argv = args(&v);
        argv.push(o);
        argv.extend(extra.iter().map(|s| s.to_string()));
        argv
    };

    let (crc, cout, cerr) = {
        let argv = mk(&out_c);
        c_run(&argv, b"")
    };
    let (rrc, rout, rerr) = {
        let argv = mk(&out_r);
        rust_run(&argv, b"")
    };

    assert_eq!(rrc, crc, "exit status for {} {:?}", name, flags);
    assert_eq!(rout, cout, "stdout for {}", name);
    assert_eq!(rerr, cerr, "stderr for {}", name);

    let c_file = std::fs::read(&out_c).ok();
    let r_file = std::fs::read(&out_r).ok();
    assert_eq!(r_file, c_file, "output table bytes for {}", name);
}

// ---- switches, help and the main loop ----------------------------------------------------------------------------

#[test]
fn no_arguments_prints_banner_and_help() {
    assert_same(&[], b"");
}

#[test]
fn help_switch_prints_help() {
    assert_same(&["--help"], b"");
}

#[test]
fn unknown_switch_is_fatal() {
    assert_same(&["-Z"], b"");
}

#[test]
fn bad_verbosity_and_precalc_are_fatal() {
    assert_same(&["-v9", "-i*sRGB", "-o*sRGB"], b"");
    assert_same(&["-c9", "-i*sRGB", "-o*sRGB"], b"");
    assert_same(&["-m9", "-i*sRGB", "-o*sRGB"], b"");
}

#[test]
fn identity_float_stdin() {
    assert_same(&["-i*sRGB", "-o*sRGB"], b"0.1 0.5 0.9\n0 0 0\n1 1 1\n");
}

#[test]
fn terse_float_stdin() {
    assert_same(&["-n", "-i*sRGB", "-o*Lab"], b"0.2 0.4 0.6\n0.9 0.1 0.5\n");
}

#[test]
fn pcs_dump_with_verbose_two() {
    assert_same(&["-v2", "-i*sRGB", "-o*Lab"], b"0.2 0.4 0.6\n0.9 0.1 0.5\n");
}

#[test]
fn verbose_zero_drops_channel_names() {
    assert_same(&["-v0", "-i*sRGB", "-o*XYZ"], b"0.25 0.5 0.75\n");
}

#[test]
fn bounded_quantized_lab_to_rgb() {
    assert_same(&["-s", "-q", "-i*Lab", "-o*sRGB"], b"50 200 -300\n100 0 0\n-5 10 10\n");
}

#[test]
fn unbounded_float_gray_output() {
    assert_same(&["-i*sRGB", "-o*Gray22"], b"0.3 0.3 0.3\n0.9 0.8 0.7\n");
}

#[test]
fn encoded_hex_sixteen_bit() {
    assert_same(&["-e", "-x", "-w", "-n", "-i*sRGB", "-o*Lab"], b"0.1 0.2 0.3\n0.7 0.8 0.9\n");
}

#[test]
fn encoded_eight_bit_decimal_and_hex() {
    assert_same(&["-e", "-i*sRGB", "-o*sRGB"], b"0.1 0.2 0.3\n1 0 0.5\n");
    assert_same(&["-e", "-x", "-i*sRGB", "-o*sRGB", "-v2"], b"0.1 0.2 0.3\n");
}

#[test]
fn encoded_with_pcs_lines() {
    assert_same(&["-e", "-w", "-v2", "-i*sRGB", "-o*Lab"], b"0.5 0.5 0.5\n");
}

#[test]
fn precalc_modes_and_intents() {
    assert_same(&["-c0", "-i*sRGB", "-o*Lab"], b"0.4 0.4 0.4\n");
    assert_same(&["-c2", "-i*sRGB", "-o*Lab", "-t1"], b"0.4 0.4 0.4\n");
    assert_same(&["-c3", "-i*sRGB", "-o*Lab", "-t3"], b"0.4 0.4 0.4\n");
}

#[test]
fn black_point_compensation_and_adaptation() {
    assert_same(&["-b", "-i*sRGB", "-o*Lab"], b"0.2 0.6 0.1\n");
    assert_same(&["-d0.5", "-t3", "-i*sRGB", "-o*Lab"], b"0.2 0.6 0.1\n");
}

#[test]
fn quit_token_ends_the_run() {
    assert_same(&["-i*sRGB", "-o*sRGB"], b"0.1 0.2 0.3\nq\n0.4 0.4 0.4\n");
    assert_same(&["-i*sRGB", "-o*sRGB"], b"0.1 0.2 0.3\nQuit 0 0 0\n");
}

#[test]
fn partial_pixel_ends_the_run_quietly() {
    assert_same(&["-i*sRGB", "-o*Lab"], b"0.1 0.2\n");
    assert_same(&["-i*sRGB", "-o*Lab"], b"0.1 0.2 0.3 0.4");
}

#[test]
fn non_numeric_token_reads_as_zero() {
    assert_same(&["-i*sRGB", "-o*sRGB"], b"abc 0.5x 1e-1\n");
}

#[test]
fn token_longer_than_the_scan_width() {
    let mut long = String::from("0.");
    long.extend(std::iter::repeat('0').take(4100));
    long.push_str(" 0.5 0.5\n");
    assert_same(&["-i*sRGB", "-o*sRGB"], long.as_bytes());
}

#[test]
fn verbose_three_profile_report() {
    assert_same(&["-v3", "-i*sRGB", "-o*Lab"], b"0.5 0.5 0.5\n");
}

#[test]
fn proofing_and_gamut_check() {
    assert_same(&["-p*Lab", "-m1", "-g", "-i*sRGB", "-o*sRGB"], b"0.2 0.6 0.9\n");
    assert_same(&["-g", "-i*sRGB", "-o*sRGB"], b"0.2 0.6 0.9\n");
}

#[test]
fn device_link_rejected_without_l() {
    assert_same(&["-i*sRGB", "-o*sRGB", "-l*sRGB"], b"");
}

#[test]
fn operands_over_two_are_fatal_after_the_input_loads() {
    assert_cgats_same("too_many", &["-i*sRGB", "-o*Lab"], RGB_CGATS, &["extra.cgats"]);
}

#[test]
fn missing_cgats_input_is_fatal() {
    assert_same(&["-i*sRGB", "-o*sRGB", "/no/such/dir/input.cgats"], b"");
}

#[test]
fn named_color_index_from_stdin() {
    let named = named_color_profile_path();
    assert_same(&["-i", &named, "-o*Lab"], b"1\n");
    assert_same(&["-i", &named, "-o*Lab", "-v2"], b"0\n2\n");
    assert_same(&["-i", &named, "-o*Lab", "-e", "-x"], b"1\n");
}

#[test]
fn named_color_index_out_of_range_is_fatal() {
    let named = named_color_profile_path();
    assert_same(&["-i", &named, "-o*Lab"], b"9\n");
}

#[test]
fn named_color_index_quit() {
    let named = named_color_profile_path();
    assert_same(&["-i", &named, "-o*Lab"], b"q\n");
}

// ---- CGATS files ------------------------------------------------------------------------------------------------

#[test]
fn cgats_rgb_to_lab() {
    assert_cgats_same("rgb_lab", &["-i*sRGB", "-o*Lab"], RGB_CGATS, &[]);
}

#[test]
fn cgats_quantized_output() {
    assert_cgats_same("rgb_lab_q", &["-q", "-i*sRGB", "-o*Lab"], RGB_CGATS, &[]);
}

#[test]
fn cgats_lab_to_rgb_bounded() {
    assert_cgats_same("lab_rgb_s", &["-s", "-i*Lab", "-o*sRGB"], LAB_CGATS, &[]);
}

#[test]
fn cgats_rgb_to_gray() {
    assert_cgats_same("rgb_gray", &["-i*sRGB", "-o*Gray22"], RGB_CGATS, &[]);
}

#[test]
fn cgats_named_color_input() {
    let named = named_color_profile_path();
    assert_cgats_same("named_lab", &["-i", &named, "-o*Lab"], NAMED_CGATS, &[]);
}

#[test]
fn cgats_input_without_sample_id_is_fatal() {
    let text = "CGATS.17\nNUMBER_OF_FIELDS 2\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\nRGB_R RGB_G\nEND_DATA_FORMAT\nBEGIN_DATA\n0 0\nEND_DATA\n";
    assert_cgats_same("no_sample_id", &["-i*sRGB", "-o*Lab"], text, &[]);
}

// ---- random stdin ------------------------------------------------------------------------------------------------

/// Option sets for the random stdin cases. Each one exercises a different output path of the tool.
const OPTION_SETS: &[&[&str]] = &[
    &["-i*sRGB", "-o*Lab"],
    &["-i*sRGB", "-o*XYZ", "-v0"],
    &["-s", "-i*Lab", "-o*sRGB"],
    &["-q", "-i*sRGB", "-o*Gray22"],
    &["-e", "-x", "-w", "-v2", "-i*sRGB", "-o*Lab"],
    &["-e", "-n", "-i*sRGB", "-o*sRGB", "-b"],
    &["-c2", "-i*sRGB", "-o*Lab", "-t1"],
    &["-d0.5", "-t3", "-i*sRGB", "-o*Lab"],
];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    /// Random values, one or more per line, with the output path chosen from `OPTION_SETS`. Each value is written with
    /// six decimals, so both parsers read the same double.
    #[test]
    fn random_stdin_matches_c(
        set in 0usize..OPTION_SETS.len(),
        values in prop::collection::vec(-0.5f64..1.5, 1..24),
    ) {
        let mut text = String::new();
        for (i, v) in values.iter().enumerate() {
            text.push_str(&format!("{:.6}", v));
            text.push(if i % 3 == 2 { '\n' } else { ' ' });
        }
        assert_same(OPTION_SETS[set], text.as_bytes());
    }
}
