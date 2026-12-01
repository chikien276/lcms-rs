//! `wtpt [-l] [-c] [-x] [<ICC profile>]`: prints the media white point of a profile.
//! C: `utils/samples/wtpt.c` `main`. Unit: samples-tools.
use lcms_core::context::Context;
use lcms_core::error::signal_error;
use lcms_std::cli::common::FatalError;
use lcms_std::cli::support::{init_utils, Opt, XGetOpt};
use lcms_std::clock::SystemClock;
use lcms_std::io::open_profile_from_file;
use lcms_std::samples::{format_white_point, read_white_point, wtpt_help_text, ShowFlags};
use std::env;
use std::io::Write;
use std::process::ExitCode;

/// C: `FatalError("Unknown option - run without args to see valid ones.\n")`.
const UNKNOWN_OPTION: &str = "Unknown option - run without args to see valid ones.\n";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let mut ctx = Context::new();
    let cli = init_utils(&mut ctx, "wtpt");

    // C: HandleSwitches
    let mut show = ShowFlags::default();
    let mut xg = XGetOpt::new(&args);
    loop {
        match xg.next_opt("lcx") {
            Opt::Eof => break,
            Opt::Letter(b'l') => show.lab = true,
            Opt::Letter(b'c') => show.lch = true,
            Opt::Letter(b'x') => show.xyz = false,
            _ => return ExitCode::from(cli.report_fatal(&FatalError::new(UNKNOWN_OPTION)) as u8),
        }
    }

    let nargs = args.len() as isize - xg.optind as isize;
    if nargs != 1 {
        // C: Help() prints usage to stderr and calls exit(0).
        let _ = std::io::stderr().write_all(wtpt_help_text().as_bytes());
        return ExitCode::SUCCESS;
    }

    let path = &args[xg.optind];
    let profile = match open_profile_from_file(&ctx, path, "r", &SystemClock) {
        Ok(p) => p,
        Err(e) => {
            let _ = signal_error(&ctx, e.code, &e.msg);
            return ExitCode::from(1);
        }
    };
    let wt = match read_white_point(&profile) {
        Ok(w) => w,
        Err(e) => {
            let _ = signal_error(&ctx, e.code, &e.msg);
            return ExitCode::from(1);
        }
    };
    print!("{}", format_white_point(&wt, show));
    ExitCode::SUCCESS
}
