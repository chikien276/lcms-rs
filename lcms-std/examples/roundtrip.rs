//! `roundtrip <RGB icc profile>`: 8-bit RGB round trip statistics over the whole RGB cube.
//! C: `utils/samples/roundtrip.c` `main`. Unit: samples-tools.
use lcms_core::context::Context;
use lcms_std::clock::SystemClock;
use lcms_std::io::open_profile_from_file;
use lcms_std::samples::{roundtrip_full, roundtrip_report, roundtrip_transform};
use std::env;
use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() != 2 {
        print!("roundtrip <RGB icc profile>\n");
        return ExitCode::from(1);
    }

    let ctx = Context::new();
    let clock = SystemClock;
    let profile = match open_profile_from_file(&ctx, &args[1], "r", &clock) {
        Ok(p) => p,
        Err(_) => {
            print!("invalid profile\n");
            return ExitCode::from(1);
        }
    };

    let xform = match roundtrip_transform(&ctx, &profile) {
        Ok(x) => x,
        Err(_) => {
            print!("Not a valid RGB profile\n");
            return ExitCode::from(1);
        }
    };

    let stats = roundtrip_full(&xform, |r| {
        print!("{}  \r", r);
        let _ = io::stdout().flush();
    });
    print!("{}", roundtrip_report(&stats));
    ExitCode::SUCCESS
}
