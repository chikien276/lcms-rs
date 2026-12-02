//! `transicc`: the Little-CMS color transform tool. C: `utils/transicc/transicc.c` `main`.
use lcms_std::cli::transicc::run::run;
use std::io::{self, IsTerminal, Write};

fn main() {
    let argv: Vec<String> = std::env::args_os().map(|a| a.to_string_lossy().into_owned()).collect();
    let stdin = io::stdin();
    let tty = stdin.is_terminal();
    let mut input = stdin.lock();
    let mut out = io::stdout().lock();
    let mut err = io::stderr().lock();
    let status = run(&argv, &mut input, tty, &mut out, &mut err);
    let _ = out.flush();
    let _ = err.flush();
    std::process::exit(status);
}
