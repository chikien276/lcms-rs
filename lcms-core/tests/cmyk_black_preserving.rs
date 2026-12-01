//! Testbed port (unit `test-cmyk-black-preserving`). C: `testbed/testcms2.c` 6611-6855.
mod common;

use common::cmyk_black_preserving::*;
use common::*;

#[test]
fn cmyk_roundtrip() {
    check("CMYK roundtrip", check_cmyk_roundtrip);
}

#[test]
fn cmyk_perceptual() {
    check("CMYK perceptual", check_cmyk_perceptual);
}

#[test]
fn k_only_black_preserving() {
    check("Black ink only preservation", check_k_only_black_preserving);
}

#[test]
fn k_plane_black_preserving() {
    check("Black plane preservation", check_k_plane_black_preserving);
}
