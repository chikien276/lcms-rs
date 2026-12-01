//! CLI support shared by transicc/linkicc/psicc. C: `utils/common/vprf.c` (`FatalError`, `InitUtils`,
//! `MyErrorLogHandler`, `SaveMemoryBlock`, and the file fallback of `OpenStockProfile`) and `utils/common/xgetopt.c`
//! (`xgetopt`). Unit: utils-std-support.
//!
//! The C globals become values: `ProgramName` and `Verbose` live in [`CliCtx`], and the `xoptind` / `xoptarg` /
//! `nextArg` globals of `xgetopt` are fields of [`XGetOpt`]. `FatalError` does not exit here: a binary prints the
//! message with [`CliCtx::fatal_line`] and returns exit status 1 (see [`CliCtx::report_fatal`]).
//!
//! The libc `atof` / `atoi` the tools call on option arguments are [`c_atof`] and [`c_atoi`].
use super::common::{stock_profile, FatalError};
use crate::clock::SystemClock;
use crate::io::open_profile_from_file;
use lcms_core::context::Context;
use lcms_core::error::{ErrorCode, LogSink, Result};
use lcms_core::io::Clock;
use lcms_core::profile::Profile;
use std::io::Write;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;

/// C: `sizeof(ProgramName)`. `InitUtils` keeps at most 255 bytes of the program name.
const PROGRAM_NAME_CAP: usize = 256;

/// The program name and verbosity that C keeps in the globals `ProgramName` and `Verbose`.
#[derive(Clone, Debug)]
pub struct CliCtx {
    prog_name: String,
    verbose: Arc<AtomicI32>,
}

impl CliCtx {
    /// The state `InitUtils` sets up, without the log handler (see [`init_utils`]). The name is cut to 255 bytes, as
    /// `strncpy` plus the forced NUL do. The cut moves back to a char boundary.
    // FIDELITY: byte-exact for ASCII names; a multi-byte character straddling byte 255 is dropped whole.
    pub fn new(prog_name: &str) -> Self {
        let mut end = prog_name.len().min(PROGRAM_NAME_CAP - 1);
        while !prog_name.is_char_boundary(end) {
            end -= 1;
        }
        // strncpy stops at an embedded NUL.
        let cut = prog_name[..end].find('\0').unwrap_or(end);
        Self { prog_name: prog_name[..cut].to_string(), verbose: Arc::new(AtomicI32::new(0)) }
    }

    pub fn prog_name(&self) -> &str {
        &self.prog_name
    }

    /// C: the global `Verbose`.
    pub fn verbose(&self) -> i32 {
        self.verbose.load(Ordering::Relaxed)
    }

    /// C: assignment to `Verbose`. It reaches the installed log handler too, as the global does.
    pub fn set_verbose(&self, v: i32) {
        self.verbose.store(v, Ordering::Relaxed);
    }

    /// C: the text `FatalError` writes to stderr, with its newline: `[prog fatal error]: msg\n`.
    pub fn fatal_line(&self, msg: &str) -> String {
        format!("[{} fatal error]: {}\n", self.prog_name, msg)
    }

    /// C: the text `MyErrorLogHandler` writes, `[prog]: text\n`. `None` when `Verbose < 0`.
    pub fn log_line(&self, text: &str) -> Option<String> {
        log_line(&self.prog_name, self.verbose(), text)
    }

    /// C: `FatalError` at the CLI boundary. Prints the message to stderr and returns the exit status (1) for the
    /// caller to return from `main`. The library never calls `exit`.
    pub fn report_fatal(&self, err: &FatalError) -> i32 {
        let _ = std::io::stderr().write_all(self.fatal_line(&err.message).as_bytes());
        1
    }
}

fn log_line(prog: &str, verbose: i32, text: &str) -> Option<String> {
    (verbose >= 0).then(|| format!("[{}]: {}\n", prog, text))
}

/// C: `MyErrorLogHandler`. Library errors go to stderr as `[prog]: text` while `Verbose >= 0`.
struct StderrLog {
    prog_name: String,
    verbose: Arc<AtomicI32>,
}

impl LogSink for StderrLog {
    fn log(&self, _code: ErrorCode, msg: &str) {
        if let Some(line) = log_line(&self.prog_name, self.verbose.load(Ordering::Relaxed), msg) {
            let _ = std::io::stderr().write_all(line.as_bytes());
        }
    }
}

/// C: `InitUtils`. Stores the program name and installs the stderr log handler on `ctx`. C installs it globally
/// (`cmsSetLogErrorHandler`), Rust on the context the tool will use.
pub fn init_utils(ctx: &mut Context, prog_name: &str) -> CliCtx {
    let cli = CliCtx::new(prog_name);
    let sink = StderrLog { prog_name: cli.prog_name.clone(), verbose: Arc::clone(&cli.verbose) };
    lcms_core::error::set_log_handler(ctx, Some(Arc::new(sink)));
    cli
}

/// C: `SaveMemoryBlock`. Writes `buf` to `filename`. Where C calls `FatalError` (cannot create, short write, flush
/// failure) this returns the same message as an `Err`.
pub fn save_memory_block(buf: &[u8], filename: &str) -> std::result::Result<(), FatalError> {
    let mut out = std::fs::File::create(filename)
        .map_err(|_| FatalError::new(format!("Cannot create '{}'", filename)))?;
    out.write_all(buf)
        .map_err(|_| FatalError::new(format!("Cannot write {} bytes to {}", buf.len() as u32 as i64, filename)))?;
    out.flush().map_err(|_| FatalError::new(format!("Error flushing file '{}'", filename)))?;
    out.sync_all().ok();
    Ok(())
}

/// C: `OpenStockProfile`, the whole function. Built-in names (`*Lab4`, ...) and `None` (sRGB) come from
/// [`stock_profile`]. Anything else, including an unknown `*name`, is opened as a file with access `r`. `clock`
/// stamps the creation date of built-in profiles.
pub fn open_stock_profile_with_clock(ctx: &Context, clock: &dyn Clock, name: Option<&str>) -> Result<Profile> {
    match stock_profile(ctx, clock, name.map(str::as_bytes)) {
        Some(r) => r,
        None => open_profile_from_file(ctx, name.unwrap_or_default(), "r", clock),
    }
}

/// [`open_stock_profile_with_clock`] with the wall clock, as C's `time()`.
pub fn open_stock_profile(ctx: &Context, name: Option<&str>) -> Result<Profile> {
    open_stock_profile_with_clock(ctx, &SystemClock, name)
}

// ------------------------------------------------------------------------------------------------------------------
// xgetopt

/// Result of one [`XGetOpt::next_opt`] call. C returns the option letter, `'?'` or `EOF`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opt {
    /// An option letter that is in the spec.
    Letter(u8),
    /// C `'?'`: unknown letter, `:`, or a missing argument.
    Error,
    /// C `EOF`.
    Eof,
}

impl Opt {
    /// The `int` C returns: the letter, `'?'`, or `EOF` (-1).
    pub fn as_c_int(self) -> i32 {
        match self {
            Opt::Letter(c) => c as i32,
            Opt::Error => b'?' as i32,
            Opt::Eof => -1,
        }
    }
}

/// C: `xgetopt` with its globals `xoptind`, `xoptarg` and `nextArg`. `argv[0]` is the program name, as in C.
#[derive(Clone, Debug)]
pub struct XGetOpt<'a> {
    argv: &'a [String],
    /// C: `xoptind`. Index of the next `argv` word.
    pub optind: usize,
    /// C: `xoptarg`, as of the last call. Bytes, because a cut word need not be valid UTF-8 (see
    /// [`XGetOpt::optarg_str`]).
    pub optarg: Option<&'a [u8]>,
    /// C: `nextArg`. The unread rest of the current word; `None` when C's pointer is NULL.
    next: Option<&'a [u8]>,
}

impl<'a> XGetOpt<'a> {
    pub fn new(argv: &'a [String]) -> Self {
        Self { argv, optind: 1, optarg: None, next: None }
    }

    /// `optarg` as text (lossy for non-UTF-8 bytes, which only arise from a non-ASCII option letter).
    pub fn optarg_str(&self) -> Option<std::borrow::Cow<'a, str>> {
        self.optarg.map(String::from_utf8_lossy)
    }

    /// C: `xgetopt(argc, argv, optionS)`, with `argc == argv.len()`. A letter followed by `:` in `spec` takes an
    /// argument. Same state machine as C, including that a lone `-` is consumed and that after an error the rest of
    /// the word stays pending.
    pub fn next_opt(&mut self, spec: &str) -> Opt {
        let spec = spec.as_bytes();
        // C compares as C strings: a NUL ends the spec.
        let spec = &spec[..spec.iter().position(|&b| b == 0).unwrap_or(spec.len())];

        if self.argv.len() > self.optind {
            let mut rest: &'a [u8] = match self.next {
                Some(n) => n,
                None => match self.argv[self.optind].as_bytes().split_first() {
                    Some((b'-', tail)) => tail,
                    _ => return self.eof(),
                },
            };

            let Some((&ch, tail)) = rest.split_first() else {
                // end of word
                self.optind += 1;
                return self.eof();
            };
            rest = tail;
            self.next = Some(rest);

            let pos = if ch == b':' { None } else { spec.iter().position(|&b| b == ch) };
            let Some(pos) = pos else {
                self.optarg = None;
                return Opt::Error;
            };

            if spec.get(pos + 1) == Some(&b':') {
                self.optind += 1;
                if rest.is_empty() {
                    if self.argv.len() <= self.optind {
                        self.optarg = None;
                        return Opt::Error;
                    }
                    rest = self.argv[self.optind].as_bytes();
                    self.optind += 1;
                }
                self.optarg = Some(rest);
                self.next = None;
            } else {
                if rest.is_empty() {
                    self.optind += 1;
                    self.next = None;
                }
                self.optarg = None;
            }
            return Opt::Letter(ch);
        }
        self.eof()
    }

    fn eof(&mut self) -> Opt {
        self.optarg = None;
        self.next = None;
        Opt::Eof
    }
}

// ------------------------------------------------------------------------------------------------------------------
// atof / atoi

fn is_c_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// C: `atoi`, which is `(int) strtol(s, NULL, 10)`. Skips leading white space, takes an optional sign and the longest
/// digit prefix, and gives 0 when there is none. `strtol` saturates at the 64-bit `long` limits and the cast to `int`
/// keeps the low 32 bits, as it does on LP64 glibc and Darwin.
// FIDELITY: matches C on LP64 targets. On LLP64 (Windows) `long` is 32 bits and C saturates earlier.
pub fn c_atoi(s: &str) -> i32 {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && is_c_space(b[i]) {
        i += 1;
    }
    let neg = match b.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let mut v: i128 = 0;
    while let Some(d) = b.get(i).filter(|c| c.is_ascii_digit()) {
        v = (v * 10 + (d - b'0') as i128).min(1 << 70);
        i += 1;
    }
    let v = if neg { -v } else { v };
    let v = v.clamp(i64::MIN as i128, i64::MAX as i128) as i64;
    v as i32
}

/// C: `atof`, which is `strtod(s, NULL)`. Parses the longest valid prefix after white space: decimal numbers with an
/// optional exponent, hexadecimal floats (`0x1.8p3`), `inf` / `infinity` and `nan`. Gives 0.0 when there is no number.
/// Decimal values are correctly rounded (Rust's parser, as glibc's).
// FIDELITY: hex floats with more than 16 significant digits drop the digits beyond (C rounds them in).
pub fn c_atof(s: &str) -> f64 {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && is_c_space(b[i]) {
        i += 1;
    }
    let neg = match b.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let rest = &b[i..];
    let signed = |v: f64| if neg { -v } else { v };

    let starts_ci = |p: &[u8]| rest.len() >= p.len() && rest[..p.len()].eq_ignore_ascii_case(p);
    if starts_ci(b"inf") {
        return signed(f64::INFINITY);
    }
    if starts_ci(b"nan") {
        return signed(f64::NAN);
    }

    if rest.len() >= 2 && rest[0] == b'0' && (rest[1] | 0x20) == b'x' {
        if let Some(v) = parse_hex(&rest[2..]) {
            return signed(v);
        }
        return signed(0.0); // "0x" with no digits parses just the "0"
    }

    // decimal
    let digits = |from: usize| rest[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let int_n = digits(0);
    let mut end = int_n;
    let mut frac_n = 0;
    if rest.get(end) == Some(&b'.') {
        frac_n = digits(end + 1);
        if int_n > 0 || frac_n > 0 {
            end += 1 + frac_n;
        }
    }
    if int_n == 0 && frac_n == 0 {
        return 0.0;
    }
    if matches!(rest.get(end), Some(b'e' | b'E')) {
        let mut j = end + 1;
        if matches!(rest.get(j), Some(b'+' | b'-')) {
            j += 1;
        }
        let en = digits(j);
        if en > 0 {
            end = j + en;
        }
    }
    // The prefix is ASCII digits, '.', 'e', sign only.
    let txt = std::str::from_utf8(&rest[..end]).unwrap_or("0");
    signed(txt.parse::<f64>().unwrap_or(0.0))
}

/// Hex float body after `0x`. `None` when no hex digit follows.
fn parse_hex(b: &[u8]) -> Option<f64> {
    let hv = |c: u8| (c as char).to_digit(16);
    let mut i = 0;
    let mut mant: u64 = 0;
    let mut exp: i64 = 0; // power of two applied to `mant`
    let mut any = false;
    while let Some(d) = b.get(i).and_then(|&c| hv(c)) {
        any = true;
        if mant >> 60 == 0 {
            mant = mant * 16 + d as u64;
        } else {
            exp += 4;
        }
        i += 1;
    }
    if b.get(i) == Some(&b'.') {
        let mut j = i + 1;
        let mut fany = false;
        while let Some(d) = b.get(j).and_then(|&c| hv(c)) {
            fany = true;
            if mant >> 60 == 0 {
                mant = mant * 16 + d as u64;
                exp -= 4;
            }
            j += 1;
        }
        if any || fany {
            any = true;
            i = j;
        }
    }
    if !any {
        return None;
    }
    if matches!(b.get(i), Some(b'p' | b'P')) {
        let mut j = i + 1;
        let eneg = match b.get(j) {
            Some(b'-') => {
                j += 1;
                true
            }
            Some(b'+') => {
                j += 1;
                false
            }
            _ => false,
        };
        let mut e: i64 = 0;
        let start = j;
        while let Some(d) = b.get(j).filter(|c| c.is_ascii_digit()) {
            e = (e * 10 + (d - b'0') as i64).min(100_000);
            j += 1;
        }
        if j > start {
            exp += if eneg { -e } else { e };
        }
    }
    Some(ldexp(mant as f64, exp))
}

/// `mant * 2^exp`, in steps so that intermediate scales do not overflow.
fn ldexp(mut v: f64, mut exp: i64) -> f64 {
    while exp > 0 && v.is_finite() {
        let s = exp.min(1000);
        v *= 2f64.powi(s as i32);
        exp -= s;
    }
    while exp < 0 && v != 0.0 {
        let s = (-exp).min(1000);
        v /= 2f64.powi(s as i32);
        exp += s;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    fn run(a: &[&str], spec: &str) -> Vec<(i32, Option<String>, usize)> {
        let v = argv(a);
        let mut g = XGetOpt::new(&v);
        let mut out = vec![];
        for _ in 0..20 {
            let r = g.next_opt(spec);
            out.push((r.as_c_int(), g.optarg_str().map(|c| c.into_owned()), g.optind));
            if r == Opt::Eof {
                break;
            }
        }
        out
    }

    #[test]
    fn getopt_basic() {
        let r = run(&["p", "-i", "a", "-o", "b", "file"], "i:o:");
        assert_eq!(
            r,
            vec![
                (b'i' as i32, Some("a".into()), 3),
                (b'o' as i32, Some("b".into()), 5),
                (-1, None, 5)
            ]
        );
    }

    #[test]
    fn getopt_attached_and_cluster() {
        let r = run(&["p", "-ia", "-bv2"], "i:bv:");
        assert_eq!(r[0], (b'i' as i32, Some("a".into()), 2));
        assert_eq!(r[1], (b'b' as i32, None, 2));
        assert_eq!(r[2], (b'v' as i32, Some("2".into()), 3));
    }

    #[test]
    fn getopt_errors() {
        // missing argument: optind already advanced
        assert_eq!(run(&["p", "-i"], "i:")[0], (b'?' as i32, None, 2));
        // unknown letter and ':'
        assert_eq!(run(&["p", "-z"], "i:")[0].0, b'?' as i32);
        assert_eq!(run(&["p", "-:"], "i:")[0].0, b'?' as i32);
    }

    #[test]
    fn getopt_lone_dash_is_consumed() {
        assert_eq!(run(&["p", "-", "x"], "a"), vec![(-1, None, 2)]);
    }

    #[test]
    fn getopt_double_dash_help() {
        let r = run(&["p", "--help"], "-:");
        assert_eq!(r[0], (b'-' as i32, Some("help".into()), 2));
    }

    #[test]
    fn getopt_positional_stops() {
        assert_eq!(run(&["p", "x", "-a"], "a"), vec![(-1, None, 1)]);
    }

    #[test]
    fn atoi_cases() {
        assert_eq!(c_atoi("  -42xyz"), -42);
        assert_eq!(c_atoi("+7"), 7);
        assert_eq!(c_atoi("abc"), 0);
        assert_eq!(c_atoi(""), 0);
        assert_eq!(c_atoi("2147483648"), i32::MIN);
    }

    #[test]
    fn atof_cases() {
        assert_eq!(c_atof("  2.2abc"), 2.2);
        assert_eq!(c_atof("1e3"), 1000.0);
        assert_eq!(c_atof("1e"), 1.0);
        assert_eq!(c_atof(".5"), 0.5);
        assert_eq!(c_atof("."), 0.0);
        assert_eq!(c_atof("-"), 0.0);
        assert_eq!(c_atof("0x1.8p1"), 3.0);
        assert_eq!(c_atof("0xg"), 0.0);
        assert!(c_atof("nan").is_nan());
        assert_eq!(c_atof("-inf"), f64::NEG_INFINITY);
        assert_eq!(c_atof("1e999"), f64::INFINITY);
    }

    #[test]
    fn ctx_texts() {
        let c = CliCtx::new("transicc");
        assert_eq!(c.fatal_line("boom"), "[transicc fatal error]: boom\n");
        assert_eq!(c.log_line("hi").as_deref(), Some("[transicc]: hi\n"));
        c.set_verbose(-1);
        assert_eq!(c.log_line("hi"), None);
        let long = "x".repeat(400);
        assert_eq!(CliCtx::new(&long).prog_name().len(), 255);
    }

    #[test]
    fn save_block_roundtrip() {
        let p = std::env::temp_dir().join(format!("lcms_smb_{}.bin", std::process::id()));
        save_memory_block(&[1, 2, 3], p.to_str().unwrap()).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), vec![1, 2, 3]);
        std::fs::remove_file(&p).unwrap();
        let e = save_memory_block(&[1], "/nonexistent_dir_zz/x").unwrap_err();
        assert_eq!(e.message, "Cannot create '/nonexistent_dir_zz/x'");
    }
}
