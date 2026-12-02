//! Tests for the testbed registry (unit `test-registry-fixtures`): the table of `main()` in
//! `testbed/testcms2.c`, its command-line options, the default intents and the fixture set.
//!
//! The check bodies themselves live in their own units' test files. Exhaustive checks are `#[ignore]` and run with
//! `cargo test -- --include-ignored`.
mod common;

use common::registry::{
    format_supported_intents, parse_args, should_run, Group, Kind, Options, CHECKS, DEFAULT_INTENTS,
    LCMS_VERSION,
};
use common::{fixture, FIXTURES};
use lcms_core::Context;
use std::collections::HashSet;
use std::path::PathBuf;

fn count(group: Group) -> usize {
    CHECKS.iter().filter(|c| c.group == group).count()
}

#[test]
fn table_has_the_shape_of_testcms2_main() {
    // Counted from testbed/testcms2.c main(): 8 base rows (incl. profile creation), 142 core rows (6 of them
    // exhaustive), 17 plugin rows.
    assert_eq!(CHECKS.len(), 167);
    assert_eq!(count(Group::Base), 8);
    assert_eq!(count(Group::Core), 142);
    assert_eq!(count(Group::Plugin), 17);
}

#[test]
fn groups_run_in_c_order() {
    let rank = |g: Group| match g {
        Group::Base => 0,
        Group::Core => 1,
        Group::Plugin => 2,
    };
    assert!(CHECKS.windows(2).all(|w| rank(w[0].group) <= rank(w[1].group)));
    assert_eq!(CHECKS[0].c_fn, "CheckBaseTypes");
    assert_eq!(CHECKS.last().unwrap().c_fn, "CheckProfileUserData");
}

#[test]
fn titles_and_c_names_are_unique_and_trimmed() {
    let titles: HashSet<_> = CHECKS.iter().map(|c| c.title).collect();
    assert_eq!(titles.len(), CHECKS.len(), "duplicate title");
    let fns: HashSet<_> = CHECKS.iter().map(|c| c.c_fn).collect();
    assert_eq!(fns.len(), CHECKS.len(), "duplicate C function");
    for c in CHECKS {
        assert_eq!(c.title, c.title.trim(), "title not trimmed: {:?}", c.title);
        assert!(!c.title.is_empty());
    }
}

#[test]
fn exhaustive_rows_are_the_six_gated_in_main() {
    let names: Vec<&str> = CHECKS.iter().filter(|c| c.exhaustive).map(|c| c.c_fn).collect();
    assert_eq!(
        names,
        [
            "ExhaustiveCheck1DLERP",
            "ExhaustiveCheck1DLERPDown",
            "ExaustiveCheck3DinterpolationFloatTetrahedral",
            "ExaustiveCheck3DinterpolationFloatTrilinear",
            "ExhaustiveCheck3DinterpolationTetrahedral16",
            "ExhaustiveCheck3DinterpolationTrilinear16",
        ]
    );
    assert!(CHECKS.iter().filter(|c| c.exhaustive).all(|c| c.group == Group::Core));
}

#[test]
fn setup_rows_only_create_fixtures() {
    let setup: Vec<&str> = CHECKS.iter().filter(|c| c.kind == Kind::Setup).map(|c| c.c_fn).collect();
    assert_eq!(setup, ["CreateTestProfiles", "CreateNamedColorProfile"]);
}

#[test]
fn half_float_rows_are_present_because_c_defines_no_null_half_support() {
    for name in ["CheckFormattersHalf", "CheckPlanarHalf2int8"] {
        assert!(CHECKS.iter().any(|c| c.c_fn == name), "{name} missing");
    }
}

#[test]
fn parse_args_follows_the_argc_rules_of_main() {
    assert_eq!(parse_args(&[]), Options::default());
    assert_eq!(parse_args(&["--exhaustive"]), Options { exhaustive: true, chdir: None });
    assert_eq!(
        parse_args(&["--chdir", "testbed"]),
        Options { exhaustive: false, chdir: Some("testbed".into()) }
    );
    // C only looks at argv[1] when argc is exactly 2 or 3. Anything else is ignored.
    assert_eq!(parse_args(&["--exhaustive", "x"]), Options::default());
    assert_eq!(parse_args(&["--chdir"]), Options::default());
    assert_eq!(parse_args(&["--verbose"]), Options::default());
}

#[test]
fn exhaustive_rows_run_only_with_the_flag() {
    let plain = Options::default();
    let full = Options { exhaustive: true, chdir: None };
    for c in CHECKS {
        assert!(should_run(c, &full));
        assert_eq!(should_run(c, &plain), !c.exhaustive, "{}", c.c_fn);
    }
}

#[test]
fn default_intents_are_in_dictionary_order() {
    // C: DefaultIntents[] in src/cmscnvrt.c, lines 84-93. Codes are the INTENT_* values of lcms2.h.
    let codes: Vec<u32> = DEFAULT_INTENTS.iter().map(|(c, _)| *c).collect();
    assert_eq!(codes, [0, 1, 2, 3, 10, 11, 12, 13, 14, 15]);
    assert_eq!(DEFAULT_INTENTS[4].1, "Perceptual preserving black ink");
    assert_eq!(DEFAULT_INTENTS[9].1, "Saturation preserving black plane");
}

#[test]
fn print_format_matches_the_c_printf_layout() {
    let text = format_supported_intents(&[(0u32, "Perceptual"), (3, "Absolute colorimetric")]);
    assert_eq!(text, "Supported intents:\n\t0 - Perceptual\n\t3 - Absolute colorimetric\n\n");
    let empty: [(u32, &str); 0] = [];
    assert_eq!(format_supported_intents(&empty), "Supported intents:\n\n");
}

#[test]
fn lcms_version_is_the_header_value() {
    // C: include/lcms2.h, LCMS_VERSION. The header check in main() compares it with the library's answer.
    assert_eq!(LCMS_VERSION, 2200);
}

#[test]
fn fixtures_on_disk_match_the_embedded_set() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../littlecms/testbed");
    let mut on_disk: Vec<String> = std::fs::read_dir(&dir)
        .expect("testbed directory")
        .map(|e| e.expect("dir entry").file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".icc"))
        .collect();
    on_disk.sort();
    let mut embedded: Vec<&str> = FIXTURES.iter().map(|(n, _)| *n).collect();
    embedded.sort();
    assert_eq!(on_disk, embedded);
    for (name, size) in FIXTURES {
        let bytes = std::fs::read(dir.join(name)).expect("fixture file");
        assert_eq!(bytes.len(), *size, "{name} size");
        assert_eq!(fixture(name), bytes.as_slice(), "{name} bytes");
    }
}

#[test]
fn print_supported_intents_matches_default_table() {
    let text = common::registry::print_supported_intents(&Context::new());
    assert_eq!(text, format_supported_intents(DEFAULT_INTENTS));
}
