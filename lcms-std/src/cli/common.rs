//! Shared helpers of the command-line tools. C: `utils/common/vprf.c` (`OpenStockProfile`, `PrintBuiltins`,
//! `PrintRenderingIntents`, `PrintInfo`, `PrintColorantTable`, `PrintProfileInformation`, `PixelTypeFromChanCount`,
//! `ChanCountFromPixelType`) and the static `ComponentNames` / `SetRange` of `utils/transicc/transicc.c`.
//! Unit: utils-common-core.
//!
//! The C helpers write to the process streams, and `FatalError` exits. Here the writers are passed in (`stdout` and
//! `stderr` are the caller's choice), the global `Verbose` is a parameter, and `FatalError` becomes a
//! [`FatalError`] value that the caller turns into a message and an exit status. The `InputRange`/`OutputRange`
//! globals of transicc become [`Ranges`]. The `FatalError` type is defined here because `utils-std-support`, which
//! comes later, builds on it.
//!
//! Stock profiles take a clock (PLAN D13), so the creation date is the one C gets from `time()`. The file fallback of
//! `OpenStockProfile` is not here. It belongs to `utils-std-support`, which calls [`stock_profile`] first.
use lcms_core::context::Context;
use lcms_core::error::{signal_error, strcasecmp, Result};
use lcms_core::format::{
    PT_Lab, PT_YCbCr, PT_CMY, PT_CMYK, PT_GRAY, PT_MCH10, PT_MCH11, PT_MCH12, PT_MCH13, PT_MCH14, PT_MCH15,
    PT_MCH2, PT_MCH3, PT_MCH4, PT_MCH5, PT_MCH6, PT_MCH7, PT_MCH8, PT_MCH9, PT_RGB, PT_YUV,
};
use lcms_core::gamma::ToneCurve;
use lcms_core::iccio::info::{get_profile_info_ascii, InfoType};
use lcms_core::intents::registry::supported_intents;
use lcms_core::io::Clock;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, TagSig};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::CieXyY;
use lcms_core::virt::oklab::create_oklab_profile_with_clock;
use lcms_core::virt::rgb::create_srgb_profile_with_clock;
use lcms_core::virt::simple::{
    create_gray_profile_with_clock, create_lab2_profile_with_clock, create_lab4_profile_with_clock,
    create_linearization_device_link_with_clock, create_null_profile_with_clock,
    create_xyz_profile_with_clock,
};
use lcms_core::wtpnt::{d50_xyy, white_point_from_temp};
use std::fmt;
use std::io::{self, Write};

/// C: the `200` capacity passed to `cmsGetSupportedIntents` in `PrintRenderingIntents`.
const MAX_LISTED_INTENTS: usize = 200;

/// A fatal error of a command-line tool. C `FatalError` prints `[prog fatal error]: msg` and exits with status 1.
/// Here the message is carried in the value, and the binary prints it and exits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FatalError {
    pub message: String,
}

impl FatalError {
    /// C: `FatalError(frm, ...)`. The formatted message, without the `[prog fatal error]: ` prefix.
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into() }
    }
}

impl fmt::Display for FatalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for FatalError {}

// ------------------------------------------------------------------------------------------------------------------
// Pixel types

/// C: `PixelTypeFromChanCount` (utils/common/vprf.c). The `PT_*` pixel type for `n` channels: 1 gives `PT_GRAY`,
/// 2 to 15 give `PT_MCHn` (3 gives `PT_MCH3`, not `PT_RGB`), 4 gives `PT_CMYK`, and anything else is fatal.
pub fn pixel_type_from_chan_count(n: i32) -> std::result::Result<u32, FatalError> {
    let pt = match n {
        1 => PT_GRAY,
        2 => PT_MCH2,
        3 => PT_MCH3,
        4 => PT_CMYK,
        5 => PT_MCH5,
        6 => PT_MCH6,
        7 => PT_MCH7,
        8 => PT_MCH8,
        9 => PT_MCH9,
        10 => PT_MCH10,
        11 => PT_MCH11,
        12 => PT_MCH12,
        13 => PT_MCH13,
        14 => PT_MCH14,
        15 => PT_MCH15,
        _ => return Err(FatalError::new(format!("What a weird separation of {} channels?!?!", n))),
    };
    Ok(pt)
}

/// C: `ChanCountFromPixelType` (utils/common/vprf.c). Number of channels of a `PT_*` pixel type.
///
/// Replicated quirk: `PT_MCH13` gives 12, as in C. Its only caller is the tools, and the differential test pins it.
/// `PT_XYZ`, `PT_YUVK`, `PT_HSV`, `PT_HLS`, `PT_Yxy`, `PT_LabV2`, `PT_MCH1` and `PT_ANY` are not in the C switch,
/// so they are fatal here too.
// The PT_* constants are upper-case in lcms-core's naming (as in C), so the match arms use them as patterns.
#[allow(non_upper_case_globals)]
pub fn chan_count_from_pixel_type(pt: i32) -> std::result::Result<u32, FatalError> {
    let Some(pt) = u32::try_from(pt).ok() else {
        return Err(unsupported_channels(pt));
    };
    let n = match pt {
        PT_GRAY => 1,
        PT_RGB | PT_CMY | PT_Lab | PT_YUV | PT_YCbCr => 3,
        PT_CMYK => 4,
        PT_MCH2 => 2,
        PT_MCH3 => 3,
        PT_MCH4 => 4,
        PT_MCH5 => 5,
        PT_MCH6 => 6,
        PT_MCH7 => 7,
        PT_MCH8 => 8,
        PT_MCH9 => 9,
        PT_MCH10 => 10,
        PT_MCH11 => 11,
        PT_MCH12 => 12,
        // C returns 12 for PT_MCH13 (vprf.c). Replicated, see the doc comment.
        PT_MCH13 => 12,
        PT_MCH14 => 14,
        PT_MCH15 => 15,
        _ => return Err(unsupported_channels(pt as i32)),
    };
    Ok(n)
}

fn unsupported_channels(pt: i32) -> FatalError {
    FatalError::new(format!("Unsupported color space of {} channels", pt))
}

// ------------------------------------------------------------------------------------------------------------------
// Stock profiles

/// C: `OpenStockProfile` (utils/common/vprf.c), built-in names only. `name == None` is sRGB, as in C. Matching ignores
/// ASCII case (`cmsstrcasecmp`). Returns `None` when `name` is not a built-in, so the caller can open a file instead,
/// as C does at the end of `OpenStockProfile`.
///
/// `clock` gives the creation date, as C's `time()` does. A stock name that is not built in never reaches this
/// function as a profile.
pub fn stock_profile(ctx: &Context, clock: &dyn Clock, name: Option<&[u8]>) -> Option<Result<Profile>> {
    let Some(name) = name else {
        return Some(create_srgb_profile_with_clock(ctx, clock));
    };
    let is = |s: &[u8]| strcasecmp(name, s) == 0;

    if is(b"*Lab2") {
        return Some(create_lab2_profile_with_clock(ctx, clock, None));
    }
    if is(b"*Lab4") || is(b"*Lab") {
        return Some(create_lab4_profile_with_clock(ctx, clock, None));
    }
    if is(b"*LabD65") {
        // C: cmsWhitePointFromTemp(&D65xyY, 6504). 6504 K is always in range, so the error arm never runs.
        return Some(match white_point_from_temp(6504.0) {
            Ok(wp) => create_lab4_profile_with_clock(ctx, clock, Some(&wp)),
            Err(e) => Err(e),
        });
    }
    if is(b"*XYZ") {
        return Some(create_xyz_profile_with_clock(ctx, clock));
    }
    if is(b"*Gray22") {
        return Some(gray_profile(ctx, clock, 2.2));
    }
    if is(b"*Gray30") {
        return Some(gray_profile(ctx, clock, 3.0));
    }
    if is(b"*srgb") {
        return Some(create_srgb_profile_with_clock(ctx, clock));
    }
    if is(b"*null") {
        return Some(create_null_profile_with_clock(ctx, clock));
    }
    if is(b"*oklab") {
        return Some(create_oklab_profile_with_clock(ctx, clock));
    }
    if is(b"*Lin2222") {
        return Some(lin2222_profile(clock));
    }
    None
}

/// C: `*Gray22` / `*Gray30`. `cmsBuildGamma(ContextID, g)` and `cmsCreateGrayProfileTHR(ContextID, cmsD50_xyY(), .)`.
fn gray_profile(ctx: &Context, clock: &dyn Clock, gamma: f64) -> Result<Profile> {
    let curve = ToneCurve::build_gamma(ctx, gamma)?;
    let wp: CieXyY = d50_xyy();
    create_gray_profile_with_clock(ctx, clock, Some(&wp), Some(&curve))
}

/// C: `*Lin2222`. `cmsBuildGamma(0, 2.2)` and `cmsCreateLinearizationDeviceLink(cmsSigCmykData, Gamma4)`. The C
/// non-THR wrappers use context 0 whatever the caller's context is, so the default context is used here too.
fn lin2222_profile(clock: &dyn Clock) -> Result<Profile> {
    let ctx = Context::default();
    let gamma = ToneCurve::build_gamma(&ctx, 2.2)?;
    let curves = [gamma.clone(), gamma.clone(), gamma.clone(), gamma];
    create_linearization_device_link_with_clock(&ctx, clock, ColorSpaceSig::CMYK, &curves)
}

// ------------------------------------------------------------------------------------------------------------------
// Help text

/// C: `PrintBuiltins` (utils/common/vprf.c). The built-in profile help, which C writes to stderr.
pub fn write_builtins(w: &mut dyn Write) -> io::Result<()> {
    w.write_all(
        b"\nBuilt-in profiles:\n\n\
\t*Lab2  -- D50-based v2 CIEL*a*b\n\
\t*Lab4  -- D50-based v4 CIEL*a*b\n\
\t*Lab   -- D50-based v4 CIEL*a*b\n\
\t*XYZ   -- CIE XYZ (PCS)\n\
\t*sRGB  -- sRGB color space\n\
\t*Gray22 - Monochrome of Gamma 2.2\n\
\t*Gray30 - Monochrome of Gamma 3.0\n\
\t*null   - Monochrome black for all input\n\
\t*Lin2222- CMYK linearization of gamma 2.2 on each channel\n\n",
    )
}

/// C: `PrintRenderingIntents` (utils/common/vprf.c). The `-t<n>` help: the first 200 supported intents, one per line,
/// then a blank line. C writes this to stderr.
pub fn write_rendering_intents(ctx: &Context, w: &mut dyn Write) -> io::Result<()> {
    w.write_all(b"-t<n> rendering intent:\n\n")?;
    for (code, description) in supported_intents(ctx).into_iter().take(MAX_LISTED_INTENTS) {
        writeln!(w, "\t{} - {}", code, description)?;
    }
    w.write_all(b"\n")
}

// ------------------------------------------------------------------------------------------------------------------
// Profile information

/// C: `PrintInfo` (static, utils/common/vprf.c). Prints the `en/US` text of an info string followed by a newline. The
/// text is cut at its first NUL, as `strlen` does, and nothing is printed when it is empty.
pub fn print_info(p: &Profile, info: InfoType, w: &mut dyn Write) -> io::Result<()> {
    let len = get_profile_info_ascii(p, info, b"en", b"US", None);
    if len == 0 {
        return Ok(());
    }
    let mut buf = vec![0u8; len as usize];
    get_profile_info_ascii(p, info, b"en", b"US", Some(&mut buf));
    let text = c_str(&buf);
    if !text.is_empty() {
        w.write_all(text)?;
        w.write_all(b"\n")?;
    }
    Ok(())
}

/// C: `PrintColorantTable` (static, utils/common/vprf.c). When the tag exists, prints `Title:`, then one tab-indented
/// name per colorant, then a blank line. An unreadable tag prints `(Unavailable)` instead, with no blank line.
pub fn print_colorant_table(p: &Profile, sig: TagSig, title: &str, w: &mut dyn Write) -> io::Result<()> {
    if !p.is_tag(sig) {
        return Ok(());
    }
    writeln!(w, "{}:", title)?;

    let value = match p.read_tag(sig) {
        Ok(v) => v,
        Err(e) => {
            // C: cmsReadTag signals the error to the log and returns NULL.
            signal_error(p.context(), e.code, &e.msg);
            None
        }
    };
    // DIVERGENCE(utils-common-core): C casts whatever cmsReadTag returns to cmsNAMEDCOLORLIST, which is undefined for
    // any other tag type. Here a tag that is not a named color list is reported as unavailable.
    let Some(list) = value.as_deref().and_then(|v| match v {
        TagValue::NamedColors(l) => Some(l),
        _ => None,
    }) else {
        return w.write_all(b"(Unavailable)\n");
    };

    for i in 0..list.count() {
        if let Some(info) = list.info(i) {
            w.write_all(b"\t")?;
            w.write_all(c_str(info.name))?;
            w.write_all(b"\n")?;
        }
    }
    w.write_all(b"\n")
}

/// C: `PrintProfileInformation` (utils/common/vprf.c). Prints the description, manufacturer, model and copyright lines
/// to `out`, then the colorant tables when `verbose > 2`, then a blank line. A missing profile writes
/// `*Wrong or corrupted profile*` to `err`. `verbose` is the tool's `Verbose` setting.
pub fn print_profile_information(
    p: Option<&Profile>,
    verbose: i32,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> io::Result<()> {
    let Some(p) = p else {
        return err.write_all(b"*Wrong or corrupted profile*\n");
    };

    print_info(p, InfoType::Description, out)?;
    print_info(p, InfoType::Manufacturer, out)?;
    print_info(p, InfoType::Model, out)?;
    print_info(p, InfoType::Copyright, out)?;

    if verbose > 2 {
        print_colorant_table(p, TagSig::COLORANT_TABLE, "Input colorant table", out)?;
        print_colorant_table(p, TagSig::COLORANT_TABLE_OUT, "Input colorant out table", out)?;
    }

    out.write_all(b"\n")
}

/// The text up to the first NUL byte (C `strlen` on a string buffer).
fn c_str(b: &[u8]) -> &[u8] {
    match b.iter().position(|&c| c == 0) {
        Some(i) => &b[..i],
        None => b,
    }
}

// ------------------------------------------------------------------------------------------------------------------
// Channel names and ranges (transicc)

/// C: the `InputRange` and `OutputRange` globals of transicc.c, written by `SetRange`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ranges {
    pub input: f64,
    pub output: f64,
}

impl Ranges {
    /// C: `SetRange(range, IsInput)` (transicc.c).
    pub fn set(&mut self, range: f64, is_input: bool) {
        if is_input {
            self.input = range;
        } else {
            self.output = range;
        }
    }
}

/// C: `ComponentNames` (static, utils/transicc/transicc.c). The channel names of a color space, and the range it
/// implies, which is stored with [`Ranges::set`] as C does. Spaces without a name table get `Channel #n` (1-based)
/// names, one per channel. Unknown spaces get no names.
pub fn component_names(space: ColorSpaceSig, is_input: bool, ranges: &mut Ranges) -> Vec<String> {
    let (range, names): (f64, &[&str]) = if space == ColorSpaceSig::XYZ {
        (100.0, &["X", "Y", "Z"])
    } else if space == ColorSpaceSig::LAB {
        (1.0, &["L*", "a*", "b*"])
    } else if space == ColorSpaceSig::LUV {
        (1.0, &["L", "u", "v"])
    } else if space == ColorSpaceSig::YCBCR {
        (255.0, &["Y", "Cb", "Cr"])
    } else if space == ColorSpaceSig::YXY {
        (1.0, &["Y", "x", "y"])
    } else if space == ColorSpaceSig::RGB {
        (255.0, &["R", "G", "B"])
    } else if space == ColorSpaceSig::GRAY {
        (255.0, &["G"])
    } else if space == ColorSpaceSig::HSV {
        (255.0, &["H", "s", "v"])
    } else if space == ColorSpaceSig::HLS {
        (255.0, &["H", "l", "s"])
    } else if space == ColorSpaceSig::CMYK {
        (1.0, &["C", "M", "Y", "K"])
    } else if space == ColorSpaceSig::CMY {
        (1.0, &["C", "M", "Y"])
    } else {
        ranges.set(1.0, is_input);
        let n = lcms_core::pcs::spaces::channels_of_color_space(space);
        return (0..n.max(0)).map(|i| format!("Channel #{}", i + 1)).collect();
    };
    ranges.set(range, is_input);
    names.iter().map(|s| String::from(*s)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use lcms_core::io::FixedClock;
    use lcms_core::types::DateTime;

    fn clock() -> FixedClock {
        FixedClock(DateTime::default())
    }

    #[test]
    fn pixel_type_table() {
        assert_eq!(pixel_type_from_chan_count(1), Ok(PT_GRAY));
        assert_eq!(pixel_type_from_chan_count(3), Ok(PT_MCH3));
        assert_eq!(pixel_type_from_chan_count(15), Ok(PT_MCH15));
        assert_eq!(
            pixel_type_from_chan_count(0).unwrap_err().message,
            "What a weird separation of 0 channels?!?!"
        );
        assert_eq!(
            pixel_type_from_chan_count(16).unwrap_err().message,
            "What a weird separation of 16 channels?!?!"
        );
    }

    #[test]
    fn chan_count_table() {
        assert_eq!(chan_count_from_pixel_type(PT_CMYK as i32), Ok(4));
        assert_eq!(chan_count_from_pixel_type(PT_MCH13 as i32), Ok(12));
        assert_eq!(
            chan_count_from_pixel_type(-1).unwrap_err().message,
            "Unsupported color space of -1 channels"
        );
    }

    #[test]
    fn component_names_follow_the_transicc_tables() {
        let mut r = Ranges::default();
        assert_eq!(component_names(ColorSpaceSig::XYZ, true, &mut r), ["X", "Y", "Z"]);
        assert_eq!(r.input, 100.0);
        assert_eq!(r.output, 0.0);
        assert_eq!(component_names(ColorSpaceSig::RGB, false, &mut r), ["R", "G", "B"]);
        assert_eq!(r.output, 255.0);
        // Spaces without a table get numbered channels, with range 1.
        assert_eq!(
            component_names(ColorSpaceSig::MCH5, true, &mut r),
            ["Channel #1", "Channel #2", "Channel #3", "Channel #4", "Channel #5"]
        );
        assert_eq!(r.input, 1.0);
        assert!(component_names(ColorSpaceSig(0), true, &mut r).is_empty());
    }

    #[test]
    fn stock_names_match_case_insensitively() {
        let ctx = Context::default();
        assert!(stock_profile(&ctx, &clock(), None).is_some());
        assert!(stock_profile(&ctx, &clock(), Some(b"*SRGB")).is_some());
        assert!(stock_profile(&ctx, &clock(), Some(b"*lab")).is_some());
        assert!(stock_profile(&ctx, &clock(), Some(b"sRGB")).is_none());
        assert!(stock_profile(&ctx, &clock(), Some(b"*Lab2 ")).is_none());
    }

    #[test]
    fn help_texts_are_written() {
        let mut b = Vec::new();
        write_builtins(&mut b).unwrap();
        assert!(b.starts_with(b"\nBuilt-in profiles:\n\n\t*Lab2  -- D50-based v2 CIEL*a*b\n"));
        let mut b = Vec::new();
        write_rendering_intents(&Context::default(), &mut b).unwrap();
        assert!(b.starts_with(b"-t<n> rendering intent:\n\n\t0 - Perceptual\n"));
    }

    #[test]
    fn missing_profile_reports_on_stderr() {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        print_profile_information(None, 0, &mut out, &mut err).unwrap();
        assert!(out.is_empty());
        assert_eq!(err, b"*Wrong or corrupted profile*\n");
    }
}
