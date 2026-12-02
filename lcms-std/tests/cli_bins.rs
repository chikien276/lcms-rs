//! The `transicc`, `linkicc` and `psicc` executables (`src/bin`). Each is run as a process and checked against the
//! library `run` it wraps, so these tests cover only the wrapper: arguments, stdin, the streams and the exit status.
use lcms_std::cli;
use lcms_std::clock::SystemClock;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

fn testbed(name: &str) -> String {
    let p: PathBuf = [env!("CARGO_MANIFEST_DIR"), "..", "littlecms", "testbed", name].iter().collect();
    p.to_string_lossy().into_owned()
}

fn argv(prog: &str, args: &[&str]) -> Vec<String> {
    std::iter::once(prog).chain(args.iter().copied()).map(String::from).collect()
}

fn exec(bin: &str, args: &[&str], stdin: &[u8]) -> Output {
    let mut child = Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn transicc_bin_matches_run() {
    let input = b"255 0 0\n0 128 255\n";
    for args in [&["-i*sRGB", "-o*Lab", "-n"][..], &["-h"][..]] {
        let got = exec(env!("CARGO_BIN_EXE_transicc"), args, input);
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let status = cli::transicc::run::run(&argv("transicc", args), &mut &input[..], false, &mut out, &mut err);
        assert_eq!(got.status.code(), Some(status), "{args:?}");
        assert_eq!(got.stdout, out, "{args:?}");
        assert_eq!(got.stderr, err, "{args:?}");
    }
}

#[test]
fn psicc_bin_matches_run() {
    // A CSA (-i) has no creation date, so the output does not depend on the clock.
    let profile = testbed("test5.icc");
    for args in [&["-i", profile.as_str()][..], &["-h"][..]] {
        let got = exec(env!("CARGO_BIN_EXE_psicc"), args, b"");
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let status = cli::psicc::run(&argv("psicc", args), &SystemClock, &mut out, &mut err);
        assert_eq!(got.status.code(), Some(status), "{args:?}");
        assert_eq!(got.stdout, out, "{args:?}");
        assert_eq!(got.stderr, err, "{args:?}");
    }
}

#[test]
fn linkicc_bin_writes_a_device_link() {
    let dir = std::env::temp_dir().join(format!("lcms-std-cli-bins-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("link.icc");
    let path_s = path.to_string_lossy().into_owned();

    let got = exec(env!("CARGO_BIN_EXE_linkicc"), &["-o", &path_s, "*sRGB", "*Lab"], b"");
    assert_eq!(got.status.code(), Some(0), "{}", String::from_utf8_lossy(&got.stderr));
    let icc = std::fs::read(&path).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(&icc[12..16], b"link");
    assert_eq!(&icc[36..40], b"acsp");
    assert_eq!(u32::from_be_bytes(icc[0..4].try_into().unwrap()) as usize, icc.len());

    let got = exec(env!("CARGO_BIN_EXE_linkicc"), &["-h"], b"");
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let status = cli::linkicc::run(&argv("linkicc", &["-h"]), &SystemClock, &mut out, &mut err);
    assert_eq!(got.status.code(), Some(status));
    assert_eq!(got.stdout, out);
    assert_eq!(got.stderr, err);
}
