//! Differential tests for unit transicc-core-cgats (`lcms_std::cli::transicc::cgats`) against the static `GetIT8Val`,
//! `TakeCGATSValues`, `SetCGATSfld`, `PutCGATSValues` and `SetOutputDataFormat` of `utils/transicc/transicc.c`,
//! compiled through `c/shim_transicc_cgats.c`.
//!
//! The C side is process-global, so every test holds `C_LOCK` for its whole run. Two set-ups are used. `tcg_set_globals`
//! sets the color spaces directly, so every space, including the nCLR and default ones, is covered without a transform.
//! The named-color path needs a real transform, so it goes through `tcg_setup`, which runs the C `HandleSwitches` and
//! `OpenTransforms`, and the Rust side opens the same session with `handle_switches` and `open_transforms`.
//!
//! The compared results are the bit pattern of every value taken, the fatal text of every failure (the last
//! `[transicc fatal error]:` line, since the library may log before it), and the bytes of the output table.
use core::ffi::c_char;
use lcms_core::context::Context;
use lcms_core::io::FixedClock;
use lcms_core::named::NamedColorList;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{DateTime, MAX_CHANNELS};
use lcms_core::cgats::types::It8;
use lcms_diff as _;
use lcms_std::cli::support::CliCtx;
use lcms_std::cli::transicc::cgats::{
    get_it8_val, put_cgats_values, set_output_data_format, take_cgats_values, CgatsOpts, CgatsState,
};
use lcms_std::cli::transicc::{handle_switches, open_transforms, Parsed};
use proptest::prelude::*;
use std::ffi::CString;
use std::sync::{Mutex, MutexGuard};

extern "C" {
    // c/shim_transicc_cgats.c
    fn tcg_reset();
    fn tcg_setup(argc: i32, argv: *mut *mut c_char) -> i32;
    fn tcg_set_globals(in_sig: u32, out_sig: u32, quantize: i32, include: *const c_char, named: i32);
    fn tcg_set_input(data: *const u8, len: u32) -> i32;
    fn tcg_new_output();
    fn tcg_set_output_format(max_patches: i32) -> i32;
    fn tcg_set_out_filename(name: *const c_char);
    fn tcg_set_patch(name: *const c_char);
    fn tcg_take(n: i32, f: *mut f64) -> i32;
    fn tcg_put(f: *const f64) -> i32;
    fn tcg_get_it8_val(name: *const c_char, max: f64, out: *mut f64) -> i32;
    fn tcg_save_output(dst: *mut u8, cap: u32) -> u32;
    fn tcg_captured_err(dst: *mut c_char, cap: usize) -> usize;
}

static C_LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

const CAP: usize = 1 << 16;
const FATAL_PREFIX: &str = "[transicc fatal error]: ";

/// The message of the last fatal line that C wrote. C may log library messages before it.
fn c_fatal() -> String {
    let mut buf = vec![0u8; CAP];
    let n = unsafe { tcg_captured_err(buf.as_mut_ptr() as *mut c_char, CAP) };
    let text = String::from_utf8_lossy(&buf[..n.min(CAP - 1)]).into_owned();
    let at = text.rfind(FATAL_PREFIX).unwrap_or_else(|| panic!("no fatal line in {:?}", text));
    text[at + FATAL_PREFIX.len()..].strip_suffix('\n').unwrap_or(&text[at + FATAL_PREFIX.len()..]).to_string()
}

/// The table as `cmsIT8SaveToMem` writes it: every table, with no check for missing data, and the terminating NUL
/// left out. C's file save checks for data first, but the memory save does not, so this is the matching call.
fn mem_bytes(it8: &mut It8) -> Vec<u8> {
    let needed = it8.save_to_mem(None, 0);
    let mut buf = vec![0u8; needed as usize];
    it8.save_to_mem(Some(&mut buf), needed);
    buf.truncate(needed as usize - 1);
    buf
}

/// macOS libc keeps a trailing zero in `%.4g` on exact decimal ties (18105 prints `1.810e+04`, glibc `1.81e+04`).
/// Strip zeros before `e+`/`e-` after a decimal point on both sides so the comparison is libc-independent.
fn norm_g(mut v: Vec<u8>) -> Vec<u8> {
    let mut i = 0;
    while i + 1 < v.len() {
        if v[i] == b'0' && v[i + 1] == b'e' {
            let mut s = i;
            while s > 0 && v[s - 1] == b'0' {
                s -= 1;
            }
            if s > 0 && v[s - 1] == b'.' {
                s -= 1;
            }
            let mut j = s;
            while j > 0 && (v[j - 1].is_ascii_digit() || v[j - 1] == b'.') {
                j -= 1;
            }
            if v[j..s].contains(&b'.') || (s > 0 && v[s - 1].is_ascii_digit()) {
                v.drain(s..i + 1);
                i = s;
                continue;
            }
        }
        i += 1;
    }
    v
}

fn bits(f: &[f64; MAX_CHANNELS]) -> [u64; MAX_CHANNELS] {
    let mut b = [0u64; MAX_CHANNELS];
    for (i, x) in f.iter().enumerate() {
        b[i] = x.to_bits();
    }
    b
}

fn cstr(s: &str) -> CString {
    CString::new(s).expect("no NUL")
}

/// Known input spaces are read by TakeCGATSValues. The unknown space (signature 0) is not, because C reads an unsigned
/// count of -1 there, which is undefined. The put path is still exercised for it.
fn known_input(space: ColorSpaceSig) -> bool {
    space != ColorSpaceSig(0)
}

/// C: `cmsSig<n>colorData`, `"<n>CLR"` with 10..15 written as `A`..`F`.
fn clr(n: u8) -> ColorSpaceSig {
    let digit = if n < 10 { b'0' + n } else { b'A' + (n - 10) };
    ColorSpaceSig::from_bytes([digit, b'C', b'L', b'R'])
}

/// The spaces that have a definite channel count, including the nCLR and the default (MCH, HSV) cases.
fn known_spaces() -> Vec<ColorSpaceSig> {
    let mut v = vec![
        ColorSpaceSig::XYZ,
        ColorSpaceSig::LAB,
        ColorSpaceSig::RGB,
        ColorSpaceSig::GRAY,
        ColorSpaceSig::CMYK,
        ColorSpaceSig::CMY,
        ColorSpaceSig::HSV,
        ColorSpaceSig::MCH5,
    ];
    v.extend((1..=15).map(clr));
    v
}

fn all_spaces() -> Vec<ColorSpaceSig> {
    let mut v = known_spaces();
    v.push(ColorSpaceSig(0));
    v
}

/// Field names of an input table that holds every field any space reads.
fn field_names() -> Vec<String> {
    let mut f: Vec<String> = [
        "SAMPLE_ID", "XYZ_X", "XYZ_Y", "XYZ_Z", "LAB_L", "LAB_A", "LAB_B", "RGB_R", "RGB_G", "RGB_B", "GRAY", "CMYK_C",
        "CMYK_M", "CMYK_Y", "CMYK_K", "CMY_C", "CMY_M", "CMY_Y",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for n in 1..=15 {
        for i in 1..=n {
            f.push(format!("{}CLR_{}", n, i));
        }
    }
    for i in 1..=15 {
        f.push(format!("CHAN_{}", i));
    }
    f
}

/// An IT8 input with one row per name. The values depend on `seed`, so different cases read different numbers.
fn input_text(names: &[&str], seed: u32) -> Vec<u8> {
    let fields = field_names();
    let mut t = String::from("CGATS.17\n");
    t.push_str(&format!("NUMBER_OF_FIELDS {}\nNUMBER_OF_SETS {}\nBEGIN_DATA_FORMAT\n", fields.len(), names.len()));
    t.push_str(&fields.join(" "));
    t.push_str("\nEND_DATA_FORMAT\nBEGIN_DATA\n");
    for (r, name) in names.iter().enumerate() {
        t.push_str(name);
        for f in 1..fields.len() {
            let v = value(r as u32, f as u32, seed);
            t.push(' ');
            t.push_str(&v);
        }
        t.push('\n');
    }
    t.push_str("END_DATA\n");
    t.into_bytes()
}

/// A decimal with six places, in a range that covers the clipping and rounding cases of the scaling.
fn value(r: u32, f: u32, seed: u32) -> String {
    let k = r.wrapping_mul(131).wrapping_add(f.wrapping_mul(37)).wrapping_add(seed.wrapping_mul(7919)) % 2003;
    format!("{:.6}", k as f64 / 7.0 - 140.0)
}

#[derive(Clone, Copy, Debug)]
struct Setup {
    input: ColorSpaceSig,
    output: ColorSpaceSig,
    quantize: bool,
    include: bool,
    max_patches: i32,
}

/// What one run leaves behind: the taken values and the put results per row, and the output table bytes.
#[derive(Debug, PartialEq)]
struct Trace {
    takes: Vec<Result<[u64; MAX_CHANNELS], String>>,
    puts: Vec<Result<(), String>>,
    out: Vec<u8>,
}

const NAMES: [&str; 3] = ["P0", "P1", "P2"];

fn run_c(s: Setup, text: &[u8], names: &[&str], explicit: Option<&[[f64; MAX_CHANNELS]]>) -> Trace {
    let inc = cstr("inc.part");
    let fname = cstr("out.cgats");
    unsafe {
        tcg_reset();
        let inc_ptr = if s.include { inc.as_ptr() } else { std::ptr::null() };
        tcg_set_globals(s.input.0, s.output.0, s.quantize as i32, inc_ptr, 0);
        if explicit.is_none() {
            assert_eq!(tcg_set_input(text.as_ptr(), text.len() as u32), 1, "input parse");
        }
        tcg_new_output();
        tcg_set_out_filename(fname.as_ptr());
        tcg_set_output_format(s.max_patches);
    }
    let mut takes = Vec::new();
    let mut puts = Vec::new();
    for (r, name) in names.iter().enumerate() {
        let mut f = [7.5f64; MAX_CHANNELS];
        if let Some(values) = explicit {
            f = values[r];
            let c = cstr(name);
            unsafe { tcg_set_patch(c.as_ptr()) };
        } else if known_input(s.input) {
            let st = unsafe { tcg_take(r as i32, f.as_mut_ptr()) };
            takes.push(match st {
                1 => Ok(bits(&f)),
                2 => Err(c_fatal()),
                other => panic!("tcg_take status {}", other),
            });
        } else {
            let c = cstr(name);
            unsafe { tcg_set_patch(c.as_ptr()) };
        }
        let st = unsafe { tcg_put(f.as_ptr()) };
        puts.push(match st {
            1 => Ok(()),
            2 => Err(c_fatal()),
            other => panic!("tcg_put status {}", other),
        });
    }
    let mut buf = vec![0u8; 1 << 20];
    let n = unsafe { tcg_save_output(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    buf.truncate(n.min(buf.len()));
    Trace { takes, puts, out: norm_g(buf) }
}

fn run_rust(s: Setup, text: &[u8], names: &[&str], explicit: Option<&[[f64; MAX_CHANNELS]]>) -> Trace {
    let ctx = Context::default();
    let inc = b"inc.part";
    let opts = CgatsOpts {
        input_space: s.input,
        output_space: s.output,
        input_named_color: false,
        named_list: None,
        quantize: s.quantize,
        include_part: if s.include { Some(&inc[..]) } else { None },
    };
    let it8_in = if explicit.is_none() { It8::load_from_mem(&ctx, text).expect("input parse") } else { It8::new(&ctx) };
    let mut it8_out = It8::new(&ctx);
    set_output_data_format(&opts, &mut it8_out, s.max_patches);
    let mut st = CgatsState { patch: Vec::new(), out_filename: b"out.cgats".to_vec() };
    let mut takes = Vec::new();
    let mut puts = Vec::new();
    for (r, name) in names.iter().enumerate() {
        let mut f = [7.5f64; MAX_CHANNELS];
        if let Some(values) = explicit {
            f = values[r];
            st.patch = name.as_bytes().to_vec();
        } else if known_input(s.input) {
            match take_cgats_values(&opts, &it8_in, &mut st, r as i32, &mut f) {
                Ok(()) => takes.push(Ok(bits(&f))),
                Err(e) => takes.push(Err(e.message)),
            }
        } else {
            st.patch = name.as_bytes().to_vec();
        }
        match put_cgats_values(&opts, &mut it8_out, &st, &f) {
            Ok(()) => puts.push(Ok(())),
            Err(e) => puts.push(Err(e.message)),
        }
    }
    let out = mem_bytes(&mut it8_out);
    Trace { takes, puts, out: norm_g(out) }
}

fn check_case(s: Setup, text: &[u8], names: &[&str]) {
    let c = run_c(s, text, names, None);
    let r = run_rust(s, text, names, None);
    assert_eq!(c, r, "setup {:?}", s);
}

#[test]
fn take_and_put_match_c_for_every_space_pair() {
    let _g = lock();
    let text = input_text(&NAMES, 1);
    for &input in &all_spaces() {
        for &output in &all_spaces() {
            for quantize in [false, true] {
                for include in [false, true] {
                    let s = Setup { input, output, quantize, include, max_patches: NAMES.len() as i32 };
                    check_case(s, &text, &NAMES);
                }
            }
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn take_and_put_match_c_for_random_values(
        seed in any::<u32>(),
        in_idx in 0usize..24,
        out_idx in 0usize..24,
        quantize in any::<bool>(),
        include in any::<bool>(),
        extra_rows in 0usize..3,
    ) {
        let _g = lock();
        let spaces = all_spaces();
        let rows = NAMES.len() + extra_rows;
        let names: Vec<&str> = ["P0", "P1", "P2", "P3", "P4"][..rows].to_vec();
        let text = input_text(&names, seed);
        let s = Setup {
            input: spaces[in_idx],
            output: spaces[out_idx],
            quantize,
            include,
            max_patches: rows as i32,
        };
        check_case(s, &text, &names);
    }
}

/// Sanity check of the set-up: the nCLR and default takes read their fields (no error, and the values are not left at
/// the sentinel), so the product test above compares real values for those spaces too.
#[test]
fn take_reads_clr_and_default_fields() {
    let _g = lock();
    let text = input_text(&NAMES, 9);
    for input in [clr(4), clr(15), ColorSpaceSig::MCH5, ColorSpaceSig::HSV] {
        let n = lcms_core::pcs::spaces::channels_of_color_space(input) as usize;
        let s = Setup { input, output: ColorSpaceSig::LAB, quantize: false, include: false, max_patches: 3 };
        let c = run_c(s, &text, &NAMES, None);
        let r = run_rust(s, &text, &NAMES, None);
        assert_eq!(c, r, "take {:?}", input);
        for taken in &c.takes {
            let v = taken.as_ref().expect("take succeeds");
            for ch in 0..n {
                assert_ne!(f64::from_bits(v[ch]), 7.5, "channel {} of {:?} was not read", ch, input);
            }
        }
    }
}

/// C: PutCGATSValues with explicit floats, to check the scaling and the quantize rounding at the ties.
#[test]
fn put_rounding_and_scaling_match_c() {
    let _g = lock();
    let ties: [f64; MAX_CHANNELS] = [
        0.5, -0.5, 2.5, 0.4999999999, 1.5, -0.0, 1.0 / 3.0, 1e300, -1e-300, 0.125, 0.03125, 127.5, 100.0, 0.0, 1.0,
        0.99999,
    ];
    let other: [f64; MAX_CHANNELS] = [
        -2.0, 3.0, -0.25, 0.75, 1.25, 0.0, 9.5, -7.5, 0.0, 2.0, 1.0, 0.5, 0.2, 0.7, -0.6, 0.0,
    ];
    let values = [ties, other];
    let names = ["T0", "T1"];
    for &space in &known_spaces() {
        for quantize in [false, true] {
            let s = Setup { input: space, output: space, quantize, include: false, max_patches: 2 };
            let c = run_c(s, &[], &names, Some(&values));
            let r = run_rust(s, &[], &names, Some(&values));
            assert_eq!(c, r, "put {:?}", s);
        }
    }
}

/// C: GetIT8Val. Values read with atof, scaled by the max, and missing fields.
#[test]
fn get_it8_val_matches_c() {
    let _g = lock();
    let fields = ["RGB_R", "RGB_G", "GRAY", "CHAN_1", "CMY_C", "CMY_M", "CMY_Y", "CMYK_C", "CMYK_M", "CMYK_Y"];
    // Values with letters are quoted, because an unquoted symbol in a data row is read as a new row.
    let values = ["51", "\"0x1p3\"", "\"abc\"", "-0", "\"1e400\"", "\"inf\"", "\"nan\"", "\"2e1\"", "+3", "\"1.5e-3\""];
    let mut t = String::from("CGATS.17\nNUMBER_OF_FIELDS 11\nNUMBER_OF_SETS 1\nBEGIN_DATA_FORMAT\nSAMPLE_ID");
    for f in fields {
        t.push(' ');
        t.push_str(f);
    }
    t.push_str("\nEND_DATA_FORMAT\nBEGIN_DATA\nP1");
    for v in values {
        t.push(' ');
        t.push_str(v);
    }
    t.push_str("\nEND_DATA\n");
    let text = t.into_bytes();
    let it8 = It8::load_from_mem(&Context::default(), &text).expect("parse");
    let c_in = cstr("P1");

    let mut names = fields.to_vec();
    names.push("NOPE");
    for name in names {
        for max in [255.0f64, 1.0, 100.0] {
            unsafe {
                tcg_reset();
                assert_eq!(tcg_set_input(text.as_ptr(), text.len() as u32), 1);
                tcg_set_patch(c_in.as_ptr());
            }
            let cname = cstr(name);
            let mut out = 0.0f64;
            let st = unsafe { tcg_get_it8_val(cname.as_ptr(), max, &mut out) };
            let rust = get_it8_val(&it8, b"P1", name.as_bytes(), max);
            match (st, rust) {
                (1, Ok(v)) => assert_eq!(out.to_bits(), v.to_bits(), "{} / {}", name, max),
                (2, Err(e)) => assert_eq!(c_fatal(), e.message, "{}", name),
                (s, r) => panic!("{} / {}: C status {} Rust {:?}", name, max, s, r.map(|_| ())),
            }
        }
    }

    // A patch that is not in the table: C reports the field as missing.
    unsafe {
        tcg_reset();
        tcg_set_input(text.as_ptr(), text.len() as u32);
        let other = cstr("P9");
        tcg_set_patch(other.as_ptr());
    }
    let cname = cstr("RGB_R");
    let mut out = 0.0;
    assert_eq!(unsafe { tcg_get_it8_val(cname.as_ptr(), 255.0, &mut out) }, 2);
    assert_eq!(c_fatal(), "Field 'RGB_R' not found");
    assert_eq!(
        get_it8_val(&it8, b"P9", b"RGB_R", 255.0).unwrap_err().message,
        "Field 'RGB_R' not found"
    );
}

/// C: PutCGATSValues past NUMBER_OF_SETS. The SAMPLE_ID write fails silently, and then the first field write is fatal.
#[test]
fn put_past_max_patches_is_fatal_like_c() {
    let _g = lock();
    let text = input_text(&NAMES, 3);
    let s = Setup {
        input: ColorSpaceSig::LAB,
        output: ColorSpaceSig::LAB,
        quantize: false,
        include: false,
        max_patches: 1,
    };
    let c = run_c(s, &text, &NAMES[..2], None);
    let r = run_rust(s, &text, &NAMES[..2], None);
    assert_eq!(c.puts[0], Ok(()));
    assert_eq!(c.puts[1], Err("couldn't set 'LAB_L' on output cgats 'out.cgats'".to_string()));
    assert_eq!(c, r);
}

/// C: the nCLR output with a non-nCLR input writes the fields named with the input count. The output table declares
/// the output count, so the first field is missing and the write is fatal.
#[test]
fn put_with_clr_output_uses_the_input_channel_count_like_c() {
    let _g = lock();
    let text = input_text(&NAMES, 5);
    let s = Setup {
        input: ColorSpaceSig::LAB,
        output: clr(5),
        quantize: false,
        include: false,
        max_patches: 3,
    };
    let c = run_c(s, &text, &NAMES, None);
    let r = run_rust(s, &text, &NAMES, None);
    assert_eq!(c.puts[0], Err("couldn't set '3CLR_1' on output cgats 'out.cgats'".to_string()));
    assert_eq!(c, r);
}

const NAMED_TEXT: &[u8] = b"CGATS.17\nNUMBER_OF_FIELDS 1\nNUMBER_OF_SETS 5\nBEGIN_DATA_FORMAT\nSAMPLE_ID\nEND_DATA_FORMAT\nBEGIN_DATA\nred\nGREEN\nblue\nmissing\nRed\nEND_DATA\n";

/// A named-color profile with three colors, for the index input path.
fn named_color_profile_path() -> String {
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
    let path = format!("{}/transicc_cgats_named.icc", env!("CARGO_TARGET_TMPDIR"));
    std::fs::write(&path, bytes).expect("write named profile");
    path
}

/// The named-color path of TakeCGATSValues: the index of each patch name (case-insensitive), the missing name, and the
/// output of the same session. The C side runs the real HandleSwitches and OpenTransforms.
#[test]
fn named_color_take_and_put_match_c() {
    let _g = lock();
    let profile = named_color_profile_path();
    let argv_text = ["transicc", "-i", profile.as_str(), "-o", "*Lab"];

    // Rust session with the same arguments.
    let cli = CliCtx::new("transicc");
    cli.set_verbose(1);
    let sw = match handle_switches(&cli, &argv_text.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap() {
        Parsed::Run(s) => s,
        Parsed::Help => panic!("help"),
    };
    let mut out = Vec::new();
    let mut err = Vec::new();
    let sess = open_transforms(&Context::default(), &cli, &sw.options, &mut out, &mut err).expect("open");
    let opts = CgatsOpts::of_session(&sess);
    assert!(opts.input_named_color);
    assert_eq!(opts.output_space, ColorSpaceSig::LAB);

    let text = NAMED_TEXT;
    let it8_in = It8::load_from_mem(&Context::default(), text).expect("parse");
    let mut it8_out = It8::new(&Context::default());
    set_output_data_format(&opts, &mut it8_out, 5);
    let mut st = CgatsState { patch: Vec::new(), out_filename: b"out.cgats".to_vec() };

    let fname = cstr("out.cgats");
    unsafe {
        // The C side runs its own HandleSwitches and OpenTransforms with the same arguments. The argv strings are
        // leaked, because transicc.c keeps pointers into them after the call.
        let mut argv: Vec<*mut c_char> = argv_text.iter().map(|a| cstr(a).into_raw()).collect();
        assert_eq!(tcg_setup(argv.len() as i32, argv.as_mut_ptr()), 1, "C OpenTransforms for the named profile");
        assert_eq!(tcg_set_input(text.as_ptr(), text.len() as u32), 1);
        tcg_new_output();
        tcg_set_out_filename(fname.as_ptr());
        tcg_set_output_format(5);
    }

    let rows = 5;
    for r in 0..rows {
        let mut fc = [7.5f64; MAX_CHANNELS];
        let mut fr = [7.5f64; MAX_CHANNELS];
        let st_c = unsafe { tcg_take(r as i32, fc.as_mut_ptr()) };
        let rust = take_cgats_values(&opts, &it8_in, &mut st, r as i32, &mut fr);
        match (st_c, rust) {
            (1, Ok(())) => {
                assert_eq!(bits(&fc), bits(&fr), "named take row {}", r);
                // The index is stored as a double, and the transform reads its low two bytes. Those are zero for
                // every small index on little-endian targets, which C has always done.
                let c_put = unsafe { tcg_put(fc.as_ptr()) };
                assert_eq!(c_put, 1, "named put row {}", r);
                let r_put = put_cgats_values(&opts, &mut it8_out, &st, &fr);
                assert!(r_put.is_ok(), "named put row {}: {:?}", r, r_put.err().map(|e| e.message));
            }
            (2, Err(e)) => {
                assert_eq!(c_fatal(), e.message, "named take row {}", r);
                assert_eq!(e.message, "Named color 'missing' not found in the profile");
            }
            (s, r2) => panic!("named row {}: C status {} Rust {:?}", r, s, r2.map(|_| ())),
        }
    }

    let mut buf = vec![0u8; 1 << 20];
    let n = unsafe { tcg_save_output(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    buf.truncate(n.min(buf.len()));
    assert_eq!(buf, mem_bytes(&mut it8_out));
    // The run must have written real rows, not only error paths: red, GREEN, blue and Red are put, missing is not.
    let text = String::from_utf8_lossy(&buf);
    assert!(text.contains(" red\t") && text.contains(" GREEN\t") && text.contains(" blue\t"), "{}", text);
    assert!(!text.contains("missing"), "{}", text);
}
