//! Differential tests for unit transicc-core-print (`lcms_std::cli::transicc`) against the static `HandleSwitches`,
//! `OpenTransforms`, `PrintFloatResults`, `PrintEncodedResults`, `PrintPCSFloat` and `PrintPCSEncoded` of
//! `utils/transicc/transicc.c`, compiled through `c/shim_transicc_print.c`.
//!
//! The C side is process-global (option globals, `Verbose`, the transforms, the capture buffers), so every test holds
//! `C_LOCK` for its whole run, and the helpers do not lock. Each case runs the same argv on both sides: first
//! `HandleSwitches`, then `OpenTransforms`, then the print functions on the same values. Stdout is compared
//! byte-for-byte. Fatal errors are compared with the exact `[transicc fatal error]: ...` text, and the C `exit` is
//! caught by a longjmp in the shim.
//!
//! The C library's own log lines (for example a missing profile file) go to the C capture buffer. They are not
//! compared, because the Rust side logs through its own sink. Only the status is compared for those cases.
use core::ffi::c_char;
use lcms_core::context::Context;
use lcms_core::io::FixedClock;
use lcms_core::named::NamedColorList;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::DateTime;
use lcms_diff as _;
use lcms_std::cli::common::FatalError;
use lcms_std::cli::support::CliCtx;
use lcms_std::cli::transicc::{
    handle_switches, open_transforms, OpenError, Options, Parsed, PixelInput, Session, Switches,
};
use proptest::prelude::*;
use std::collections::HashMap;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard, OnceLock};

extern "C" {
    // c/shim_transicc_print.c
    fn tpr_handle_switches(argc: i32, argv: *mut *mut c_char, state: *mut c_char, cap: usize) -> i32;
    fn tpr_operands(argc: i32, argv: *mut *mut c_char, state: *mut c_char, cap: usize);
    fn tpr_open_transforms(state: *mut c_char, cap: usize) -> i32;
    fn tpr_print_float(value: *const f64);
    fn tpr_print_encoded(encoded: *const u16);
    fn tpr_print_pcs_float(bytes: *const u8);
    fn tpr_print_pcs_encoded(bytes: *const u8);
    fn tpr_captured_out(dst: *mut c_char, cap: usize) -> usize;
    fn tpr_captured_err(dst: *mut c_char, cap: usize) -> usize;
}

static C_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const CAP: usize = 1 << 16;
const STATE_CAP: usize = 1 << 13;

/// The stdout and stderr text of the last C call.
fn captured() -> (Vec<u8>, Vec<u8>) {
    let mut out = vec![0u8; CAP];
    let mut err = vec![0u8; CAP];
    let n = unsafe { tpr_captured_out(out.as_mut_ptr() as *mut c_char, CAP) };
    let m = unsafe { tpr_captured_err(err.as_mut_ptr() as *mut c_char, CAP) };
    out.truncate(n.min(CAP - 1));
    err.truncate(m.min(CAP - 1));
    (out, err)
}

fn cstr_buf(cap: usize) -> Vec<c_char> {
    vec![0; cap]
}

fn buf_text(b: &[c_char]) -> String {
    let bytes: Vec<u8> = b.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    String::from_utf8(bytes).expect("state is ASCII")
}

/// Parses the `key=value` lines that the shim writes. A line without `=` is kept under its whole text.
fn parse_state(text: &str) -> HashMap<String, String> {
    text.lines().filter_map(|l| l.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))).collect()
}

/// Splits a string field of the shim, `1:text` (set) or `0:` (NULL).
fn name_field(v: &str) -> Option<String> {
    v.strip_prefix("1:").map(|s| s.to_string())
}

struct CHandle {
    status: i32,
    state: HashMap<String, String>,
    operands: Vec<String>,
    out: Vec<u8>,
    err: Vec<u8>,
}

/// C `HandleSwitches` on `args` (argv[0] included in `args`).
fn c_handle(args: &[&str]) -> CHandle {
    // transicc.c keeps pointers into argv (cInProf, cOutProf, ...) after HandleSwitches returns, and in a process argv
    // lives for the whole run. The strings are therefore leaked, not freed at the end of this call.
    let mut ptrs: Vec<*mut c_char> =
        args.iter().map(|a| CString::new(*a).expect("no NUL").into_raw()).collect();
    let mut state = cstr_buf(STATE_CAP);
    let status =
        unsafe { tpr_handle_switches(ptrs.len() as i32, ptrs.as_mut_ptr(), state.as_mut_ptr(), STATE_CAP) };
    // The operands are appended to the same text, after the switch state.
    unsafe { tpr_operands(ptrs.len() as i32, ptrs.as_mut_ptr(), state.as_mut_ptr(), STATE_CAP) };
    let full = buf_text(&state);
    let operands = full.lines().filter_map(|l| l.strip_prefix("operand=").map(|s| s.to_string())).collect();
    let (out, err) = captured();
    CHandle { status, state: parse_state(&full), operands, out, err }
}

struct COpen {
    status: i32,
    state: HashMap<String, String>,
    out: Vec<u8>,
    err: Vec<u8>,
}

/// C `OpenTransforms` after the last `c_handle`.
fn c_open() -> COpen {
    let mut state = cstr_buf(STATE_CAP);
    let status = unsafe { tpr_open_transforms(state.as_mut_ptr(), STATE_CAP) };
    let (out, err) = captured();
    COpen { status, state: parse_state(&buf_text(&state)), out, err }
}

fn f64_field(m: &HashMap<String, String>, k: &str) -> f64 {
    m[k].parse::<f64>().unwrap_or_else(|_| panic!("field {} = {:?}", k, m[k]))
}

fn same_f64(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
}

/// The C colorant field: `NULL`, or `count|name|name...`.
fn c_colorants(v: &str) -> Option<Vec<Vec<u8>>> {
    if v == "NULL" {
        return None;
    }
    let mut parts = v.split('|');
    let _count = parts.next();
    Some(parts.map(|s| s.as_bytes().to_vec()).collect())
}

/// `PrintPCSEncoded` is only used in 16-bit mode (transicc.c main), where its transforms write `u16` words. With float
/// output C writes doubles into a three-word array, so that comparison is not made.
fn check_pcs_encoded(s: &Session, p: PixelInput, bytes: &[u8; 128], args: &[&str]) {
    if s.options.is_float {
        return;
    }
    assert_eq!(c_print_pcs(bytes, true), rust_print_pcs(s, p, true), "pcs encoded {:?} {:?}", args, p);
}

/// Each `(argv, ...)` case compares the parse. Returns the session when both sides open the transforms.
fn check_handle(args: &[&str]) -> Option<(CliCtx, Switches)> {
    let c = c_handle(args);
    let cli = CliCtx::new("transicc");
    cli.set_verbose(1);
    let rust = handle_switches(&cli, &args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    match (c.status, rust) {
        (2, Ok(Parsed::Help)) => None,
        (1, Err(e)) => {
            assert_eq!(c.err, cli.fatal_line(&e.message).into_bytes(), "fatal text for {:?}", args);
            None
        }
        (0, Ok(Parsed::Run(sw))) => {
            compare_options(&c.state, &sw.options, &cli, args);
            assert_eq!(c.operands, sw.operands, "operands for {:?}", args);
            Some((cli, sw))
        }
        (cs, r) => panic!("handle status mismatch for {:?}: C status {}, Rust {:?}", args, cs, r),
    }
}

fn compare_options(s: &HashMap<String, String>, o: &Options, cli: &CliCtx, args: &[&str]) {
    let b = |k: &str| s[k] == "1";
    let ctx = || format!("{:?}", args);
    assert_eq!(s["verbose"].parse::<i32>().unwrap(), cli.verbose(), "verbose {}", ctx());
    assert_eq!(b("in_hexa"), o.in_hexa, "in_hexa {}", ctx());
    assert_eq!(b("gamut"), o.gamut_check, "gamut {}", ctx());
    assert_eq!(b("width16"), o.width16, "width16 {}", ctx());
    assert_eq!(b("bpc"), o.black_point_compensation, "bpc {}", ctx());
    assert_eq!(b("devicelink"), o.is_device_link, "devicelink {}", ctx());
    assert_eq!(b("quantize"), o.quantize, "quantize {}", ctx());
    assert_eq!(b("unbounded"), o.unbounded, "unbounded {}", ctx());
    assert_eq!(b("is_float"), o.is_float, "is_float {}", ctx());
    assert_eq!(s["intent"].parse::<u32>().unwrap(), o.intent, "intent {}", ctx());
    assert_eq!(s["proofing_intent"].parse::<i32>().unwrap(), o.proofing_intent as i32, "proofing {}", ctx());
    assert_eq!(s["precalc"].parse::<i32>().unwrap(), o.precalc, "precalc {}", ctx());
    assert_eq!(name_field(&s["in_prof"]), o.input_profile, "in_prof {}", ctx());
    assert_eq!(name_field(&s["out_prof"]), o.output_profile, "out_prof {}", ctx());
    assert_eq!(name_field(&s["proofing"]), o.proofing_profile, "proofing {}", ctx());
    assert_eq!(name_field(&s["include"]), o.include_part, "include {}", ctx());
    // C and the port both store only d >= 0, so a NaN argument leaves the state at its default of 1.0.
    let adapt = match o.adaptation_state {
        Some(d) if d >= 0.0 => d,
        _ => 1.0,
    };
    assert!(same_f64(f64_field(s, "adaptation"), adapt), "adaptation {}", ctx());
}

/// Opens the transforms on both sides for the handle result `(cli, sw)`. Returns the session on success.
fn check_open(args: &[&str], cli: &CliCtx, sw: &Switches) -> Option<Session> {
    let c = c_open();
    let ctx = Context::default();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let r = open_transforms(&ctx, cli, &sw.options, &mut out, &mut err);
    match (c.status, r) {
        (1, Ok(s)) => {
            assert_eq!(c.out, out, "open stdout for {:?}", args);
            compare_session(&c.state, &s, args);
            Some(s)
        }
        (0, Err(OpenError::Failed(_))) => {
            assert_eq!(c.out, out, "open stdout (failed) for {:?}", args);
            None
        }
        (2, Err(OpenError::Fatal(FatalError { message }))) => {
            assert_eq!(c.err, cli.fatal_line(&message).into_bytes(), "open fatal text for {:?}", args);
            assert_eq!(c.out, out, "open stdout (fatal) for {:?}", args);
            None
        }
        (cs, r) => panic!(
            "open status mismatch for {:?}: C status {}, Rust {:?}, C log {:?}",
            args,
            cs,
            r.map(|_| ()),
            String::from_utf8_lossy(&c.err)
        ),
    }
}

fn compare_session(s: &HashMap<String, String>, sess: &Session, args: &[&str]) {
    let ctx = || format!("{:?}", args);
    assert_eq!(s["in_fmt"].parse::<u32>().unwrap(), sess.main.input_format().0, "in_fmt {}", ctx());
    assert_eq!(s["out_fmt"].parse::<u32>().unwrap(), sess.main.output_format().0, "out_fmt {}", ctx());
    assert_eq!(s["input_space"].parse::<u32>().unwrap(), sess.input_space.0, "input_space {}", ctx());
    assert_eq!(s["output_space"].parse::<u32>().unwrap(), sess.output_space.0, "output_space {}", ctx());
    assert_eq!(s["input_named"] == "1", sess.input_named_color, "input_named {}", ctx());
    assert_eq!(s["pcs_xyz"] == "1", sess.pcs_xyz.is_some(), "pcs_xyz {}", ctx());
    assert_eq!(s["pcs_lab"] == "1", sess.pcs_lab.is_some(), "pcs_lab {}", ctx());
    assert!(same_f64(f64_field(s, "range_in"), sess.ranges.input), "range_in {}", ctx());
    assert!(same_f64(f64_field(s, "range_out"), sess.ranges.output), "range_out {}", ctx());
    assert_eq!(c_colorants(&s["input_colorant"]), sess.input_colorant, "input colorant {}", ctx());
    assert_eq!(c_colorants(&s["output_colorant"]), sess.output_colorant, "output colorant {}", ctx());
}

/// A named-color profile with three colors, written to the test target directory, for the index input path. The
/// stock profiles have no named colors, and the testbed profiles are not named-color class.
fn named_color_profile_path() -> String {
    static PATH: OnceLock<String> = OnceLock::new();
    PATH.get_or_init(write_named_color_profile).clone()
}

/// Written once under the `OnceLock` above: the tests run in parallel, and a rewrite truncates the file under a reader.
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
    let path = format!("{}/transicc_named.icc", env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(&path, bytes).expect("write named profile");
    path
}

/// glibc prints the sign of a NaN (`-nan`). Darwin's printf does not, so on macOS the Rust text is compared with the
/// sign dropped, which is what the C reference prints there. The port itself keeps the glibc spelling.
fn libc_nan(out: Vec<u8>) -> Vec<u8> {
    if cfg!(target_os = "macos") {
        String::from_utf8(out).expect("ASCII").replace("-nan", "nan").into_bytes()
    } else {
        out
    }
}

/// The bytes the C print wrappers receive, as `TakeFloatValues` leaves them. Zero-padded to 16 doubles.
fn input_bytes(p: PixelInput) -> [u8; 128] {
    let mut b = [0u8; 128];
    match p {
        PixelInput::Floats(v) => {
            for (i, x) in v.iter().take(16).enumerate() {
                b[i * 8..i * 8 + 8].copy_from_slice(&x.to_ne_bytes());
            }
        }
        PixelInput::NamedIndex(i) => b[..2].copy_from_slice(&i.to_ne_bytes()),
    }
    b
}

fn c_print_float(v: &[f64; 16]) -> Vec<u8> {
    unsafe { tpr_print_float(v.as_ptr()) };
    captured().0
}

fn c_print_encoded(v: &[u16; 16]) -> Vec<u8> {
    unsafe { tpr_print_encoded(v.as_ptr()) };
    captured().0
}

fn c_print_pcs(v: &[u8; 128], encoded: bool) -> Vec<u8> {
    if encoded {
        unsafe { tpr_print_pcs_encoded(v.as_ptr()) };
    } else {
        unsafe { tpr_print_pcs_float(v.as_ptr()) };
    }
    captured().0
}

fn rust_print_float(s: &Session, v: &[f64; 16]) -> Vec<u8> {
    let mut out = Vec::new();
    s.print_float_results(v, &mut out).unwrap();
    libc_nan(out)
}

fn rust_print_encoded(s: &Session, v: &[u16; 16]) -> Vec<u8> {
    let mut out = Vec::new();
    s.print_encoded_results(v, &mut out).unwrap();
    out
}

fn rust_print_pcs(s: &Session, p: PixelInput, encoded: bool) -> Vec<u8> {
    let mut out = Vec::new();
    if encoded {
        s.print_pcs_encoded(p, &mut out).unwrap();
    } else {
        s.print_pcs_float(p, &mut out).unwrap();
    }
    libc_nan(out)
}

/// Values for the float printer. They cover ties at quarter steps, negative zero, out-of-range values, subnormals and
/// the non-finite values.
const FLOAT_CASES: [f64; 16] = [
    0.0,
    0.5,
    1.0,
    0.25,
    0.125,
    0.03125,
    1.5,
    -0.25,
    -0.0,
    2.0,
    0.999_999,
    0.000_05,
    0.000_15,
    0.123_456_789,
    1e-300,
    f64::NEG_INFINITY,
];

const ENCODED_CASES: [u16; 16] =
    [0, 1, 128, 129, 255, 256, 257, 385, 32768, 65535, 65280, 0x1234, 0x8080, 2, 514, 771];

/// Runs one argv through handle, open and the print checks, with the usual value sets.
fn case_all(args: &[&str]) -> bool {
    let Some((cli, sw)) = check_handle(args) else {
        return false;
    };
    let Some(s) = check_open(args, &cli, &sw) else {
        return false;
    };

    // Float and encoded printing.
    let mut f = [0.0f64; 16];
    f.copy_from_slice(&FLOAT_CASES);
    assert_eq!(c_print_float(&f), rust_print_float(&s, &f), "float print {:?}", args);
    assert_eq!(c_print_encoded(&ENCODED_CASES), rust_print_encoded(&s, &ENCODED_CASES), "encoded {:?}", args);

    // PCS lines. A named color input is an index. The others are the float values.
    let named = s.input_named_color;
    let pcs_inputs: Vec<PixelInput> = if named {
        vec![PixelInput::NamedIndex(0), PixelInput::NamedIndex(1), PixelInput::NamedIndex(2)]
    } else {
        vec![
            PixelInput::Floats(&[1.0, 1.0, 1.0]),
            PixelInput::Floats(&[0.5, 0.25, 0.75]),
            PixelInput::Floats(&[0.0, 0.0, 0.0, 0.0]),
        ]
    };
    for p in pcs_inputs {
        let bytes = input_bytes(p);
        assert_eq!(c_print_pcs(&bytes, false), rust_print_pcs(&s, p, false), "pcs float {:?} {:?}", args, p);
        check_pcs_encoded(&s, p, &bytes, args);
    }
    true
}

/// Option sets for the open and print checks. The profile names are the stock names, plus the testbed named-color
/// profile and a device link.
fn open_cases() -> Vec<Vec<&'static str>> {
    let crayons: &'static str =
        Box::leak(format!("{}/../littlecms/testbed/crayons.icc", env!("CARGO_MANIFEST_DIR")).into_boxed_str());
    let named: &'static str = Box::leak(named_color_profile_path().into_boxed_str());
    vec![
        vec!["transicc", "-i*sRGB", "-o*Lab"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-e"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-v3"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-v2"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-v2", "-e"],
        vec!["transicc", "-i*sRGB", "-o*Gray22", "-e", "-x", "-w"],
        vec!["transicc", "-i*sRGB", "-o*XYZ", "-e", "-w"],
        vec!["transicc", "-i*Lab4", "-o*sRGB", "-t1", "-b"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-c0"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-c2", "-e"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-c3"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-c4"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-p*sRGB", "-m1", "-g"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-p*sRGB", "-m1", "-g", "-v3"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-p*sRGB", "-m1"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-g"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-d0.5"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-d2"],
        vec!["transicc", "-i*Lab4", "-o*Lab", "-t3", "-s", "-q"],
        vec!["transicc", "-i*LabD65", "-o*Gray30"],
        vec!["transicc", "-i*oklab", "-o*sRGB", "-e", "-w"],
        vec!["transicc", "-i*sRGB", "-o*Lin2222"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-n"],
        vec!["transicc", "-i*sRGB", "-o*Lab", "-v3", "-n"],
        vec!["transicc", "-i/nonexistent-profile.icc", "-o*Lab"],
        vec!["transicc", "-l*Lin2222"],
        vec!["transicc", "-l*Lin2222", "-e"],
        vec!["transicc", "-l*Lin2222", "-s", "-x"],
        vec!["transicc", "-i", crayons, "-o*Lab"],
        vec!["transicc", "-i", named, "-o*Lab"],
        vec!["transicc", "-i", named, "-o*Lab", "-e", "-v2"],
        vec!["transicc", "-i", named, "-o*sRGB", "-e", "-w", "-v3"],
        vec!["transicc", "-l", named],
        vec!["transicc", "-l", named, "-e", "-v2"],
    ]
}

#[test]
fn handle_switches_matches_c() {
    let _g = lock();
    let cases: Vec<Vec<&str>> = vec![
        vec!["transicc"],
        vec!["transicc", "-v2", "-n"],
        vec!["transicc", "-n", "-v2"],
        vec!["transicc", "-bBgGqQsSwWxXeE", "-i*sRGB", "-o*Lab"],
        vec!["transicc", "-bv2", "-t3"],
        vec!["transicc", "-ia", "-ob"],
        vec!["transicc", "-d0.25", "-m3", "-c3", "-p*sRGB"],
        vec!["transicc", "-d", "0.75", "-t", "2", "-m", "0"],
        vec!["transicc", "-d1.0001"],
        vec!["transicc", "-dnan"],
        vec!["transicc", "-m4"],
        vec!["transicc", "-m-1"],
        vec!["transicc", "-c4"],
        vec!["transicc", "-c-1"],
        vec!["transicc", "-v4"],
        vec!["transicc", "-v-1"],
        vec!["transicc", "-v9", "-n"],
        vec!["transicc", "--help"],
        vec!["transicc", "-", "x"],
        vec!["transicc", "--foo"],
        vec!["transicc", "-z"],
        vec!["transicc", "-I"],
        vec!["transicc", "-i"],
        vec!["transicc", "-l", "x.icc", "-i", "y.icc"],
        vec!["transicc", "-l", "x.icc", "-o", "y.icc"],
        vec!["transicc", "-l", "x.icc", "-t1", "a", "b", "c", "d"],
        vec!["transicc", "-e", "a", "b", "c"],
        vec!["transicc", "-e", "a", "b"],
        vec!["transicc", "-!inc", "-i*sRGB", "-p", "*Lab"],
        vec!["transicc", "-tx", "-q", "-s", "-w", "-x", "-", "-e"],
        vec!["transicc", "-t-7", "-m", "2"],
        vec!["transicc", "-d0", "-i*sRGB", "-o*Lab"],
    ];
    for args in &cases {
        let c = c_handle(args);
        // HandleSwitches writes only to stderr (its Help text and the fatal messages).
        assert!(c.out.is_empty(), "HandleSwitches wrote to stdout for {:?}", args);
        let cli = CliCtx::new("transicc");
        cli.set_verbose(1);
        let rust = handle_switches(&cli, &args.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        match (c.status, &rust) {
            (2, Ok(Parsed::Help)) => {}
            (1, Err(e)) => assert_eq!(c.err, cli.fatal_line(&e.message).into_bytes(), "{:?}", args),
            (0, Ok(Parsed::Run(sw))) => {
                compare_options(&c.state, &sw.options, &cli, args);
                assert_eq!(c.operands, sw.operands, "operands {:?}", args);
            }
            (cs, r) => panic!("status mismatch for {:?}: C {} Rust {:?}", args, cs, r),
        }
    }
}

#[test]
fn open_transforms_and_printing_match_c() {
    let _g = lock();
    let mut ran = 0;
    for args in open_cases() {
        if case_all(&args) {
            ran += 1;
        }
    }
    // Most of the table should open. The failure and fatal entries are the exception.
    assert!(ran >= 20, "only {} cases opened", ran);
}

#[test]
fn named_color_input_matches_c() {
    let _g = lock();
    let named: &str = Box::leak(named_color_profile_path().into_boxed_str());
    let args = ["transicc", "-i", named, "-o*Lab", "-v2"];
    let (cli, sw) = check_handle(&args).expect("handle");
    let s = check_open(&args, &cli, &sw).expect("named color opens");
    assert!(s.input_named_color, "the generated profile is named-color class");
    // The index is checked against the color count by transicc's GetIndex, so only in-range indices are printed.
    for idx in [0u16, 1, 2] {
        let p = PixelInput::NamedIndex(idx);
        let bytes = input_bytes(p);
        assert_eq!(c_print_pcs(&bytes, false), rust_print_pcs(&s, p, false), "named pcs float {}", idx);
        check_pcs_encoded(&s, p, &bytes, &args);
    }
}

fn float_value() -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => -1.5f64..2.5,
        1 => Just(-0.0f64),
        1 => Just(f64::NAN),
        1 => Just(-f64::NAN),
        1 => Just(f64::INFINITY),
        1 => Just(f64::NEG_INFINITY),
        1 => Just(f64::MIN_POSITIVE / 4.0),
        1 => (0u32..4096).prop_map(|k| (k as f64 + 0.5) / 4096.0),
    ]
}

fn float_array() -> impl Strategy<Value = [f64; 16]> {
    proptest::collection::vec(float_value(), 16).prop_map(|v| {
        let mut a = [0.0; 16];
        a.copy_from_slice(&v);
        a
    })
}

/// Opens one option set and returns the session, for the proptest checks below.
fn open_for_props(args: &[&str]) -> Session {
    let (cli, sw) = check_handle(args).expect("handle");
    check_open(args, &cli, &sw).expect("open")
}

/// Proptest over floats for the option sets that change scaling, quantizing and clamping. C and Rust print the same
/// text, bit for bit.
#[test]
fn float_print_matches_c() {
    let _g = lock();
    let variants: [&[&str]; 6] = [
        &["transicc", "-i*sRGB", "-o*Lab"],
        &["transicc", "-i*sRGB", "-o*Lab", "-q"],
        &["transicc", "-i*sRGB", "-o*Lab", "-s"],
        &["transicc", "-i*sRGB", "-o*Lab", "-q", "-s"],
        &["transicc", "-i*sRGB", "-o*sRGB", "-q", "-s", "-n"],
        &["transicc", "-i*sRGB", "-o*XYZ", "-q", "-s", "-v3"],
    ];
    for args in variants {
        let s = open_for_props(args);
        let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig::with_cases(2000));
        runner
            .run(&float_array(), |v| {
                prop_assert_eq!(c_print_float(&v), rust_print_float(&s, &v), "{:?} {:?}", args, v);
                Ok(())
            })
            .unwrap();
    }
}

/// Exhaustive over every 16-bit value for a one-channel output, in each encoded layout.
#[test]
fn encoded_print_matches_c_exhaustive() {
    let _g = lock();
    let variants: [&[&str]; 5] = [
        &["transicc", "-i*sRGB", "-o*Gray22", "-e"],
        &["transicc", "-i*sRGB", "-o*Gray22", "-e", "-x"],
        &["transicc", "-i*sRGB", "-o*Gray22", "-e", "-w"],
        &["transicc", "-i*sRGB", "-o*Gray22", "-e", "-x", "-w"],
        &["transicc", "-i*sRGB", "-o*Gray22", "-e", "-x", "-w", "-n"],
    ];
    for args in variants {
        let s = open_for_props(args);
        for v in 0..=u16::MAX {
            let mut enc = [0u16; 16];
            enc[0] = v;
            assert_eq!(c_print_encoded(&enc), rust_print_encoded(&s, &enc), "{:?} v={}", args, v);
        }
    }
}

/// Proptest over the three-channel encoded output (sRGB to Lab), for both 8-bit and 16-bit layouts.
#[test]
fn encoded_lab_print_matches_c() {
    let _g = lock();
    for args in [
        &["transicc", "-i*sRGB", "-o*Lab", "-e"][..],
        &["transicc", "-i*sRGB", "-o*Lab", "-e", "-x", "-w"][..],
    ] {
        let s = open_for_props(args);
        let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig::with_cases(2000));
        runner
            .run(
                &proptest::collection::vec(0u16..=u16::MAX, 16).prop_map(|v| {
                    let mut a = [0u16; 16];
                    a.copy_from_slice(&v);
                    a
                }),
                |v| {
                    prop_assert_eq!(c_print_encoded(&v), rust_print_encoded(&s, &v), "{:?}", args);
                    Ok(())
                },
            )
            .unwrap();
    }
}

#[test]
fn fatal_text_matches_c_for_open() {
    let _g = lock();
    // A link profile is not accepted as the output of a plain transform.
    let args = ["transicc", "-i*sRGB", "-o*Lin2222"];
    let (cli, sw) = check_handle(&args).expect("handle");
    assert!(check_open(&args, &cli, &sw).is_none());
    let c = c_open();
    assert_eq!(c.status, 2);
    assert_eq!(c.err, b"[transicc fatal error]: Use -l flag for devicelink profiles!\n\n".to_vec());
}
