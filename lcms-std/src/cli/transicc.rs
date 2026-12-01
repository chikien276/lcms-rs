//! The option parsing, transform setup and result printing of the transicc tool. C: `utils/transicc/transicc.c`
//! `HandleSwitches`, `OpenTransforms`, `PrintFloatResults`, `PrintEncodedResults`, `PrintPCSFloat` and
//! `PrintPCSEncoded`. Unit: transicc-core-print.
//!
//! The C file-level globals (`InHexa`, `Intent`, `cInProf`, `InputRange`, `hTrans`, `hTransXYZ`, ...) are values.
//! The parsed settings are [`Options`]. What `OpenTransforms` leaves behind is [`Session`]. The global `Verbose` is
//! the shared [`CliCtx`] verbosity, so the same `-v` / `-n` setting reaches every print function, as in C. Process
//! streams are arguments: stdout text goes to a `Write`, and `FatalError` becomes [`FatalError`], which the binary
//! prints and turns into exit status 1.
//!
//! The process-global `cmsSetAdaptationState` and `cmsSetAlarmCodes` of C are written to the [`Context`] that
//! [`open_transforms`] is given. The `main` loop and the CGATS path (`TakeFloatValues`, `PutCGATSValues`, ...) belong
//! to `transicc-bin` and `transicc-core-cgats`.
use super::common::{component_names, print_profile_information, FatalError, Ranges};
use super::support::{c_atof, c_atoi, open_stock_profile, CliCtx, Opt, XGetOpt};
use lcms_core::context::Context;
use lcms_core::error::{signal_error, Error};
use lcms_core::format::{
    PixelFormat, TYPE_Lab_16, TYPE_Lab_DBL, TYPE_NAMED_COLOR_INDEX, TYPE_XYZ_16, TYPE_XYZ_DBL,
};
use lcms_core::math::floor;
use lcms_core::pack::registry::{formatter_for_colorspace_of_profile, formatter_for_pcs_of_profile};
use lcms_core::pcs::spaces::channels_of_color_space;
use lcms_core::profile::Profile;
use lcms_core::sig::{
    ColorSpaceSig, ProfileClassSig, TagSig, FLAGS_BLACKPOINTCOMPENSATION, FLAGS_GAMUTCHECK,
    FLAGS_HIGHRESPRECALC, FLAGS_LOWRESPRECALC, FLAGS_NOCACHE, FLAGS_NOOPTIMIZE, FLAGS_SOFTPROOFING,
};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::MAX_CHANNELS;
use lcms_core::virt::simple::{create_lab4_profile, create_xyz_profile};
use lcms_core::xform::Transform;
use std::io::{self, Write};

pub mod cgats;
pub mod run;

/// C: the option string of `xgetopt` in `HandleSwitches`.
const SWITCH_SPEC: &str = "bBC:c:d:D:eEgGI:i:L:l:m:M:nNO:o:p:P:QqSsT:t:V:v:WwxX!:-:";

/// C: `FatalError("Unknown option - run without args to see valid ones.\n")`, the message for `-` and for every
/// letter that is not handled.
const UNKNOWN_OPTION: &str = "Unknown option - run without args to see valid ones.\n";

/// C: the message of `-i` and `-o` after a device link was given. C passes it without a trailing newline.
const DEVICELINK_ALREADY: &str = "icctrans: Device-link already specified";

/// The settings `HandleSwitches` leaves in the C globals. [`Default`] gives the initial values of transicc.c.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// C: `InHexa` (`-x`). Encoded output in hexadecimal.
    pub in_hexa: bool,
    /// C: `GamutCheck` (`-g`).
    pub gamut_check: bool,
    /// C: `Width16` (`-w`). Encoded output at 16 bits instead of 8.
    pub width16: bool,
    /// C: `BlackPointCompensation` (`-b`).
    pub black_point_compensation: bool,
    /// C: `lIsDeviceLink` (`-l`). The input profile is a device link, and the output is its PCS.
    pub is_device_link: bool,
    /// C: `lQuantize` (`-q`). Round float output to whole numbers.
    pub quantize: bool,
    /// C: `lUnbounded` (`-s` clears it). Clamp float output to the range.
    pub unbounded: bool,
    /// C: `lIsFloat` (`-e` clears it). Floating point (double) output, not 16-bit. More than two operands also
    /// force it on.
    pub is_float: bool,
    /// C: `Intent` (`-t`), stored as the `u32` that `atoi` gives.
    pub intent: u32,
    /// C: `ProofingIntent` (`-m`), checked to be at most 3.
    pub proofing_intent: u32,
    /// C: `PrecalcMode` (`-c`), checked to be in 0..=3.
    pub precalc: i32,
    /// C: `cInProf` (`-i` or `-l`). `None` is the sRGB default.
    pub input_profile: Option<String>,
    /// C: `cOutProf` (`-o`). `None` is the sRGB default.
    pub output_profile: Option<String>,
    /// C: `cProofing` (`-p`).
    pub proofing_profile: Option<String>,
    /// C: `IncludePart` (`-!`). Read by the CGATS output code.
    pub include_part: Option<String>,
    /// C: the argument of `-d`, passed to `cmsSetAdaptationState` when present.
    pub adaptation_state: Option<f64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            in_hexa: false,
            gamut_check: false,
            width16: false,
            black_point_compensation: false,
            is_device_link: false,
            quantize: false,
            unbounded: true,
            is_float: true,
            intent: 0,
            proofing_intent: 0,
            precalc: 0,
            input_profile: None,
            output_profile: None,
            proofing_profile: None,
            include_part: None,
            adaptation_state: None,
        }
    }
}

/// What `HandleSwitches` gives back when it does not stop the program.
#[derive(Clone, Debug, PartialEq)]
pub struct Switches {
    pub options: Options,
    /// The words after the options (C: `argv[xoptind..argc]`). CGATS files are opened from these.
    pub operands: Vec<String>,
}

/// The outcome of [`handle_switches`]. `--help` is C's `Help()` followed by `exit(0)`, so the binary prints the help
/// text and returns status 0.
#[derive(Clone, Debug, PartialEq)]
pub enum Parsed {
    Run(Switches),
    Help,
}

/// C: `HandleSwitches(argc, argv)` (utils/transicc/transicc.c). Parses the transicc options from `argv` (with `argv[0]` the program name). Every
/// C `FatalError` becomes an `Err`. The `-v` and `-n` options set the shared verbosity on `cli`, as C sets the global
/// `Verbose`, so the caller sets it to 1 first, as `main` does.
pub fn handle_switches(cli: &CliCtx, argv: &[String]) -> Result<Parsed, FatalError> {
    let mut o = Options::default();
    let mut g = XGetOpt::new(argv);

    loop {
        let c = match g.next_opt(SWITCH_SPEC) {
            Opt::Eof => break,
            // C: '?' from xgetopt falls into the switch's default.
            Opt::Error => return Err(FatalError::new(UNKNOWN_OPTION)),
            Opt::Letter(c) => c,
        };
        let arg = || g.optarg_str().map(|s| s.into_owned()).unwrap_or_default();

        match c {
            b'-' => {
                return if g.optarg == Some(&b"help"[..]) {
                    Ok(Parsed::Help)
                } else {
                    Err(FatalError::new(UNKNOWN_OPTION))
                };
            }
            b'!' => o.include_part = Some(arg()),
            b'b' | b'B' => o.black_point_compensation = true,
            b'c' | b'C' => {
                o.precalc = c_atoi(&arg());
                if !(0..=3).contains(&o.precalc) {
                    return Err(FatalError::new(format!("Unknown precalc mode '{}'", o.precalc)));
                }
            }
            b'd' | b'D' => {
                let d = c_atof(&arg());
                // C compares with `<` and `>`, so NaN passes the test and is stored.
                if d < 0.0 || d > 1.0 {
                    return Err(FatalError::new("Adaptation states should be between 0 and 1"));
                }
                o.adaptation_state = Some(d);
            }
            b'e' | b'E' => o.is_float = false,
            b'g' | b'G' => o.gamut_check = true,
            b'i' | b'I' => {
                if o.is_device_link {
                    return Err(FatalError::new(DEVICELINK_ALREADY));
                }
                o.input_profile = Some(arg());
            }
            b'l' | b'L' => {
                o.input_profile = Some(arg());
                o.is_device_link = true;
            }
            b'm' | b'M' => {
                // C: ProofingIntent is a cmsUInt32Number, so a negative atoi result is a huge value.
                o.proofing_intent = c_atoi(&arg()) as u32;
                if o.proofing_intent > 3 {
                    return Err(FatalError::new(format!(
                        "Unknown Proofing Intent '{}'",
                        o.proofing_intent as i32
                    )));
                }
            }
            b'n' | b'N' => cli.set_verbose(0),
            b'o' | b'O' => {
                if o.is_device_link {
                    return Err(FatalError::new(DEVICELINK_ALREADY));
                }
                o.output_profile = Some(arg());
            }
            b'p' | b'P' => o.proofing_profile = Some(arg()),
            b'q' | b'Q' => o.quantize = true,
            b's' | b'S' => o.unbounded = false,
            b't' | b'T' => o.intent = c_atoi(&arg()) as u32,
            b'V' | b'v' => {
                let v = c_atoi(&arg());
                cli.set_verbose(v);
                if !(0..=3).contains(&v) {
                    return Err(FatalError::new(format!("Unknown verbosity level '{}'", v)));
                }
            }
            b'W' | b'w' => o.width16 = true,
            b'x' | b'X' => o.in_hexa = true,
            _ => return Err(FatalError::new(UNKNOWN_OPTION)),
        }
    }

    // C: if output CGATS is involved, switch to float. Here it is "more than two operands".
    if argv.len() as i64 - g.optind as i64 > 2 {
        o.is_float = true;
    }
    let operands = argv[g.optind.min(argv.len())..].to_vec();
    Ok(Parsed::Run(Switches { options: o, operands }))
}

/// Why [`open_transforms`] did not return a session.
#[derive(Debug)]
pub enum OpenError {
    /// C `FatalError`: the message is printed and the tool exits with status 1.
    Fatal(FatalError),
    /// C returned FALSE with no message of its own. The library has already logged the cause through the context's
    /// sink, so the binary only exits with status 1.
    Failed(Error),
    /// Writing the `-v3` profile report failed.
    Io(io::Error),
}

/// The state that `OpenTransforms` leaves behind: C's `hTrans`, `hTransXYZ`, `hTransLab`, the color spaces, the
/// colorant lists and the ranges. The print functions below read it, together with the shared verbosity.
pub struct Session {
    /// C: `hTrans`. The transform the main loop runs.
    pub main: Transform,
    /// C: `hTransXYZ`. Only with `-v2` or higher and an output profile.
    pub pcs_xyz: Option<Transform>,
    /// C: `hTransLab`. Only with `-v2` or higher and an output profile.
    pub pcs_lab: Option<Transform>,
    /// C: `InputColorSpace`. Swapped for named-color device links.
    pub input_space: ColorSpaceSig,
    /// C: `OutputColorSpace`.
    pub output_space: ColorSpaceSig,
    /// C: `InputNamedColor`. The input is a named-color index.
    pub input_named_color: bool,
    /// C: `InputColorant`, as the channel names. `None` is C's NULL, which the print functions answer with
    /// `Channel #n` names and range 1.
    pub input_colorant: Option<Vec<Vec<u8>>>,
    /// C: `OutputColorant`, as the channel names. Same convention as `input_colorant`.
    pub output_colorant: Option<Vec<Vec<u8>>>,
    /// C: `InputRange` and `OutputRange`.
    pub ranges: Ranges,
    /// The parsed options that the print functions use.
    pub options: Options,
    cli: CliCtx,
}

/// C: `OpenTransforms()` (utils/transicc/transicc.c). Opens the profiles named in `opts`, works out the color spaces, colorants, ranges and pixel
/// formats, and creates the main transform and, for `-v2` and up, the PCS transforms. Profile reports for `-v3` go
/// to `out` (C's stdout), and the corrupted-profile message to `err`. `cli` supplies the verbosity, which is read
/// as C reads the global `Verbose`. `-d`, `-g` and the precalc options are applied to `ctx`, as C applies them to the
/// process globals.
pub fn open_transforms(
    ctx: &Context,
    cli: &CliCtx,
    opts: &Options,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<Session, OpenError> {
    let verbose = cli.verbose();
    let is_float = opts.is_float;
    let mut ranges = Ranges::default();
    let mut flags = FLAGS_NOCACHE;

    if let Some(d) = opts.adaptation_state {
        ctx.set_adaptation_state(d);
    }

    let open = |name: Option<&str>| open_stock_profile(ctx, name).map_err(OpenError::Failed);

    let hin: Profile;
    let hout: Option<Profile>;
    let proof: Option<Profile>;
    let input_space: ColorSpaceSig;
    let output_space: ColorSpaceSig;
    let input_colorant: Option<Vec<Vec<u8>>>;
    let output_colorant: Option<Vec<Vec<u8>>>;

    if opts.is_device_link {
        hin = open(opts.input_profile.as_deref())?;
        hout = None;
        proof = None;

        // A named-color profile is read the other way round: its index goes in, its colors come out.
        if hin.device_class() == ProfileClassSig::NAMED_COLOR {
            output_space = hin.color_space();
            input_space = hin.pcs();
        } else {
            input_space = hin.color_space();
            output_space = hin.pcs();
        }

        input_colorant = if hin.is_tag(TagSig::COLORANT_TABLE) {
            ranges.set(1.0, true);
            read_colorant_names(&hin, TagSig::COLORANT_TABLE)
        } else {
            Some(component_bytes(input_space, true, &mut ranges))
        };
        output_colorant = if hin.is_tag(TagSig::COLORANT_TABLE_OUT) {
            ranges.set(1.0, false);
            read_colorant_names(&hin, TagSig::COLORANT_TABLE_OUT)
        } else {
            Some(component_bytes(output_space, false, &mut ranges))
        };
    } else {
        hin = open(opts.input_profile.as_deref())?;
        let o = open(opts.output_profile.as_deref())?;

        if hin.device_class() == ProfileClassSig::LINK || o.device_class() == ProfileClassSig::LINK {
            return Err(OpenError::Fatal(FatalError::new("Use -l flag for devicelink profiles!\n")));
        }
        hout = Some(o);
        let hout_ref = hout.as_ref().expect("just set");

        input_space = hin.color_space();
        output_space = hout_ref.color_space();

        // C: `cmsNamedColorCount(NULL)` is 0, so a colorant table that did not read gives the 255 range.
        input_colorant = if hin.is_tag(TagSig::COLORANT_TABLE) {
            let names = read_colorant_names(&hin, TagSig::COLORANT_TABLE);
            ranges.set(if names_len(&names) <= 3 { 255.0 } else { 1.0 }, true);
            names
        } else {
            Some(component_bytes(input_space, true, &mut ranges))
        };
        output_colorant = if hout_ref.is_tag(TagSig::COLORANT_TABLE) {
            let names = read_colorant_names(hout_ref, TagSig::COLORANT_TABLE);
            ranges.set(if names_len(&names) <= 3 { 255.0 } else { 1.0 }, false);
            names
        } else {
            Some(component_bytes(output_space, false, &mut ranges))
        };

        proof = match opts.proofing_profile.as_deref() {
            Some(name) => {
                let p = open(Some(name))?;
                flags |= FLAGS_SOFTPROOFING;
                Some(p)
            }
            None => None,
        };
    }

    // Profile reports (C: printf to stdout, PrintProfileInformation with the global Verbose).
    if verbose > 2 {
        io_try(writeln!(out, "Profile:"))?;
        io_try(print_profile_information(Some(&hin), verbose, out, err))?;
        if let Some(h) = &hout {
            io_try(writeln!(out, "Output profile:"))?;
            io_try(print_profile_information(Some(h), verbose, out, err))?;
        }
        if let Some(p) = &proof {
            io_try(writeln!(out, "Proofing profile:"))?;
            io_try(print_profile_information(Some(p), verbose, out, err))?;
        }
    }

    // The input is always floating point. The output is 16 bits or float, and for a device link it is the PCS.
    let mut dw_in = formatter_for_colorspace_of_profile(&hin, 0, true);
    let dw_out: PixelFormat = if opts.is_device_link {
        formatter_for_pcs_of_profile(&hin, if is_float { 0 } else { 2 }, is_float)
    } else {
        let h = hout.as_ref().expect("non-devicelink has an output profile");
        formatter_for_colorspace_of_profile(h, if is_float { 0 } else { 2 }, is_float)
    };

    // A named-color input is an index, whatever the formatter said.
    let input_named_color = hin.device_class() == ProfileClassSig::NAMED_COLOR;
    if input_named_color {
        dw_in = TYPE_NAMED_COLOR_INDEX;
    }

    match opts.precalc {
        0 => flags |= FLAGS_NOOPTIMIZE,
        2 => flags |= FLAGS_HIGHRESPRECALC,
        3 => flags |= FLAGS_LOWRESPRECALC,
        1 => {}
        other => {
            return Err(OpenError::Fatal(FatalError::new(format!("Unknown precalculation mode '{}'", other))))
        }
    }

    if opts.black_point_compensation {
        flags |= FLAGS_BLACKPOINTCOMPENSATION;
    }

    if opts.gamut_check {
        if proof.is_none() {
            return Err(OpenError::Fatal(FatalError::new("I need proofing profile -p for gamut checking!")));
        }
        // C: cmsSetAlarmCodes with every channel at 0xFFFF.
        ctx.set_alarm_codes(&[0xFFFF; MAX_CHANNELS]);
        flags |= FLAGS_GAMUTCHECK;
    }

    // The main transform. C routes everything through cmsCreateProofingTransform, which takes the plain path when
    // no proofing profile is given.
    let main = match (&proof, &hout) {
        (Some(p), Some(o)) => {
            Transform::new_proofing(ctx, &hin, dw_in, o, dw_out, p, opts.intent, opts.proofing_intent, flags)
        }
        _ => Transform::new(ctx, &hin, dw_in, hout.as_ref(), dw_out, opts.intent, flags),
    }
    .map_err(OpenError::Failed)?;

    // PCS dump transforms for -v2 and up. A device link has no output profile, so it gets none.
    let mut pcs_xyz = None;
    let mut pcs_lab = None;
    if hout.is_some() && verbose > 1 {
        let xyz = create_xyz_profile(ctx).map_err(OpenError::Failed)?;
        let lab = create_lab4_profile(ctx, None).map_err(OpenError::Failed)?;
        let xyz_fmt = if is_float { TYPE_XYZ_DBL } else { TYPE_XYZ_16 };
        let lab_fmt = if is_float { TYPE_Lab_DBL } else { TYPE_Lab_16 };
        pcs_xyz = Some(
            Transform::new(ctx, &hin, dw_in, Some(&xyz), xyz_fmt, opts.intent, FLAGS_NOCACHE)
                .map_err(OpenError::Failed)?,
        );
        pcs_lab = Some(
            Transform::new(ctx, &hin, dw_in, Some(&lab), lab_fmt, opts.intent, FLAGS_NOCACHE)
                .map_err(OpenError::Failed)?,
        );
    }

    Ok(Session {
        main,
        pcs_xyz,
        pcs_lab,
        input_space,
        output_space,
        input_named_color,
        input_colorant,
        output_colorant,
        ranges,
        options: opts.clone(),
        cli: cli.clone(),
    })
}

/// Maps a write error of the report into [`OpenError::Io`].
fn io_try<T>(r: io::Result<T>) -> Result<T, OpenError> {
    r.map_err(OpenError::Io)
}

/// C: `ComponentNames`, as the byte names that the session keeps. It sets the range on `ranges` as C does.
fn component_bytes(space: ColorSpaceSig, is_input: bool, ranges: &mut Ranges) -> Vec<Vec<u8>> {
    component_names(space, is_input, ranges).into_iter().map(String::into_bytes).collect()
}

fn names_len(names: &Option<Vec<Vec<u8>>>) -> usize {
    names.as_ref().map_or(0, |v| v.len())
}

/// C: `cmsDupNamedColorList(cmsReadTag(p, sig))`, reduced to the channel names. `None` is C's NULL: the tag did not
/// read, or it is not a named-color list. The read error is reported through the profile's context, as C does.
fn read_colorant_names(p: &Profile, sig: TagSig) -> Option<Vec<Vec<u8>>> {
    let value = match p.read_tag(sig) {
        Ok(v) => v,
        Err(e) => {
            signal_error(p.context(), e.code, &e.msg);
            return None;
        }
    };
    // DIVERGENCE(transicc-core-print): C casts any tag value to cmsNAMEDCOLORLIST, which is undefined for a tag that
    // is not a named-color list. Here it is treated as NULL, which the print functions answer as C does for NULL.
    match value.as_deref() {
        Some(TagValue::NamedColors(list)) => {
            Some((0..list.count()).filter_map(|i| list.info(i)).map(|info| info.name.to_vec()).collect())
        }
        _ => None,
    }
}

/// One value of the transform input, as `TakeFloatValues` leaves it: doubles, or for a named color a `u16` index in
/// the first two bytes of the buffer (C: `memcpy(Float, &index, 2)`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PixelInput<'a> {
    Floats(&'a [f64]),
    NamedIndex(u16),
}

impl PixelInput<'_> {
    /// The bytes the input format reads, zero-padded to `MAX_CHANNELS` doubles.
    fn to_bytes(self) -> [u8; MAX_CHANNELS * 8] {
        let mut b = [0u8; MAX_CHANNELS * 8];
        match self {
            PixelInput::Floats(v) => {
                for (i, x) in v.iter().take(MAX_CHANNELS).enumerate() {
                    b[i * 8..i * 8 + 8].copy_from_slice(&x.to_ne_bytes());
                }
            }
            PixelInput::NamedIndex(idx) => b[..2].copy_from_slice(&idx.to_ne_bytes()),
        }
        b
    }
}

/// C `printf("%.4f")` for one double. `nan` and `inf` are spelled as glibc spells them, with the sign of a negative
/// NaN or infinity.
// FIDELITY: the reference platform is glibc (PLAN 8.1). Darwin's printf prints `nan` for a negative NaN, so the port
// and the reference differ in that one spelling on macOS. The differential tests account for it.
pub fn format_f4(v: f64) -> String {
    if v.is_nan() {
        if v.is_sign_negative() {
            "-nan".into()
        } else {
            "nan".into()
        }
    } else if v.is_infinite() {
        if v < 0.0 {
            "-inf".into()
        } else {
            "inf".into()
        }
    } else {
        format!("{:.4}", v)
    }
}

impl Session {
    /// The name of channel `i` of the output, as C's `ChannelName` (`Channel #n` when there is no colorant list).
    fn output_names(&self) -> (Option<&[Vec<u8>]>, f64) {
        match &self.output_colorant {
            Some(n) => (Some(n), self.ranges.output),
            // C: the NULL branch sets OutputRange = 1 before it is used.
            None => (None, 1.0),
        }
    }

    /// C: `cmsChannelsOfColorSpace`. An unknown space has no channels here, where C would loop on -1.
    // DIVERGENCE(transicc-core-print): C converts the -1 of an unknown space to a huge unsigned count and reads past
    // the arrays. Here an unknown space prints no channels.
    fn channels(space: ColorSpaceSig) -> usize {
        channels_of_color_space(space).max(0) as usize
    }

    /// C: `PrintFloatResults` (utils/transicc/transicc.c). Prints each output channel as `%.4f` after scaling by the output range, quantizing and
    /// clamping as the options say, then a newline. With `-v1` and up each value has its channel name in front.
    /// `value` should hold one entry per output channel.
    // DIVERGENCE(transicc-core-print): C reads Value[i] for every channel, so a short slice is undefined. Here the
    // missing entries read as 0.0.
    pub fn print_float_results(&self, value: &[f64], out: &mut dyn Write) -> io::Result<()> {
        let (names, range) = self.output_names();
        let verbose = self.cli.verbose();
        for i in 0..Self::channels(self.output_space) {
            let mut v = value.get(i).copied().unwrap_or(0.0) * range;

            if self.options.quantize {
                v = floor(v + 0.5);
            }
            if !self.options.unbounded {
                if v < 0.0 {
                    v = 0.0;
                }
                if v > range {
                    v = range;
                }
            }

            if verbose <= 0 {
                write!(out, "{} ", format_f4(v))?;
            } else {
                out.write_all(&channel_name(names, i))?;
                write!(out, "={} ", format_f4(v))?;
            }
        }
        writeln!(out)
    }

    /// C: `PrintEncodedResults` (utils/transicc/transicc.c). Prints each output channel as a 16-bit or 8-bit value, decimal or hex, with the
    /// `floor(v + .5)` (16-bit) or `floor(v / 257. + .5)` (8-bit) rounding of C, then a newline. `encoded` should
    /// hold one entry per output channel.
    // DIVERGENCE(transicc-core-print): C reads Encoded[i] for every channel, so a short slice is undefined. Here the
    // missing entries read as 0.
    pub fn print_encoded_results(&self, encoded: &[u16], out: &mut dyn Write) -> io::Result<()> {
        let (names, _) = self.output_names();
        let verbose = self.cli.verbose();
        let (hex, w16) = (self.options.in_hexa, self.options.width16);
        for i in 0..Self::channels(self.output_space) {
            if verbose > 0 {
                out.write_all(&channel_name(names, i))?;
                write!(out, "=")?;
            }
            let v = encoded.get(i).copied().unwrap_or(0) as u32;
            let n: i32 =
                if w16 { floor(v as f64 + 0.5) as i32 } else { floor(v as f64 / 257.0 + 0.5) as i32 };
            match (hex, w16) {
                (true, true) => write!(out, "0x{:04X} ", n)?,
                (true, false) => write!(out, "0x{:02X} ", n)?,
                (false, _) => write!(out, "{} ", n)?,
            }
        }
        writeln!(out)
    }

    /// C: `PrintPCSFloat` (utils/transicc/transicc.c). With `-v2` and up, runs the input through the XYZ and Lab transforms and prints
    /// `[PCS] Lab=(...) XYZ=(...)` with the XYZ values times 100. It prints nothing without those transforms.
    pub fn print_pcs_float(&self, input: PixelInput<'_>, out: &mut dyn Write) -> io::Result<()> {
        let (Some(xyz_t), Some(lab_t)) = (&self.pcs_xyz, &self.pcs_lab) else {
            return Ok(());
        };
        if self.cli.verbose() <= 1 {
            return Ok(());
        }
        let inbuf = input.to_bytes();
        let mut xyz_buf = [0u8; MAX_CHANNELS * 8];
        let mut lab_buf = [0u8; MAX_CHANNELS * 8];
        xyz_t.apply(&inbuf, &mut xyz_buf, 1);
        lab_t.apply(&inbuf, &mut lab_buf, 1);
        let xyz = [f64_at(&xyz_buf, 0), f64_at(&xyz_buf, 1), f64_at(&xyz_buf, 2)];
        let lab = [f64_at(&lab_buf, 0), f64_at(&lab_buf, 1), f64_at(&lab_buf, 2)];
        writeln!(
            out,
            "[PCS] Lab=({},{},{}) XYZ=({},{},{})",
            format_f4(lab[0]),
            format_f4(lab[1]),
            format_f4(lab[2]),
            format_f4(xyz[0] * 100.0),
            format_f4(xyz[1] * 100.0),
            format_f4(xyz[2] * 100.0)
        )
    }

    /// C: `PrintPCSEncoded` (utils/transicc/transicc.c). With `-v2` and up, prints the raw 16-bit PCS encodings of the same input as
    /// `[PCS] Lab=(0x....) XYZ=(0x....)`. The transforms must be 16-bit, which is how the main loop uses this.
    // DIVERGENCE(transicc-core-print): with float output C writes three doubles into a three-word array, which is
    // undefined. Here the first six 16-bit words of the double output are printed.
    pub fn print_pcs_encoded(&self, input: PixelInput<'_>, out: &mut dyn Write) -> io::Result<()> {
        let (Some(xyz_t), Some(lab_t)) = (&self.pcs_xyz, &self.pcs_lab) else {
            return Ok(());
        };
        if self.cli.verbose() <= 1 {
            return Ok(());
        }
        let inbuf = input.to_bytes();
        let mut xyz_buf = [0u8; MAX_CHANNELS * 8];
        let mut lab_buf = [0u8; MAX_CHANNELS * 8];
        xyz_t.apply(&inbuf, &mut xyz_buf, 1);
        lab_t.apply(&inbuf, &mut lab_buf, 1);
        let xyz = [u16_at(&xyz_buf, 0), u16_at(&xyz_buf, 1), u16_at(&xyz_buf, 2)];
        let lab = [u16_at(&lab_buf, 0), u16_at(&lab_buf, 1), u16_at(&lab_buf, 2)];
        writeln!(
            out,
            "[PCS] Lab=(0x{:04X},0x{:04X},0x{:04X}) XYZ=(0x{:04X},0x{:04X},0x{:04X})",
            lab[0], lab[1], lab[2], xyz[0], xyz[1], xyz[2]
        )
    }
}

/// C: `ChannelName` for channel `i`. Past the end of the colorant list C reads an unset name.
// DIVERGENCE(transicc-core-print): the name past the end of the colorant list is empty here.
fn channel_name(names: Option<&[Vec<u8>]>, i: usize) -> Vec<u8> {
    match names {
        Some(n) => n.get(i).cloned().unwrap_or_default(),
        None => format!("Channel #{}", i + 1).into_bytes(),
    }
}

fn f64_at(buf: &[u8], i: usize) -> f64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&buf[i * 8..i * 8 + 8]);
    f64::from_ne_bytes(b)
}

fn u16_at(buf: &[u8], i: usize) -> u16 {
    u16::from_ne_bytes([buf[i * 2], buf[i * 2 + 1]])
}

#[cfg(test)]
mod tests {
    use super::*;
    use lcms_core::format::TYPE_RGB_DBL;

    fn argv(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    fn parse(a: &[&str]) -> Result<Parsed, FatalError> {
        let cli = CliCtx::new("transicc");
        cli.set_verbose(1);
        handle_switches(&cli, &argv(a))
    }

    fn run(a: &[&str]) -> Switches {
        match parse(a) {
            Ok(Parsed::Run(s)) => s,
            other => panic!("unexpected {:?}", other),
        }
    }

    #[test]
    fn defaults_without_options() {
        let s = run(&["transicc"]);
        assert_eq!(s.options, Options::default());
        assert!(s.operands.is_empty());
    }

    #[test]
    fn verbosity_order_matters_as_in_c() {
        let cli = CliCtx::new("transicc");
        cli.set_verbose(1);
        handle_switches(&cli, &argv(&["transicc", "-v2", "-n"])).unwrap();
        assert_eq!(cli.verbose(), 0);
        cli.set_verbose(1);
        handle_switches(&cli, &argv(&["transicc", "-n", "-v2"])).unwrap();
        assert_eq!(cli.verbose(), 2);
    }

    #[test]
    fn flags_and_values() {
        let s = run(&[
            "transicc", "-b", "-e", "-g", "-q", "-s", "-x", "-w", "-t3", "-m2", "-c0", "-i*sRGB", "-o*Lab",
        ]);
        let o = s.options;
        assert!(o.black_point_compensation && o.gamut_check && o.quantize && o.in_hexa && o.width16);
        assert!(!o.is_float && !o.unbounded);
        assert_eq!((o.intent, o.proofing_intent, o.precalc), (3, 2, 0));
        assert_eq!(o.input_profile.as_deref(), Some("*sRGB"));
        assert_eq!(o.output_profile.as_deref(), Some("*Lab"));
    }

    #[test]
    fn attached_and_separate_arguments() {
        let s = run(&["transicc", "-i", "*Lab4", "-p*sRGB", "-!inc.part", "-d", "0.5"]);
        assert_eq!(s.options.input_profile.as_deref(), Some("*Lab4"));
        assert_eq!(s.options.proofing_profile.as_deref(), Some("*sRGB"));
        assert_eq!(s.options.include_part.as_deref(), Some("inc.part"));
        assert_eq!(s.options.adaptation_state, Some(0.5));
    }

    #[test]
    fn device_link_sets_input_and_blocks_output() {
        let s = run(&["transicc", "-l", "x.icc"]);
        assert!(s.options.is_device_link);
        assert_eq!(s.options.input_profile.as_deref(), Some("x.icc"));
        assert_eq!(
            parse(&["transicc", "-l", "x.icc", "-o", "y"]).unwrap_err().message,
            "icctrans: Device-link already specified"
        );
        assert_eq!(
            parse(&["transicc", "-l", "x.icc", "-i", "y"]).unwrap_err().message,
            "icctrans: Device-link already specified"
        );
    }

    #[test]
    fn more_than_two_operands_force_float() {
        let s = run(&["transicc", "-e", "a", "b", "c"]);
        assert!(s.options.is_float);
        assert_eq!(s.operands, ["a", "b", "c"]);
        let s = run(&["transicc", "-e", "a", "b"]);
        assert!(!s.options.is_float);
        assert_eq!(s.operands, ["a", "b"]);
    }

    #[test]
    fn help_and_unknown_options() {
        assert_eq!(parse(&["transicc", "--help"]).unwrap(), Parsed::Help);
        assert_eq!(
            parse(&["transicc", "--foo"]).unwrap_err().message,
            "Unknown option - run without args to see valid ones.\n"
        );
        assert_eq!(
            parse(&["transicc", "-z"]).unwrap_err().message,
            "Unknown option - run without args to see valid ones.\n"
        );
    }

    #[test]
    fn range_checks_report_the_c_text() {
        assert_eq!(parse(&["transicc", "-c4"]).unwrap_err().message, "Unknown precalc mode '4'");
        assert_eq!(parse(&["transicc", "-m4"]).unwrap_err().message, "Unknown Proofing Intent '4'");
        assert_eq!(parse(&["transicc", "-m-1"]).unwrap_err().message, "Unknown Proofing Intent '-1'");
        assert_eq!(parse(&["transicc", "-v9"]).unwrap_err().message, "Unknown verbosity level '9'");
        assert_eq!(
            parse(&["transicc", "-d1.5"]).unwrap_err().message,
            "Adaptation states should be between 0 and 1"
        );
        // NaN is not caught by the C comparisons, so it is accepted.
        assert!(matches!(parse(&["transicc", "-dnan"]).unwrap(), Parsed::Run(_)));
    }

    #[test]
    fn format_f4_matches_glibc_spelling() {
        assert_eq!(format_f4(0.5), "0.5000");
        assert_eq!(format_f4(-0.0), "-0.0000");
        assert_eq!(format_f4(0.03125), "0.0312");
        assert_eq!(format_f4(f64::NAN), "nan");
        assert_eq!(format_f4(-f64::NAN), "-nan");
        assert_eq!(format_f4(f64::NEG_INFINITY), "-inf");
    }

    fn session(a: &[&str]) -> (CliCtx, Session) {
        let cli = CliCtx::new("transicc");
        cli.set_verbose(1);
        let sw = match handle_switches(&cli, &argv(a)).unwrap() {
            Parsed::Run(s) => s,
            Parsed::Help => panic!("help"),
        };
        let ctx = Context::default();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let s = open_transforms(&ctx, &cli, &sw.options, &mut out, &mut err)
            .unwrap_or_else(|e| panic!("{:?}", e));
        (cli, s)
    }

    #[test]
    fn srgb_to_lab_names_and_ranges() {
        let (_, s) = session(&["transicc", "-i*sRGB", "-o*Lab"]);
        assert_eq!(s.input_space, ColorSpaceSig::RGB);
        assert_eq!(s.output_space, ColorSpaceSig::LAB);
        assert_eq!(s.ranges, Ranges { input: 255.0, output: 1.0 });
        assert_eq!(s.output_colorant.as_deref(), Some(&[b"L*".to_vec(), b"a*".to_vec(), b"b*".to_vec()][..]));
        assert!(!s.input_named_color);
        assert!(s.pcs_xyz.is_none());
        assert_eq!(s.main.input_format(), TYPE_RGB_DBL);
    }

    #[test]
    fn float_print_scales_quantizes_and_clamps() {
        let (cli, s) = session(&["transicc", "-i*sRGB", "-o*Lab", "-q", "-s"]);
        let mut out = Vec::new();
        s.print_float_results(&[0.5, -0.25, 2.0], &mut out).unwrap();
        // Lab output range is 1. -0.25 rounds to 0 and 2.0 is clamped to the range 1.
        assert_eq!(String::from_utf8(out).unwrap(), "L*=1.0000 a*=0.0000 b*=1.0000 \n");
        cli.set_verbose(0);
        let mut out = Vec::new();
        s.print_float_results(&[0.25, 0.0, 0.0], &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "0.0000 0.0000 0.0000 \n");
    }

    #[test]
    fn encoded_print_rounds_as_c() {
        let (_, s) = session(&["transicc", "-i*sRGB", "-o*Lab", "-e", "-x"]);
        let mut out = Vec::new();
        s.print_encoded_results(&[0xFFFF, 0x8080, 0x0101], &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "L*=0xFF a*=0x80 b*=0x01 \n");
        let (_, s) = session(&["transicc", "-i*sRGB", "-o*Lab", "-e", "-w"]);
        let mut out = Vec::new();
        s.print_encoded_results(&[0xFFFF, 128, 129], &mut out).unwrap();
        assert_eq!(String::from_utf8(out).unwrap(), "L*=65535 a*=128 b*=129 \n");
    }

    #[test]
    fn pcs_lines_only_with_verbose_two() {
        let (cli, s) = session(&["transicc", "-i*sRGB", "-o*Lab", "-v2"]);
        assert!(s.pcs_xyz.is_some() && s.pcs_lab.is_some());
        let mut out = Vec::new();
        s.print_pcs_float(PixelInput::Floats(&[1.0, 1.0, 1.0]), &mut out).unwrap();
        let line = String::from_utf8(out).unwrap();
        assert!(line.starts_with("[PCS] Lab=(100.0000,"), "{}", line);
        cli.set_verbose(1);
        let mut out = Vec::new();
        s.print_pcs_float(PixelInput::Floats(&[1.0, 1.0, 1.0]), &mut out).unwrap();
        assert!(out.is_empty());
        // The input format of sRGB is the double one.
        assert_eq!(s.main.input_format(), TYPE_RGB_DBL);
    }
}
