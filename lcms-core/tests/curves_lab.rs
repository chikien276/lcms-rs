//! Testbed curves-only and Lab checks (unit `test-curves-lab`). C: `testbed/testcms2.c` 6076-6395.
//! Differential comparison against C is in `lcms-diff/tests/testbed_curves_lab.rs`.
mod common;

use common::curves_lab::*;
use common::*;

#[test]
fn curves_only_transforms() {
    check("Curves only transforms", check_curves_only_transforms);
}

#[test]
fn float_lab_transforms() {
    check("Lab to Lab trivial transforms", check_float_lab_transforms);
}

#[test]
fn encoded_lab_transforms() {
    check("Encoded Lab transforms", check_encoded_lab_transforms);
}

#[test]
fn stored_identities() {
    check("Stored identities", check_stored_identities);
}
