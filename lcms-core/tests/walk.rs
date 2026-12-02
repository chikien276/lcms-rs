//! Port of `fuzzers/fuzzers.c` as a regression walk (unit `test-profile-walk-fuzz`). Runs the fuzz driver over every
//! embedded profile fixture plus mutated variants, asserting that nothing panics. The seed corpus
//! (`fuzzers/corpus/alltags.icc`) is embedded too.
use lcms_core::walk::*;
use lcms_core::{profile::Profile, Context};

mod common;

const ALLTAGS: &[u8] = include_bytes!("../../littlecms/fuzzers/corpus/alltags.icc");

fn all_inputs() -> Vec<(&'static str, &'static [u8])> {
    let mut v: Vec<(&'static str, &'static [u8])> = common::FIXTURES.iter().map(|(n, _)| (*n, common::fixture(n))).collect();
    v.push(("alltags.icc", ALLTAGS));
    v
}

#[test]
fn walk_fixtures() {
    for (name, data) in all_inputs() {
        let opened = fuzz_profile_all(data);
        match name {
            "bad.icc" | "toosmall.icc" => assert!(!opened, "{name} must not open"),
            "alltags.icc" | "test1.icc" | "test5.icc" => assert!(opened, "{name} must open"),
            _ => {}
        }
    }
}

#[test]
fn walk_alltags_reads_every_tag() {
    let ctx = Context::new();
    let p = Profile::open_mem(&ctx, ALLTAGS).unwrap();
    assert!(p.tag_count() > 10);
    drive_profile(&p);
}

#[test]
fn walk_other_drivers() {
    for (_, data) in all_inputs() {
        fuzz_profile_roundtrip(data);
        fuzz_transform_build(data);
        fuzz_pipeline_eval(data);
        fuzz_tag_types(data);
        fuzz_postscript(data);
    }
}

#[test]
fn walk_text_drivers() {
    let it8 = b"CBTHT\nKEYWORD \"A\"\nNUMBER_OF_FIELDS 2\nBEGIN_DATA_FORMAT\nSAMPLE_ID R\nEND_DATA_FORMAT\nNUMBER_OF_SETS 1\nBEGIN_DATA\n1 2\nEND_DATA\n";
    fuzz_cgats_parse(it8);
    fuzz_it8_roundtrip(it8);
    let cube = b"LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n";
    fuzz_cube_parse(cube);
    fuzz_cgats_parse(b"");
    fuzz_cube_parse(b"\xff\x00LUT");
}

/// Deterministic mutation sweep: flip bytes of a small profile (xorshift, no external RNG) and walk each variant.
#[test]
fn walk_mutations() {
    let base = common::fixture("test5.icc");
    let mut s: u64 = 0x9e3779b97f4a7c15;
    for _ in 0..300 {
        let mut d = base.to_vec();
        for _ in 0..4 {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let i = (s as usize) % d.len();
            d[i] = (s >> 32) as u8;
        }
        fuzz_profile_all(&d);
    }
    for cut in (0..base.len()).step_by(97) {
        fuzz_profile_all(&base[..cut]);
    }
}
