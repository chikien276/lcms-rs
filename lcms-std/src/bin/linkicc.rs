//! `linkicc`: the Little-CMS device link generator. C: `utils/linkicc/linkicc.c` `main`.
use lcms_std::cli::linkicc::run;
use lcms_std::clock::SystemClock;
use std::io::{self, Write};

fn main() {
    let argv: Vec<String> = std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    let mut out = io::stdout().lock();
    let mut err = io::stderr().lock();
    let status = run(&argv, &SystemClock, &mut out, &mut err);
    let _ = out.flush();
    let _ = err.flush();
    std::process::exit(status);
}
