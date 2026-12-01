//! `vericc --r<version> iccprofile.icc`: rewrites the profile header version in place.
//! C: `utils/samples/vericc.c` `main`. Unit: samples-tools.
use lcms_core::context::Context;
use lcms_std::clock::SystemClock;
use lcms_std::samples::{parse_version_arg, rewrite_profile_version, VersionArg, VERICC_USAGE};
use std::env;
use std::io::Write;
use std::process::ExitCode;

fn print_usage() -> ExitCode {
    let _ = std::io::stderr().write_all(VERICC_USAGE.as_bytes());
    // C: PrintUsage returns 0 and main returns that value.
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() != 3 {
        return print_usage();
    }

    let version = match parse_version_arg(&args[1]) {
        VersionArg::Usage => return print_usage(),
        VersionArg::MissingNumber => {
            eprintln!("Wrong version number");
            return ExitCode::from(1);
        }
        VersionArg::Version(v) => v,
    };

    let ctx = Context::new();
    if rewrite_profile_version(&ctx, &args[2], version, &SystemClock).is_err() {
        eprintln!("'{}': cannot open", args[2]);
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}
