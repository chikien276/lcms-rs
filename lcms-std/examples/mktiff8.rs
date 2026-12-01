//! `mktiff8`: writes `lcmstiff8.icm`, a Lab TIFF8 decoding link profile.
//! C: `utils/samples/mktiff8.c` `main`. Unit: samples-tools.
use lcms_core::context::Context;
use lcms_std::clock::SystemClock;
use lcms_std::io::save_profile_to_file;
use lcms_std::samples::{create_tiff8_lab_link, TIFF8_FILE_NAME};
use std::fs;
use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    eprint!("Creating lcmstiff8.icm...");
    let _ = fs::remove_file(TIFF8_FILE_NAME);

    let ctx = Context::new();
    let clock = SystemClock;
    // C ignores a failed open or save here and still prints "Done.".
    if let Ok(profile) = create_tiff8_lab_link(&ctx, &clock) {
        let _ = save_profile_to_file(&profile, TIFF8_FILE_NAME, &clock);
    }

    let _ = std::io::stderr().write_all(b"Done.\n");
    ExitCode::SUCCESS
}
