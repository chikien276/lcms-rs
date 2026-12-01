//! The psicc tool: generates PostScript CSA/CRD text from a profile. C: `utils/psicc/psicc.c` (`Help`,
//! `HandleSwitches`, `GenerateCSA`, `GenerateCRD`, `main`). Unit: psicc-bin.
//!
//! The C file-level globals become [`Options`]. `exit()` becomes a [`Stop`] value and `FatalError` (exit 1)
//! becomes `Stop::Fatal`. The tool's stderr text is collected in one ordered buffer and copied to the caller's
//! writer when the run ends.
use super::common::FatalError;
use super::support::{c_atoi, open_stock_profile_with_clock, CliCtx, Opt, XGetOpt};
use lcms_core::context::Context;
use lcms_core::error::{signal_error, ErrorCode, LogSink};
use lcms_core::io::Clock;
use lcms_core::profile::Profile;
use lcms_core::ps2::{get_postscript_crd, get_postscript_csa};
use lcms_core::sig::{
    flags_gridpoints, FLAGS_BLACKPOINTCOMPENSATION, FLAGS_HIGHRESPRECALC, FLAGS_LOWRESPRECALC,
    FLAGS_NODEFAULTRESOURCEDEF, LCMS_VERSION,
};
use std::fs::File;
use std::io::{self, Write};
use std::sync::{Arc, Mutex, PoisonError};

/// C: `InitUtils("psicc")`. The prefix of every log and fatal line.
pub const PROG_NAME: &str = "psicc";

/// C: the switch string of `xgetopt` in `HandleSwitches`.
pub const SWITCHES: &str = "uUbBI:i:O:o:T:t:c:C:n:N:-:";

/// The option globals of psicc.c, with their C defaults.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// C: `cInProf`. Generates a CSA.
    pub in_profile: Option<String>,
    /// C: `cOutProf`. Generates a CRD.
    pub out_profile: Option<String>,
    /// C: `Intent`, clamped to 0..=3.
    pub intent: i32,
    /// C: `BlackPointCompensation`.
    pub black_point_compensation: bool,
    /// C: `Undecorated`.
    pub undecorated: bool,
    /// C: `PrecalcMode`. 0 low, 1 normal, 2 high resolution.
    pub precalc_mode: i32,
    /// C: `NumOfGridPoints`.
    pub num_grid_points: i32,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            in_profile: None,
            out_profile: None,
            intent: 0,
            black_point_compensation: false,
            undecorated: false,
            precalc_mode: 1,
            num_grid_points: 0,
        }
    }
}

/// How the tool stops early. C `Help` and `FatalError` call `exit` with status 0 and 1.
#[derive(Debug)]
enum Stop {
    Help,
    Fatal(FatalError),
}

fn fatal(msg: impl Into<String>) -> Stop {
    Stop::Fatal(FatalError::new(msg))
}

/// A stderr buffer shared by the tool and the library's log sink, so that their lines stay in order.
#[derive(Clone, Default)]
struct SharedBuf(Arc<Mutex<Vec<u8>>>);

impl SharedBuf {
    fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Write for SharedBuf {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// C: `MyErrorLogHandler`. Library errors go to the stderr buffer as `[psicc]: text`.
struct LogToBuf {
    cli: CliCtx,
    buf: SharedBuf,
}

impl LogSink for LogToBuf {
    fn log(&self, _code: ErrorCode, msg: &str) {
        if let Some(line) = self.cli.log_line(msg) {
            let _ = self.buf.clone().write_all(line.as_bytes());
        }
    }
}

/// The text of C `Help`, written to `w`.
pub fn write_help(w: &mut dyn Write) -> io::Result<()> {
    let version = LCMS_VERSION as f64 / 1000.0;
    write!(w, "Little CMS ICC PostScript generator - v2.1 [LittleCMS {:.2}]\n", version)?;
    w.write_all(b"Copyright (c) 1998-2026 Marti Maria Saguer. See COPYING file for details.\n\n")?;
    w.write_all(b"usage: psicc [flags] [<Output file>]\n\n")?;
    w.write_all(b"flags:\n\n")?;
    w.write_all(b"-i<profile> - Input profile: Generates Color Space Array (CSA)\n")?;
    w.write_all(b"-o<profile> - Output profile: Generates Color Rendering Dictionary(CRD)\n")?;
    w.write_all(b"-t<0,1,2,3> - Intent (0=Perceptual, 1=Colorimetric, 2=Saturation, 3=Absolute)\n")?;
    w.write_all(b"-b - Black point compensation (CRD only)\n")?;
    w.write_all(b"-u - Do NOT generate resource name on CRD\n")?;
    w.write_all(b"-c<0,1,2> - Precision (0=LowRes, 1=Normal (default), 2=Hi-res) (CRD only)\n")?;
    w.write_all(b"-n<gridpoints> - Alternate way to set precision, number of CLUT points (CRD only)\n")?;
    w.write_all(b"\n")?;
    w.write_all(b"If no output file is specified, output goes to stdout.\n\n")?;
    w.write_all(
        b"This program is intended to be a demo of the little cms\n\
engine. Both lcms and this program are freeware. You can\n\
obtain both in source code at https://www.littlecms.com\n\
For suggestions, comments, bug reports etc. send mail to\n\
info@littlecms.com\n\n",
    )
}

fn help(w: &mut dyn Write) -> Stop {
    let _ = write_help(w);
    Stop::Help
}

/// C: `HandleSwitches`. Returns the index of the first positional argument (C's `xoptind`).
fn parse_switches(argv: &[String], opts: &mut Options, err: &mut dyn Write) -> Result<usize, Stop> {
    let mut g = XGetOpt::new(argv);
    loop {
        let letter = match g.next_opt(SWITCHES) {
            Opt::Eof => break,
            Opt::Error => return Err(unknown_option()),
            Opt::Letter(c) => c,
        };
        let arg = g.optarg_str().map(|s| s.into_owned()).unwrap_or_default();
        match letter {
            b'-' => {
                if arg == "help" {
                    return Err(help(err));
                }
                return Err(unknown_option());
            }
            b'i' | b'I' => opts.in_profile = Some(arg),
            b'o' | b'O' => opts.out_profile = Some(arg),
            b'b' | b'B' => opts.black_point_compensation = true,
            b't' | b'T' => opts.intent = c_atoi(&arg).clamp(0, 3),
            b'u' | b'U' => opts.undecorated = true,
            b'c' | b'C' => {
                opts.precalc_mode = c_atoi(&arg);
                if !(0..=2).contains(&opts.precalc_mode) {
                    return Err(fatal(format!("ERROR: Unknown precalc mode '{}'", opts.precalc_mode)));
                }
            }
            b'n' | b'N' => {
                if opts.precalc_mode != 1 {
                    return Err(fatal("Precalc mode already specified"));
                }
                opts.num_grid_points = c_atoi(&arg);
            }
            _ => return Err(unknown_option()),
        }
    }
    Ok(g.optind)
}

fn unknown_option() -> Stop {
    fatal("Unknown option - run without args to see valid ones.\n")
}

/// C: `OpenStockProfile(0, name)`. The library returns the open error, so the tool signals it on the context, as
/// C's `cmsSignalError` does.
fn open_profile(ctx: &Context, clock: &dyn Clock, name: &str) -> Option<Profile> {
    match open_stock_profile_with_clock(ctx, clock, Some(name)) {
        Ok(p) => Some(p),
        Err(e) => {
            let _ = signal_error(ctx, e.code, &e.msg);
            None
        }
    }
}

/// C's `fprintf(OutFile, "%s", Buffer)`: the text stops at the first NUL.
fn c_string_prefix(buf: &[u8]) -> &[u8] {
    &buf[..buf.iter().position(|&b| b == 0).unwrap_or(buf.len())]
}

/// C: `GenerateCSA`. Two calls to `cmsGetPostScriptCSA`, one to measure and one to fill.
fn generate_csa(ctx: &Context, clock: &dyn Clock, opts: &Options, out: &mut dyn Write) -> io::Result<()> {
    let Some(name) = opts.in_profile.as_deref() else { return Ok(()) };
    let Some(profile) = open_profile(ctx, clock, name) else { return Ok(()) };
    let intent = opts.intent as u32;

    let n = get_postscript_csa(&profile, intent, 0, None) as usize;
    if n == 0 {
        return Ok(());
    }
    let mut buffer = vec![0u8; n + 1];
    get_postscript_csa(&profile, intent, 0, Some(&mut buffer[..n]));
    out.write_all(c_string_prefix(&buffer))
}

/// C: `GenerateCRD`.
fn generate_crd(ctx: &Context, clock: &dyn Clock, opts: &Options, out: &mut dyn Write) -> Result<(), Stop> {
    let Some(name) = opts.out_profile.as_deref() else { return Ok(()) };
    let Some(profile) = open_profile(ctx, clock, name) else { return Ok(()) };

    let mut flags = 0u32;
    if opts.black_point_compensation {
        flags |= FLAGS_BLACKPOINTCOMPENSATION;
    }
    if opts.undecorated {
        flags |= FLAGS_NODEFAULTRESOURCEDEF;
    }
    match opts.precalc_mode {
        0 => flags |= FLAGS_LOWRESPRECALC,
        2 => flags |= FLAGS_HIGHRESPRECALC,
        1 => {
            if opts.num_grid_points > 0 {
                flags |= flags_gridpoints(opts.num_grid_points as u32);
            }
        }
        m => return Err(fatal(format!("ERROR: Unknown precalculation mode '{}'", m))),
    }

    let intent = opts.intent as u32;
    let n = get_postscript_crd(&profile, intent, flags, None, clock) as usize;
    if n == 0 {
        return Ok(());
    }
    let mut buffer = vec![0u8; n + 1];
    get_postscript_crd(&profile, intent, flags, Some(&mut buffer[..n]), clock);
    let _ = out.write_all(c_string_prefix(&buffer));
    Ok(())
}

/// C: `main` after `InitUtils`.
fn execute(
    argv: &[String],
    clock: &dyn Clock,
    ctx: &Context,
    stdout: &mut Vec<u8>,
    err: &mut SharedBuf,
) -> Result<(), Stop> {
    let mut opts = Options::default();
    let first = parse_switches(argv, &mut opts, err)?;
    let nargs = argv.len().saturating_sub(first);
    if nargs != 0 && nargs != 1 {
        return Err(help(err));
    }
    if opts.in_profile.is_none() && opts.out_profile.is_none() {
        return Err(help(err));
    }

    // C: `fopen(argv[xoptind], "wt")`, before any profile is opened, so the file exists even when generation fails.
    // DIVERGENCE(psicc-bin): C crashes in `fprintf(NULL, ...)` when the file cannot be created and there is output.
    // Here the output is dropped and the status is 0.
    let mut file: Option<File> = if nargs == 1 { File::create(&argv[first]).ok() } else { None };
    let mut sink: Vec<u8> = Vec::new();
    let target: &mut Vec<u8> = if nargs == 1 { &mut sink } else { stdout };

    let r = (|| {
        if opts.in_profile.is_some() {
            let _ = generate_csa(ctx, clock, &opts, target);
        }
        if opts.out_profile.is_some() {
            generate_crd(ctx, clock, &opts, target)?;
        }
        Ok(())
    })();

    if let Some(f) = file.as_mut() {
        let _ = f.write_all(&sink);
    }
    r
}

/// Runs psicc with `argv` (`argv[0]` is the program name, as in C). Writes the stdout and stderr text to `out` and
/// `err`, and returns the exit status. The date in a CRD header, and the creation date of stock profiles, come from
/// `clock`.
///
/// DIVERGENCE(psicc-bin): C writes each stream as it goes. Here stdout is written, and stderr flushed, when this
/// function returns. Each stream's bytes match C; only the interleaving between the two streams can differ.
pub fn run(argv: &[String], clock: &dyn Clock, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let cli = CliCtx::new(PROG_NAME);
    let errbuf = SharedBuf::default();
    let mut ctx = Context::new();
    ctx.set_log_sink(Some(Arc::new(LogToBuf { cli: cli.clone(), buf: errbuf.clone() })));

    let mut stdout = Vec::new();
    let mut errw = errbuf.clone();
    let status = match execute(argv, clock, &ctx, &mut stdout, &mut errw) {
        Ok(()) | Err(Stop::Help) => 0,
        Err(Stop::Fatal(e)) => {
            let _ = errw.write_all(cli.fatal_line(&e.message).as_bytes());
            1
        }
    };
    let _ = out.write_all(&stdout);
    let _ = err.write_all(&errbuf.take());
    status
}

#[cfg(test)]
mod tests {
    use super::*;
    use lcms_core::io::FixedClock;
    use lcms_core::types::DateTime;

    fn run_capture(a: &[&str]) -> (i32, String, String) {
        let argv: Vec<String> = std::iter::once("psicc").chain(a.iter().copied()).map(String::from).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let rc = run(&argv, &FixedClock(DateTime::default()), &mut out, &mut err);
        (rc, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    #[test]
    fn no_args_prints_help_and_exits_zero() {
        let (rc, out, err) = run_capture(&[]);
        assert_eq!(rc, 0);
        assert!(out.is_empty());
        assert!(err.starts_with("Little CMS ICC PostScript generator - v2.1 [LittleCMS 2.20]\n"));
        assert!(err.ends_with("info@littlecms.com\n\n"));
    }

    #[test]
    fn precalc_errors_match_c_text() {
        let (rc, _, err) = run_capture(&["-c9"]);
        assert_eq!((rc, err.as_str()), (1, "[psicc fatal error]: ERROR: Unknown precalc mode '9'\n"));
        let (rc, _, err) = run_capture(&["-c0", "-n33"]);
        assert_eq!((rc, err.as_str()), (1, "[psicc fatal error]: Precalc mode already specified\n"));
    }

    #[test]
    fn intent_is_clamped() {
        let argv: Vec<String> = ["psicc", "-t9", "-t-4"].iter().map(|s| s.to_string()).collect();
        let mut o = Options::default();
        let mut e = Vec::new();
        parse_switches(&argv, &mut o, &mut e).unwrap_or_else(|_| panic!());
        assert_eq!(o.intent, 0);
    }

    #[test]
    fn csa_for_srgb_is_postscript() {
        let (rc, out, _) = run_capture(&["-i*sRGB"]);
        assert_eq!(rc, 0);
        assert!(out.contains("CIEBased"), "{out}");
    }
}
