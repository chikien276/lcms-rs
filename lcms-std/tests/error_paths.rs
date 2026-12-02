//! File-backed error paths (unit `test-error-paths`, std side). C: `testbed/testcms2.c`, `CheckBadProfiles`
//! (the file-name cases). The in-memory cases are in `lcms-core/tests/error_paths.rs`.
//!
//! Every case must return `Err`. The C error count (`SimultaneousErrors == 9`) is not reproduced.
use lcms_core::context::Context;
use lcms_std::clock::SystemClock;
use lcms_std::io::open_profile_from_file;
use std::path::PathBuf;

fn testbed(name: &str) -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "..", "littlecms", "testbed", name].iter().collect()
}

#[test]
fn bad_profile_file_names_fail() {
    let ctx = Context::new();
    let clock = SystemClock;

    // C: cmsOpenProfileFromFileTHR(DbgThread(), "IDoNotExist.icc", "r") -> NULL
    assert!(
        open_profile_from_file(&ctx, testbed("IDoNotExist.icc"), "r", &clock).is_err(),
        "missing file opened"
    );
    // C: "IAmIllFormed*.icc"
    assert!(
        open_profile_from_file(&ctx, testbed("IAmIllFormed*.icc"), "r", &clock).is_err(),
        "ill-formed name opened"
    );
    // C: "" (no profile name)
    assert!(open_profile_from_file(&ctx, "", "r", &clock).is_err(), "empty name opened");
    // C: ".." (a directory, not a profile)
    assert!(open_profile_from_file(&ctx, "..", "r", &clock).is_err(), "directory opened");
    // C: bad access mode "@"
    assert!(
        open_profile_from_file(&ctx, testbed("IHaveBadAccessMode.icc"), "@", &clock).is_err(),
        "bad access mode opened"
    );
    // C: bad.icc and toosmall.icc on disk
    assert!(open_profile_from_file(&ctx, testbed("bad.icc"), "r", &clock).is_err(), "bad.icc opened");
    assert!(
        open_profile_from_file(&ctx, testbed("toosmall.icc"), "r", &clock).is_err(),
        "toosmall.icc opened"
    );
}

#[test]
fn good_profile_file_control_opens() {
    // Control: the same helper opens a valid file, so the failures above are not from a broken helper.
    let ctx = Context::new();
    assert!(open_profile_from_file(&ctx, testbed("test1.icc"), "r", &SystemClock).is_ok());
}
