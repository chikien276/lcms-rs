//! The linkicc tool: links profiles into one device-link profile. C: `utils/linkicc/linkicc.c` (`Help`,
//! `HandleSwitches`, `SetTextTags`, `main`). Unit: linkicc-bin.
//!
//! The C file-level globals become [`Options`]. `exit()` becomes a [`Stop`] value, and `FatalError` (exit 1) becomes
//! `Stop::Fatal`. Every line the tool prints, including the library's log lines, goes to one ordered stderr buffer and
//! is copied to the caller's writers at the end. C's `cmsSetAdaptationState` global becomes the context's adaptation
//! state, and the creation date comes from the injected clock.
use super::common::{print_profile_information, write_builtins, write_rendering_intents, FatalError};
use super::support::{c_atof, c_atoi, open_stock_profile_with_clock, CliCtx, Opt, XGetOpt};
use crate::io::open_io_handler_from_file;
use lcms_core::context::Context;
use lcms_core::error::{signal_error, ErrorCode, LogSink};
use lcms_core::format::PixelFormat;
use lcms_core::io::{close_io_handler, Clock};
use lcms_core::named::Mlu;
use lcms_core::profile::Profile;
use lcms_core::sig::{
    flags_gridpoints, ColorSpaceSig, TagSig, FLAGS_8BITS_DEVICELINK, FLAGS_BLACKPOINTCOMPENSATION,
    FLAGS_CLUT_POST_LINEARIZATION, FLAGS_CLUT_PRE_LINEARIZATION, FLAGS_GUESSDEVICECLASS,
    FLAGS_HIGHRESPRECALC, FLAGS_KEEP_SEQUENCE, FLAGS_LOWRESPRECALC, FLAGS_NOOPTIMIZE, LCMS_VERSION,
};
use lcms_core::tagtypes::TagValue;
use lcms_core::virt::devicelink::transform_to_device_link_with_clock;
use lcms_core::virt::sampled::create_ink_limiting_device_link_with_clock;
use lcms_core::xform::Transform;
use std::fs;
use std::io::{self, Write};
use std::sync::{Arc, Mutex, PoisonError};

/// C: `InitUtils("linkicc")`. The prefix of every log and fatal line.
pub const PROG_NAME: &str = "linkicc";

/// C: the switch string of `xgetopt` in `HandleSwitches`.
pub const SWITCHES: &str = "a:A:BbC:c:D:d:h:H:k:K:lLn:N:O:o:r:R:T:t:V:v:xX8y:Y:-:";

/// C: the `-k` upper bound, and the default ink limit (no limiting).
const NO_INK_LIMIT: f64 = 400.0;

/// The option globals of linkicc.c, with their C defaults.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// C: `Description`.
    pub description: String,
    /// C: `Copyright`.
    pub copyright: String,
    /// C: `Intent`, from `atoi` and not validated here.
    pub intent: i32,
    /// C: `cOutProf`.
    pub out_profile: String,
    /// C: `PrecalcMode`. 0 low, 1 normal, 2 high resolution.
    pub precalc_mode: i32,
    /// C: `NumOfGridPoints`.
    pub num_grid_points: i32,
    /// C: `ObserverAdaptationState`.
    pub adaptation_state: f64,
    /// C: `BlackPointCompensation`.
    pub black_point_compensation: bool,
    /// C: `InkLimit`, in percent.
    pub ink_limit: f64,
    /// C: `lUse8bits`.
    pub use_8bits: bool,
    /// C: `TagResult` (`-x`, guess the device class).
    pub tag_result: bool,
    /// C: `KeepLinearization`.
    pub keep_linearization: bool,
    /// C: `Version`, the profile version passed to `cmsTransform2DeviceLink`.
    pub version: f64,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            description: "Devicelink profile".to_string(),
            copyright: "No copyright, use freely".to_string(),
            intent: 0,
            out_profile: "devicelink.icc".to_string(),
            precalc_mode: 1,
            num_grid_points: 0,
            adaptation_state: 1.0,
            black_point_compensation: false,
            ink_limit: NO_INK_LIMIT,
            use_8bits: false,
            tag_result: false,
            keep_linearization: false,
            version: 4.3,
        }
    }
}

/// How the tool stops early. C `Help` and `FatalError` both call `exit`, with status 0 and 1.
#[derive(Debug)]
enum Stop {
    /// Help was printed, and C exits with status 0.
    Help,
    /// C `FatalError`: the message is printed as `[linkicc fatal error]: msg` and the status is 1.
    Fatal(FatalError),
}

fn fatal(msg: impl Into<String>) -> Stop {
    Stop::Fatal(FatalError::new(msg))
}

fn unknown_option() -> Stop {
    fatal("Unknown option - run without args to see valid ones.\n")
}

/// A stderr buffer shared by the tool and the library's log sink, so that their lines stay in order.
#[derive(Clone, Default)]
struct SharedBuf(Arc<Mutex<Vec<u8>>>);

impl SharedBuf {
    fn push(&self, bytes: &[u8]) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).extend_from_slice(bytes);
    }

    fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Write for SharedBuf {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.push(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// C: `MyErrorLogHandler`, installed by `InitUtils`. Library errors go to the stderr buffer as `[linkicc]: text`.
struct LogToBuf {
    cli: CliCtx,
    buf: SharedBuf,
}

impl LogSink for LogToBuf {
    fn log(&self, _code: ErrorCode, msg: &str) {
        if let Some(line) = self.cli.log_line(msg) {
            self.buf.push(line.as_bytes());
        }
    }
}

/// C: `Help(level)`. The manual, on stderr. C exits with status 0 afterwards, which the caller reports as [`Stop::Help`].
fn help(ctx: &Context, w: &mut dyn Write) -> Stop {
    let _ = write_help(ctx, w);
    Stop::Help
}

/// The text of C `Help`, written to `w`.
pub fn write_help(ctx: &Context, w: &mut dyn Write) -> io::Result<()> {
    let version = LCMS_VERSION as f64 / 1000.0;
    write!(w, "Little CMS ICC device link generator - v3.3 [LittleCMS {:.2}]\n", version)?;
    w.write_all(b"Copyright (c) 1998-2026 Marti Maria Saguer. See COPYING file for details.\n\n")?;

    w.write_all(b"\nlinkicc: Links profiles into a single devicelink.\n")?;

    w.write_all(b"\n")?;
    w.write_all(b"usage: linkicc [flags] <profiles>\n\n")?;
    w.write_all(b"flags:\n\n")?;
    w.write_all(b"-o<profile> - Output devicelink profile. [defaults to 'devicelink.icc']\n")?;

    write_rendering_intents(ctx, w)?;

    w.write_all(b"-c<0,1,2> - Precision (0=LowRes, 1=Normal, 2=Hi-res) [defaults to 1]\n")?;
    w.write_all(b"-n<gridpoints> - Alternate way to set precision, number of CLUT points\n")?;
    w.write_all(b"-d<description> - description text (quotes can be used)\n")?;
    w.write_all(b"-y<copyright> - copyright notice (quotes can be used)\n")?;

    w.write_all(b"\n-k<0..400> - Ink-limiting in % (CMYK only)\n")?;
    w.write_all(b"-8 - Creates 8-bit devicelink\n")?;
    w.write_all(b"-x - Creatively, guess deviceclass of resulting profile.\n")?;
    w.write_all(b"-b - Black point compensation\n")?;
    w.write_all(b"-a<0..1> - Observer adaptation state (abs.col. only)\n\n")?;
    w.write_all(b"-l - Use linearization curves (may affect accuracy)\n")?;
    w.write_all(b"-r<v.r> - Profile version. (CAUTION: may change the profile implementation)\n")?;
    w.write_all(b"\n")?;
    w.write_all(b"Colorspaces must be paired except Lab/XYZ, that can be interchanged.\n\n")?;

    write_builtins(w)?;

    w.write_all(
        b"\nExamples:\n\n\
To create 'devicelink.icm' from a.icc to b.icc:\n\
\tlinkicc a.icc b.icc\n\n\
To create 'out.icc' from sRGB to cmyk.icc:\n\
\tlinkicc -o out.icc *sRGB cmyk.icc\n\n\
To create a sRGB input profile working in Lab:\n\
\tlinkicc -x -o sRGBLab.icc *sRGB *Lab\n\n\
To create a XYZ -> sRGB output profile:\n\
\tlinkicc -x -o sRGBLab.icc *XYZ *sRGB\n\n\
To create a abstract profile doing softproof for cmyk.icc:\n\
\tlinkicc -t1 -x -o softproof.icc *Lab cmyk.icc cmyk.icc *Lab\n\n\
To create a 'grayer' sRGB input profile:\n\
\tlinkicc -x -o grayer.icc *sRGB gray.icc gray.icc *Lab\n\n\
To embed ink limiting into a cmyk output profile:\n\
\tlinkicc -x -o cmyklimited.icc -k 250 cmyk.icc *Lab\n\n",
    )?;

    w.write_all(
        b"This program is intended to be a demo of the Little CMS\n\
color engine. Both lcms and this program are open source.\n\
You can obtain both in source code at https://www.littlecms.com\n\
For suggestions, comments, bug reports etc. send mail to\n\
info@littlecms.com\n\n",
    )
}

/// C: `HandleSwitches`. Parses the switches into `opts` and returns the index of the first profile argument
/// (C's `xoptind`). `-v` sets the log verbosity on `cli` as C sets `Verbose`.
fn parse_switches(
    argv: &[String],
    opts: &mut Options,
    ctx: &Context,
    cli: &CliCtx,
    err: &mut dyn Write,
) -> Result<usize, Stop> {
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
                    return Err(help(ctx, err));
                }
                return Err(unknown_option());
            }
            b'a' | b'A' => {
                opts.adaptation_state = c_atof(&arg);
                if opts.adaptation_state < 0.0 || opts.adaptation_state > 1.0 {
                    return Err(fatal("Adaptation state should be 0..1"));
                }
            }
            b'b' | b'B' => opts.black_point_compensation = true,
            b'c' | b'C' => {
                opts.precalc_mode = c_atoi(&arg);
                if !(0..=2).contains(&opts.precalc_mode) {
                    return Err(fatal(format!("Unknown precalc mode '{}'", opts.precalc_mode)));
                }
            }
            b'd' | b'D' => opts.description = arg,
            b'h' | b'H' => return Err(help(ctx, err)),
            b'k' | b'K' => {
                opts.ink_limit = c_atof(&arg);
                if opts.ink_limit < 0.0 || opts.ink_limit > NO_INK_LIMIT {
                    return Err(fatal("Ink limit must be 0%..400%"));
                }
            }
            b'l' | b'L' => opts.keep_linearization = true,
            b'n' | b'N' => {
                if opts.precalc_mode != 1 {
                    return Err(fatal("Precalc mode already specified"));
                }
                opts.num_grid_points = c_atoi(&arg);
            }
            b'o' | b'O' => opts.out_profile = arg,
            b'r' | b'R' => {
                opts.version = c_atof(&arg);
                if opts.version < 2.0 || opts.version > 4.3 {
                    let _ = err
                        .write_all(b"WARNING: lcms was not aware of this version, tag types may be wrong!\n");
                }
            }
            b't' | b'T' => opts.intent = c_atoi(&arg),
            b'V' | b'v' => {
                let v = c_atoi(&arg);
                cli.set_verbose(v);
                if !(0..=3).contains(&v) {
                    return Err(fatal(format!("Unknown verbosity level '{}'", v)));
                }
            }
            b'8' => opts.use_8bits = true,
            b'y' | b'Y' => opts.copyright = arg,
            b'x' | b'X' => opts.tag_result = true,
            _ => return Err(unknown_option()),
        }
    }
    Ok(g.optind)
}

/// C: `SetTextTags`. Writes the `en/US` description and copyright. As in C, the result is ignored by the caller, and
/// a failed step skips the ones after it.
fn set_text_tags(p: &mut Profile, description: &[u8], copyright: &[u8]) {
    let mut desc = Mlu::alloc(1);
    let mut copy = Mlu::alloc(1);
    if !desc.set_ascii(b"en", b"US", description) || !copy.set_ascii(b"en", b"US", copyright) {
        return;
    }
    if p.write_tag(TagSig::PROFILE_DESCRIPTION, Some(TagValue::Mlu(desc))).is_err() {
        return;
    }
    let _ = p.write_tag(TagSig::COPYRIGHT, Some(TagValue::Mlu(copy)));
}

/// C: `cmsOpenProfileFromFile` as reached through `OpenStockProfile`. The library returns the error and does not log
/// it, so the tool signals it on the context, as C's `cmsSignalError` does.
fn open_profile(ctx: &Context, clock: &dyn Clock, name: &str) -> Option<Profile> {
    match open_stock_profile_with_clock(ctx, clock, Some(name)) {
        Ok(p) => Some(p),
        Err(e) => {
            let _ = signal_error(ctx, e.code, &e.msg);
            None
        }
    }
}

/// C: `cmsCreateInkLimitingDeviceLink`, with the errors C signals before it returns NULL. The library does not log
/// the range check, which C reports and then clamps the limit for.
fn ink_limit_profile(ctx: &Context, clock: &dyn Clock, ending: ColorSpaceSig, limit: f64) -> Option<Profile> {
    if ending == ColorSpaceSig::CMYK && (limit < 1.0 || limit > 400.0) {
        let _ = signal_error(ctx, ErrorCode::Range, "InkLimiting: Limit should be between 1..400");
    }
    match create_ink_limiting_device_link_with_clock(ctx, clock, ending, limit) {
        Ok(p) => Some(p),
        Err(e) => {
            let _ = signal_error(ctx, e.code, &e.msg);
            None
        }
    }
}

/// C: `cmsSaveProfileToFile`, with the library's save error signalled on the context as C does. The file is removed
/// when the save fails, as in the library's own file save.
fn save_profile(ctx: &Context, p: &Profile, path: &str, clock: &dyn Clock) -> bool {
    let mut io = match open_io_handler_from_file(path, "w") {
        Ok(io) => io,
        Err(_) => {
            let _ = signal_error(ctx, ErrorCode::File, &format!("Couldn't create '{}'", path));
            return false;
        }
    };
    let saved = match p.save_to_io(&mut io, clock) {
        Ok(n) => n != 0,
        Err(e) => {
            let _ = signal_error(ctx, e.code, &e.msg);
            false
        }
    };
    close_io_handler(io);
    if !saved {
        // C ignores the result of remove() here.
        let _ = fs::remove_file(path);
    }
    saved
}

/// C: `main` after `InitUtils`. Returns `Ok` when the program ends with status 0, which includes the help exit
/// (reported separately as `Stop::Help`) and a profile that cannot be opened (C returns 0 without a message).
fn execute(
    argv: &[String],
    clock: &dyn Clock,
    ctx: &Context,
    cli: &CliCtx,
    out: &mut Vec<u8>,
    err: &mut SharedBuf,
) -> Result<(), Stop> {
    let mut opts = Options::default();
    let first = parse_switches(argv, &mut opts, ctx, cli, &mut err.clone())?;
    let names = &argv[first.min(argv.len())..];

    if names.is_empty() {
        return Err(help(ctx, &mut err.clone()));
    }
    if names.len() > 255 {
        return Err(fatal("Holy profile! what are you trying to do with so many profiles!?"));
    }

    // Open all profiles. `None` marks a slot C fills with NULL (the ink-limiting profile that failed).
    let mut chain: Vec<Option<Profile>> = Vec::with_capacity(names.len() + 1);
    for name in names {
        match open_profile(ctx, clock, name) {
            Some(p) => {
                if cli.verbose() >= 1 {
                    let _ = print_profile_information(Some(&p), cli.verbose(), out, &mut err.clone());
                }
                chain.push(Some(p));
            }
            // C: `goto Cleanup` with rc 0.
            None => return Ok(()),
        }
    }

    // Ink limiting is appended after the last profile, judged by that profile's colour space.
    if opts.ink_limit != NO_INK_LIMIT {
        let ending =
            chain.last().and_then(|slot| slot.as_ref()).map(Profile::color_space).unwrap_or(ColorSpaceSig(0));
        chain.push(ink_limit_profile(ctx, clock, ending, opts.ink_limit));
    }

    let mut flags = FLAGS_KEEP_SEQUENCE;
    match opts.precalc_mode {
        0 => flags |= FLAGS_LOWRESPRECALC,
        2 => flags |= FLAGS_HIGHRESPRECALC,
        1 => {
            if opts.num_grid_points > 0 {
                flags |= flags_gridpoints(opts.num_grid_points as u32);
            }
        }
        m => return Err(fatal(format!("Unknown precalculation mode '{}'", m))),
    }
    if opts.black_point_compensation {
        flags |= FLAGS_BLACKPOINTCOMPENSATION;
    }
    if opts.tag_result {
        flags |= FLAGS_GUESSDEVICECLASS;
    }
    if opts.keep_linearization {
        flags |= FLAGS_CLUT_PRE_LINEARIZATION | FLAGS_CLUT_POST_LINEARIZATION;
    }
    if opts.use_8bits {
        flags |= FLAGS_8BITS_DEVICELINK;
    }

    // C: cmsSetAdaptationState, a process global. Here it is a setting of the context used for the transform.
    let _ = ctx.set_adaptation_state(opts.adaptation_state);

    // C: cmsCreateMultiprofileTransform, with format 0 (the transform only feeds the device link).
    if chain.len() > 255 {
        let _ = signal_error(
            ctx,
            ErrorCode::Range,
            &format!("Wrong number of profiles. 1..255 expected, {} found.", chain.len()),
        );
        return Err(fatal("Transform creation failed"));
    }
    let mut refs: Vec<&Profile> = Vec::with_capacity(chain.len());
    for slot in &chain {
        match slot {
            Some(p) => refs.push(p),
            None => {
                let _ = signal_error(ctx, ErrorCode::Null, "NULL input profiles on transform");
                return Err(fatal("Transform creation failed"));
            }
        }
    }
    let mut xform = Transform::new_multiprofile(
        ctx,
        &refs,
        PixelFormat(0),
        PixelFormat(0),
        opts.intent as u32,
        flags | FLAGS_NOOPTIMIZE,
    )
    .map_err(|_| fatal("Transform creation failed"))?;

    let mut dl = transform_to_device_link_with_clock(&mut xform, clock, opts.version, flags)
        .map_err(|_| fatal("Devicelink creation failed"))?;

    set_text_tags(&mut dl, opts.description.as_bytes(), opts.copyright.as_bytes());
    dl.set_header_rendering_intent(opts.intent as u32);

    if save_profile(ctx, &dl, &opts.out_profile, clock) {
        if cli.verbose() > 0 {
            // C: fprintf(stderr, "Ok"), with no newline.
            let _ = err.write_all(b"Ok");
        }
        Ok(())
    } else {
        Err(fatal("Error saving file!"))
    }
}

/// Runs linkicc with `argv` (`argv[0]` is the program name, as in C). Writes the stdout and stderr text to `out` and
/// `err`, and returns the exit status. The device link's creation date comes from `clock`, and the tool writes the
/// profile named by `-o` (default `devicelink.icc`).
///
/// DIVERGENCE(linkicc-bin): C writes each stream as it goes. Here stdout is written, and stderr flushed, when this
/// function returns. Each stream's bytes match C; only the interleaving between the two streams can differ.
pub fn run(argv: &[String], clock: &dyn Clock, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let cli = CliCtx::new(PROG_NAME);
    let errbuf = SharedBuf::default();
    let mut ctx = Context::new();
    ctx.set_log_sink(Some(Arc::new(LogToBuf { cli: cli.clone(), buf: errbuf.clone() })));

    let mut stdout = Vec::new();
    let mut errw = errbuf.clone();
    let status = match execute(argv, clock, &ctx, &cli, &mut stdout, &mut errw) {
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

    fn args(a: &[&str]) -> Vec<String> {
        std::iter::once("linkicc").chain(a.iter().copied()).map(String::from).collect()
    }

    fn run_capture(a: &[&str]) -> (i32, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let clock = FixedClock(DateTime::default());
        let rc = run(&args(a), &clock, &mut out, &mut err);
        (rc, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    #[test]
    fn no_profiles_prints_help_and_exits_zero() {
        let (rc, out, err) = run_capture(&[]);
        assert_eq!(rc, 0);
        assert!(out.is_empty());
        assert!(err.starts_with("Little CMS ICC device link generator - v3.3 [LittleCMS 2.20]\n"));
        assert!(err.ends_with("info@littlecms.com\n\n"));
    }

    #[test]
    fn help_switch_exits_zero_without_further_parsing() {
        let (rc, _, err) = run_capture(&["-h", "-Z"]);
        assert_eq!(rc, 0);
        assert!(err.contains("usage: linkicc"));
        let (rc2, _, err2) = run_capture(&["--help"]);
        assert_eq!(rc2, 0);
        assert!(err2.contains("usage: linkicc"));
    }

    #[test]
    fn unknown_option_is_fatal() {
        let (rc, out, err) = run_capture(&["-Z"]);
        assert_eq!(rc, 1);
        assert!(out.is_empty());
        assert_eq!(err, "[linkicc fatal error]: Unknown option - run without args to see valid ones.\n\n");
    }

    #[test]
    fn switch_range_errors_match_c_text() {
        let cases: [(&[&str], &str); 7] = [
            (&["-a", "1.5"], "[linkicc fatal error]: Adaptation state should be 0..1\n"),
            (&["-c9"], "[linkicc fatal error]: Unknown precalc mode '9'\n"),
            (&["-c0", "-n33"], "[linkicc fatal error]: Precalc mode already specified\n"),
            (&["-k", "500"], "[linkicc fatal error]: Ink limit must be 0%..400%\n"),
            (&["-v9"], "[linkicc fatal error]: Unknown verbosity level '9'\n"),
            (&["--foo"], "[linkicc fatal error]: Unknown option - run without args to see valid ones.\n\n"),
            (&["-d"], "[linkicc fatal error]: Unknown option - run without args to see valid ones.\n\n"),
        ];
        for (a, want) in cases {
            let (rc, _, err) = run_capture(a);
            assert_eq!(rc, 1, "{:?}", a);
            assert_eq!(err, want, "{:?}", a);
        }
    }

    #[test]
    fn rendering_version_warning_is_not_fatal() {
        // The profile is missing, so the run ends with status 0 after the warning. Open errors print nothing here.
        let (rc, _, err) = run_capture(&["-r", "5.0", "/nonexistent/lcms_linkicc_unit.icc"]);
        assert_eq!(rc, 0);
        assert!(err.starts_with("WARNING: lcms was not aware of this version, tag types may be wrong!\n"));
    }

    #[test]
    fn missing_profile_returns_zero_with_library_message() {
        let (rc, out, err) = run_capture(&["/nonexistent/lcms_linkicc_unit.icc"]);
        assert_eq!(rc, 0);
        assert!(out.is_empty());
        assert!(err.starts_with("[linkicc]: "), "{err}");
        assert!(!err.contains("fatal"));
    }

    #[test]
    fn too_many_profiles_is_fatal() {
        let many: Vec<&str> = std::iter::repeat("*sRGB").take(256).collect();
        let (rc, _, err) = run_capture(&many);
        assert_eq!(rc, 1);
        assert_eq!(
            err,
            "[linkicc fatal error]: Holy profile! what are you trying to do with so many profiles!?\n"
        );
    }

    #[test]
    fn default_options_match_c() {
        let o = Options::default();
        assert_eq!(o.description, "Devicelink profile");
        assert_eq!(o.copyright, "No copyright, use freely");
        assert_eq!(o.intent, 0);
        assert_eq!(o.out_profile, "devicelink.icc");
        assert_eq!(o.precalc_mode, 1);
        assert_eq!(o.adaptation_state, 1.0);
        assert_eq!(o.ink_limit, 400.0);
        assert_eq!(o.version, 4.3);
    }
}
