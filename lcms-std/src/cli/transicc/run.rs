//! The transicc command-line tool: the banner and help, the stdin reader, the named-color index, the CGATS input and
//! output files, and the main conversion loop. C: `utils/transicc/transicc.c` `Help`, `GetLine`, `GetIndex`,
//! `TakeFloatValues`, `OpenCGATSFiles` and `main`. Unit: transicc-bin.
//!
//! The option parsing, transform setup and result printing are in the parent module ([`handle_switches`],
//! [`open_transforms`] and the `Session` print methods). The CGATS value functions are in `cgats`. This module keeps the
//! C control flow: which input is read, when the transform runs, which output is printed, and which exit status comes
//! out.
//!
//! The process streams are arguments: [`run`] takes stdin as a `BufRead`, stdout and stderr as `Write`, and whether
//! stdin is a terminal. The terminal flag only controls the prompts, as `xisatty(stdin)` does in C. `exit()` becomes a
//! [`Stop`] value. A library log line goes through the same stderr order as the tool's own text.
use super::cgats::{put_cgats_values, set_output_data_format, take_cgats_values, CgatsOpts, CgatsState};
use super::{handle_switches, open_transforms, OpenError, Parsed, PixelInput, Session};
use crate::cgats::{load_file, save_file};
use crate::cli::common::{write_builtins, write_rendering_intents, FatalError};
use crate::cli::support::{c_atof, c_atoi, CliCtx};
use lcms_core::cgats::types::It8;
use lcms_core::context::Context;
use lcms_core::error::{signal_error, ErrorCode, LogSink};
use lcms_core::pcs::spaces::channels_of_color_space;
use lcms_core::sig::LCMS_VERSION;
use lcms_core::types::MAX_CHANNELS;
use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex, PoisonError};

/// C: `InitUtils("transicc")`. The prefix of every log and fatal line.
pub const PROG_NAME: &str = "transicc";

/// C: `scanf("%4095s", Buffer)`. The longest token one read takes. The rest of a longer token stays in the input.
const SCAN_WIDTH: usize = 4095;

/// C: `strncpy(CGATSoutFilename, argv, cmsMAX_PATH - 1)`.
const PATH_CAP: usize = 255;

/// The bytes of one pixel in the transform input: `MAX_CHANNELS` doubles.
const IN_BYTES: usize = MAX_CHANNELS * 8;

/// Process exit status of the tool, as C `main` and `exit` give it.
#[derive(Debug)]
enum Stop {
    /// C `exit(0)` from `GetLine`: end of input, or a token that starts with `q` or `Q`. Not an error.
    Quit,
    /// C `FatalError`: the message is printed as `[transicc fatal error]: msg` and the status is 1.
    Fatal(FatalError),
    /// C returned 1 from `main` with no message of its own (`OpenTransforms` returned FALSE).
    Status(i32),
}

fn fatal(msg: impl Into<String>) -> Stop {
    Stop::Fatal(FatalError::new(msg))
}

/// The banner of `main`, written before anything else. C prints it with `%2.2f` of the encoded version.
fn banner() -> String {
    format!(
        "LittleCMS ColorSpace conversion calculator - 5.1 [LittleCMS {:.2}]\n\
         Copyright (c) 1998-2026 Marti Maria Saguer. See COPYING file for details.\n",
        LCMS_VERSION as f64 / 1000.0
    )
}

/// A byte buffer shared by the log sink and the tool. Library log lines are pushed here, and [`Io::sync`] moves
/// them to stderr in order with the tool's own text.
#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Shared {
    fn push(&self, bytes: &[u8]) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).extend_from_slice(bytes);
    }

    fn take(&self) -> Vec<u8> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Write for Shared {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.push(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// C: `MyErrorLogHandler`, installed by `InitUtils`. A library error becomes `[transicc]: text` on stderr.
struct LogToBuf {
    cli: CliCtx,
    buf: Shared,
}

impl LogSink for LogToBuf {
    fn log(&self, _code: ErrorCode, msg: &str) {
        if let Some(line) = self.cli.log_line(msg) {
            self.buf.push(line.as_bytes());
        }
    }
}

/// C `isspace` in the C locale, which is what `scanf("%s")` skips.
fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// The streams and the stdin position of one run.
struct Io<'a> {
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
    input: &'a mut dyn BufRead,
    /// C: `feof(stdin)`. Set when a read of `stdin` reached the end of the input.
    input_eof: bool,
    /// C: `xisatty(stdin)`. Prompts and the `Done.` line are written only on a terminal.
    tty: bool,
    logs: Shared,
}

impl Io<'_> {
    /// Writes the library log lines that are waiting, so that they keep their order with the tool's stderr text.
    fn sync(&mut self) {
        let pending = self.logs.take();
        if !pending.is_empty() {
            let _ = self.err.write_all(&pending);
        }
    }

    fn write_err(&mut self, bytes: &[u8]) {
        self.sync();
        let _ = self.err.write_all(bytes);
    }

    fn write_out(&mut self, bytes: &[u8]) {
        let _ = self.out.write_all(bytes);
    }

    fn peek(&mut self) -> Option<u8> {
        match self.input.fill_buf() {
            Ok(b) if !b.is_empty() => Some(b[0]),
            _ => None,
        }
    }

    fn bump(&mut self) {
        self.input.consume(1);
    }

    /// C: `scanf("%4095s", Buffer)`. Skips white space, then takes at most 4095 bytes up to the next white space. The
    /// white space after the token is left in the input. `None` is C's EOF result, and it sets the end-of-file flag.
    fn scan_token(&mut self) -> Option<Vec<u8>> {
        loop {
            match self.peek() {
                None => {
                    self.input_eof = true;
                    return None;
                }
                Some(c) if is_space(c) => self.bump(),
                Some(_) => break,
            }
        }
        let mut tok = Vec::new();
        while tok.len() < SCAN_WIDTH {
            match self.peek() {
                None => {
                    self.input_eof = true;
                    break;
                }
                Some(c) if is_space(c) => break,
                Some(c) => {
                    tok.push(c);
                    self.bump();
                }
            }
        }
        Some(tok)
    }

    /// C: `GetLine(Buffer, frm, ...)`. Prints the prompt on a terminal and reads one token. End of input, or a token
    /// whose first letter is `q` or `Q`, ends the tool with status 0.
    fn get_line(&mut self, prompt: &[u8]) -> Result<Vec<u8>, Stop> {
        if self.tty {
            self.write_err(prompt);
        }
        match self.scan_token() {
            Some(tok) if !matches!(tok.first(), Some(b'q' | b'Q')) => Ok(tok),
            _ => {
                if self.tty {
                    self.write_err(b"Done.\n");
                }
                Err(Stop::Quit)
            }
        }
    }
}

/// C: `Help()`. The manual, on stderr. C calls it from `main` with no arguments, and from `HandleSwitches` for
/// `--help`, and then exits with status 0.
pub fn write_help(ctx: &Context, w: &mut dyn Write) -> io::Result<()> {
    w.write_all(b"usage: transicc [flags] [CGATS input] [CGATS output]\n\n")?;
    w.write_all(b"flags:\n\n")?;
    w.write_all(b"-v<0..3> - Verbosity level\n")?;
    w.write_all(b"-e[op] - Encoded representation of numbers\n")?;
    w.write_all(b"\t-w - use 16 bits\n")?;
    w.write_all(b"\t-x - Hexadecimal\n\n")?;
    w.write_all(b"-s - bounded mode (clip negatives and highlights)\n")?;
    w.write_all(b"-q - Quantize (round decimals)\n\n")?;
    w.write_all(b"-i<profile> - Input profile (defaults to sRGB)\n")?;
    w.write_all(b"-o<profile> - Output profile (defaults to sRGB)\n")?;
    w.write_all(b"-l<profile> - Transform by device-link profile\n")?;
    write_builtins(w)?;
    write_rendering_intents(ctx, w)?;
    w.write_all(b"\n")?;
    w.write_all(b"-d<0..1> - Observer adaptation state (abs.col. only)\n\n")?;
    w.write_all(b"-b - Black point compensation\n")?;
    w.write_all(b"-c<0,1,2,3> Precalculates transform (0=Off, 1=Normal, 2=Hi-res, 3=LoRes)\n\n")?;
    w.write_all(b"-n - Terse output, intended for pipe usage\n")?;
    w.write_all(b"-p<profile> - Soft proof profile\n")?;
    w.write_all(b"-m<0,1,2,3> - Soft proof intent\n")?;
    w.write_all(b"-g - Marks out-of-gamut colors on softproof\n\n")?;
    w.write_all(
        b"This program is intended to be a demo of the Little CMS\n\
          color engine. Both lcms and this program are open source.\n\
          You can obtain both in source code at https://www.littlecms.com\n\
          For suggestions, comments, bug reports etc. send mail to\n\
          info@littlecms.com\n\n",
    )
}

fn help(io: &mut Io<'_>, ctx: &Context) -> Result<(), Stop> {
    let mut text = Vec::new();
    let _ = write_help(ctx, &mut text);
    io.write_err(&text);
    Ok(())
}

/// C: `GetIndex()`. Asks for a named color index, checks it, prints the color's prefix, name and suffix on stdout,
/// and returns the index. With no named color list the index is 0 and nothing is read.
fn get_index(io: &mut Io<'_>, session: &Session) -> Result<u16, Stop> {
    let Some(list) = session.main.named_color_list() else {
        return Ok(0);
    };
    let max = list.count() as i32 - 1;

    let buf = io.get_line(format!("Color index (0..{})? ", max).as_bytes())?;
    let index = c_atoi(&String::from_utf8_lossy(&buf));

    if index > max {
        return Err(fatal(format!("Named color {} out of range!", index)));
    }
    // DIVERGENCE(transicc-bin): C does not check a negative index. `cmsNamedColorInfo` then fails, and the name text
    // is read from uninitialised stack memory. Here a negative index is the same fatal error as one above the range.
    if index < 0 {
        return Err(fatal(format!("Named color {} out of range!", index)));
    }

    if let Some(info) = list.info(index as u32) {
        io.write_out(b"\n");
        io.write_out(info.prefix);
        io.write_out(b" ");
        io.write_out(info.name);
        io.write_out(b" ");
        io.write_out(info.suffix);
        io.write_out(b"\n");
    }
    Ok(index as u16)
}

/// The channel count of a color space as the loops of C use it. An unknown space has no channels here.
// DIVERGENCE(transicc-bin): C converts the -1 of an unknown space to an unsigned loop count and writes past the
// input array. Here an unknown space reads no channels, as transicc-core-print does on output.
fn channels(space: lcms_core::sig::ColorSpaceSig) -> usize {
    channels_of_color_space(space).max(0) as usize
}

/// C: `TakeFloatValues(Float)`. Reads one pixel from stdin into `input`, scaled by the input range. A named color
/// input gives an index instead, which is returned as `Some`. Only a terminal sees the prompts.
fn take_float_values(
    io: &mut Io<'_>,
    session: &Session,
    input: &mut [f64; MAX_CHANNELS],
    input_range: &mut f64,
) -> Result<Option<u16>, Stop> {
    if io.tty {
        io.write_err(b"\nEnter values, 'q' to quit\n");
    }

    if session.input_named_color {
        return get_index(io, session).map(Some);
    }

    let n = channels(session.input_space);
    for (i, slot) in input.iter_mut().enumerate().take(n) {
        let name: Vec<u8> = match &session.input_colorant {
            Some(names) => names.get(i).cloned().unwrap_or_default(),
            None => {
                // C: the NULL branch sets the global InputRange to 1 before it is used.
                *input_range = 1.0;
                format!("Channel #{}", i + 1).into_bytes()
            }
        };
        let mut prompt = name;
        prompt.extend_from_slice(b"? ");
        let buf = io.get_line(&prompt)?;
        *slot = c_atof(&String::from_utf8_lossy(&buf)) / *input_range;
    }

    if io.tty {
        io.write_err(b"\n");
    }
    Ok(None)
}

/// The CGATS files of `OpenCGATSFiles`: the input table, its patch count, and the output table with its file name.
struct CgatsFiles {
    input: Option<It8>,
    n_max_patches: i32,
    output: Option<It8>,
    out_name: Vec<u8>,
}

/// C: `OpenCGATSFiles(argc, argv)`. Loads the input table if one is named, and prepares the output table if two are
/// named. More than two names is fatal.
fn open_cgats_files(ctx: &Context, session: &Session, operands: &[String]) -> Result<CgatsFiles, Stop> {
    let n_params = operands.len();
    let mut input = None;
    let mut n_max_patches = 0;
    if n_params >= 1 {
        // C: cmsIT8LoadFromFile returns NULL both for a missing file and for a file that is not CGATS. Only the
        // missing file is logged, by IsMyFile, before the tool's own fatal line.
        let it8 = load_file(ctx, &operands[0]).map_err(|e| {
            if e.code == ErrorCode::File {
                signal_error(ctx, e.code, &e.msg);
            }
            fatal(format!("'{}' is not recognized as a CGATS file", operands[0]))
        })?;
        n_max_patches = it8.get_property_dbl(b"NUMBER_OF_SETS") as i32;
        input = Some(it8);
    }

    let mut output = None;
    let mut out_name = Vec::new();
    if n_params == 2 {
        let mut o = It8::new(ctx);
        set_output_data_format(&CgatsOpts::of_session(session), &mut o, n_max_patches);
        output = Some(o);
        out_name = operands[1].as_bytes()[..operands[1].len().min(PATH_CAP)].to_vec();
    }

    if n_params > 2 {
        return Err(fatal("Too many CGATS files"));
    }

    Ok(CgatsFiles { input, n_max_patches, output, out_name })
}

/// Copies the pixel into the byte buffer that the transform reads, as C lays it out: doubles, or for a named color a
/// `u16` index in the first two bytes.
fn fill_input(buf: &mut [u8; IN_BYTES], pixel: PixelInput<'_>) {
    match pixel {
        PixelInput::Floats(v) => {
            for (i, x) in v.iter().take(MAX_CHANNELS).enumerate() {
                buf[i * 8..i * 8 + 8].copy_from_slice(&x.to_ne_bytes());
            }
        }
        PixelInput::NamedIndex(idx) => buf[..2].copy_from_slice(&idx.to_ne_bytes()),
    }
}

/// C: `main(argc, argv)` after the banner. Runs the whole tool and returns the stop reason.
fn execute(io: &mut Io<'_>, argv: &[String], ctx: &Context, cli: &CliCtx) -> Result<(), Stop> {
    io.write_err(banner().as_bytes());
    // C: `Verbose = 1` after `InitUtils`.
    cli.set_verbose(1);

    // C: `if (argc == 1) { Help(); return 0; }`
    if argv.len() <= 1 {
        return help(io, ctx);
    }

    let switches = match handle_switches(cli, argv).map_err(Stop::Fatal)? {
        Parsed::Help => return help(io, ctx),
        Parsed::Run(s) => s,
    };

    // C: `if (!OpenTransforms()) return 1;`. Its log lines go to the same ordered buffer as the tool's own text.
    let session = {
        let mut logs = io.logs.clone();
        match open_transforms(ctx, cli, &switches.options, &mut *io.out, &mut logs) {
            Ok(s) => s,
            Err(OpenError::Fatal(e)) => return Err(Stop::Fatal(e)),
            Err(OpenError::Failed(_)) | Err(OpenError::Io(_)) => return Err(Stop::Status(1)),
        }
    };

    let mut cg = open_cgats_files(ctx, &session, &switches.operands)?;
    let mut state = CgatsState { patch: Vec::new(), out_filename: cg.out_name.clone() };
    let is_float = switches.options.is_float;

    // The C file-level arrays of main: the input doubles, the float output, the 16-bit output, and their bytes.
    // The bytes persist across iterations, so entries the transform does not write keep their old values, as in C.
    let mut input_f64 = [0.0f64; MAX_CHANNELS];
    let mut input_range = session.ranges.input;
    let mut output_f64 = [0.0f64; MAX_CHANNELS];
    let mut output_u16 = [0u16; MAX_CHANNELS];
    let mut in_bytes = [0u8; IN_BYTES];
    let mut out_f_bytes = [0u8; IN_BYTES];
    let mut out_w_bytes = [0u8; MAX_CHANNELS * 2];
    let mut n_patch: i32 = 0;

    loop {
        let named: Option<u16>;
        if let Some(it8) = cg.input.as_ref() {
            if n_patch >= cg.n_max_patches {
                break;
            }
            take_cgats_values(&CgatsOpts::of_session(&session), it8, &mut state, n_patch, &mut input_f64)
                .map_err(Stop::Fatal)?;
            n_patch += 1;
            named = None;
        } else {
            // C: `if (feof(stdin)) break;`
            if io.input_eof {
                break;
            }
            named = take_float_values(io, &session, &mut input_f64, &mut input_range)?;
        }

        let pixel = match named {
            Some(idx) => PixelInput::NamedIndex(idx),
            None => PixelInput::Floats(&input_f64[..]),
        };
        fill_input(&mut in_bytes, pixel);

        // C: `cmsDoTransform(hTrans, InputFloat, OutputFloat | Output, 1)`.
        if is_float {
            session.main.apply(&in_bytes, &mut out_f_bytes, 1);
            for (i, v) in output_f64.iter_mut().enumerate() {
                *v = f64::from_ne_bytes(out_f_bytes[i * 8..i * 8 + 8].try_into().expect("8 bytes"));
            }
        } else {
            session.main.apply(&in_bytes, &mut out_w_bytes, 1);
            for (i, v) in output_u16.iter_mut().enumerate() {
                *v = u16::from_ne_bytes(out_w_bytes[i * 2..i * 2 + 2].try_into().expect("2 bytes"));
            }
        }

        if let Some(o) = cg.output.as_mut() {
            // DIVERGENCE(transicc-bin): with `-e` and a CGATS output, C writes its uninitialised OutputFloat. Here the
            // float array keeps the zeros it started with.
            put_cgats_values(&CgatsOpts::of_session(&session), o, &state, &output_f64)
                .map_err(Stop::Fatal)?;
        } else if is_float {
            let _ = session.print_float_results(&output_f64[..], &mut *io.out);
            let _ = session.print_pcs_float(pixel, &mut *io.out);
        } else {
            let _ = session.print_encoded_results(&output_u16[..], &mut *io.out);
            let _ = session.print_pcs_encoded(pixel, &mut *io.out);
        }
    }

    // C: `if (hIT8out) cmsIT8SaveToFile(hIT8out, CGATSoutFilename);`. The result is ignored, as in C.
    if let Some(mut o) = cg.output.take() {
        let path = String::from_utf8_lossy(&cg.out_name).into_owned();
        let _ = save_file(&mut o, path);
    }

    Ok(())
}

/// C: the whole `main` of transicc, with its streams as arguments. `argv[0]` is the program name, and `stdin_is_tty`
/// says whether `stdin` is a terminal (`xisatty(stdin)`). Returns the process exit status.
pub fn run(
    argv: &[String],
    stdin: &mut dyn BufRead,
    stdin_is_tty: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> i32 {
    let cli = CliCtx::new(PROG_NAME);
    let logs = Shared::default();
    let mut ctx = Context::new();
    ctx.set_log_sink(Some(Arc::new(LogToBuf { cli: cli.clone(), buf: logs.clone() })));

    let mut io = Io { out, err, input: stdin, input_eof: false, tty: stdin_is_tty, logs };
    let status = match execute(&mut io, argv, &ctx, &cli) {
        Ok(()) | Err(Stop::Quit) => 0,
        Err(Stop::Status(code)) => code,
        Err(Stop::Fatal(e)) => {
            io.sync();
            let line = cli.fatal_line(&e.message);
            io.write_err(line.as_bytes());
            1
        }
    };
    io.sync();
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        std::iter::once("transicc").chain(a.iter().copied()).map(String::from).collect()
    }

    fn run_capture(a: &[&str], stdin: &[u8]) -> (i32, String, String) {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut input = stdin;
        let rc = run(&args(a), &mut input, false, &mut out, &mut err);
        (rc, String::from_utf8(out).unwrap(), String::from_utf8(err).unwrap())
    }

    fn tokens(input: &[u8]) -> (Vec<Option<Vec<u8>>>, bool) {
        let mut src = input;
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mut io = Io {
            out: &mut out,
            err: &mut err,
            input: &mut src,
            input_eof: false,
            tty: false,
            logs: Shared::default(),
        };
        let mut got = Vec::new();
        for _ in 0..8 {
            got.push(io.scan_token());
        }
        (got, io.input_eof)
    }

    #[test]
    fn scan_splits_on_white_space_and_sets_eof_at_the_end() {
        let (got, eof) = tokens(b"  1.5\t2\n3");
        assert_eq!(got[0].as_deref(), Some(&b"1.5"[..]));
        assert_eq!(got[1].as_deref(), Some(&b"2"[..]));
        // The last token ends at the end of the input, so the end-of-file flag is set.
        assert_eq!(got[2].as_deref(), Some(&b"3"[..]));
        assert!(eof);
        assert_eq!(got[3], None);
    }

    #[test]
    fn scan_leaves_the_separator_and_no_eof_for_a_newline_end() {
        let (got, eof) = tokens(b"7\n");
        assert_eq!(got[0].as_deref(), Some(&b"7"[..]));
        assert_eq!(got[1], None);
        assert!(eof, "a read that finds no more input sets the flag");
    }

    #[test]
    fn scan_takes_at_most_4095_bytes_and_keeps_the_rest() {
        let mut long = vec![b'1'; 5000];
        long.extend_from_slice(b" x");
        let (got, eof) = tokens(&long);
        assert_eq!(got[0].as_ref().map(Vec::len), Some(SCAN_WIDTH));
        assert_eq!(got[1].as_ref().map(Vec::len), Some(5000 - SCAN_WIDTH));
        assert_eq!(got[2].as_deref(), Some(&b"x"[..]));
        assert!(eof);
    }

    #[test]
    fn help_switch_prints_help_and_exits_zero() {
        let (rc, out, err) = run_capture(&["--help"], b"");
        assert_eq!(rc, 0);
        assert!(out.is_empty());
        assert!(err.starts_with("LittleCMS ColorSpace conversion calculator - 5.1 [LittleCMS 2.20]\n"));
        assert!(err.contains("usage: transicc [flags] [CGATS input] [CGATS output]\n"));
        assert!(err.ends_with("info@littlecms.com\n\n"));
    }

    #[test]
    fn no_arguments_prints_banner_and_help() {
        let (rc, out, err) = run_capture(&[], b"");
        assert_eq!(rc, 0);
        assert!(out.is_empty());
        assert!(err.contains("usage: transicc"));
    }

    #[test]
    fn unknown_option_is_fatal() {
        let (rc, out, err) = run_capture(&["-Z"], b"");
        assert_eq!(rc, 1);
        assert!(out.is_empty());
        // C: the message already ends in a newline, and FatalError adds another.
        assert!(
            err.ends_with("[transicc fatal error]: Unknown option - run without args to see valid ones.\n\n")
        );
    }

    #[test]
    fn quit_token_ends_quietly_with_status_zero() {
        let (rc, out, err) = run_capture(&["-i*sRGB", "-o*Lab"], b"q\n");
        assert_eq!(rc, 0);
        assert!(out.is_empty());
        assert!(!err.contains("Done."), "the Done line is for terminals only");
    }

    #[test]
    fn identity_float_conversion_prints_one_line_per_input() {
        let (rc, out, _) = run_capture(&["-n", "-i*sRGB", "-o*sRGB"], b"0 0 0\n1 1 1\n");
        assert_eq!(rc, 0);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines.len(), 2);
        assert!(lines[0].starts_with("0.0000 0.0000 0.0000 "), "got {:?}", lines[0]);
        assert!(lines[1].starts_with("1.0000 1.0000 1.0000 "), "got {:?}", lines[1]);
    }

    #[test]
    fn partial_input_ends_without_a_result_line() {
        let (rc, out, _) = run_capture(&["-n", "-i*sRGB", "-o*sRGB"], b"0.5 0.5\n");
        assert_eq!(rc, 0);
        assert!(out.is_empty());
    }

    #[test]
    fn more_than_two_names_is_fatal() {
        let (rc, _, err) = run_capture(&["-i*sRGB", "-o*sRGB", "a.cgats", "b.cgats", "c.cgats"], b"");
        assert_eq!(rc, 1);
        assert!(
            err.contains("'a.cgats' is not recognized as a CGATS file")
                || err.contains("Too many CGATS files")
        );
    }

    #[test]
    fn missing_cgats_input_is_fatal() {
        let (rc, _, err) = run_capture(&["-i*sRGB", "-o*sRGB", "no-such-file.cgats"], b"");
        assert_eq!(rc, 1);
        assert!(
            err.ends_with("[transicc fatal error]: 'no-such-file.cgats' is not recognized as a CGATS file\n")
        );
    }

    #[test]
    fn fill_input_writes_doubles_or_the_index() {
        let mut b = [0u8; IN_BYTES];
        fill_input(&mut b, PixelInput::Floats(&[1.5, 2.0][..]));
        assert_eq!(f64::from_ne_bytes(b[8..16].try_into().unwrap()), 2.0);
        fill_input(&mut b, PixelInput::NamedIndex(0x0102));
        assert_eq!(u16::from_ne_bytes([b[0], b[1]]), 0x0102);
    }
}
