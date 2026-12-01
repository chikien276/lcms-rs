//! Testbed port (unit `test-matshaper-srgb`). C: `testbed/testcms2.c` 6397-6609. Helpers live in
//! `common/matshaper_srgb.rs`; bit-exact comparison with C is in `lcms-diff/tests/testbed_matshaper_srgb.rs`.
mod common;

use common::matshaper_srgb::*;
use common::*;

#[test]
fn matrix_shaper_xform_float() {
    check("CheckMatrixShaperXFORMFloat", check_matrix_shaper_xform_float);
}

#[test]
fn matrix_shaper_xform_16() {
    check("CheckMatrixShaperXFORM16", check_matrix_shaper_xform_16);
}

#[test]
fn matrix_shaper_xform_8() {
    check("CheckMatrixShaperXFORM8", check_matrix_shaper_xform_8);
}

#[test]
fn srgb_float_known_values() {
    check("Chack_sRGB_Float", check_srgb_float);
}

#[test]
fn rgb_primaries() {
    check("CheckRGBPrimaries", check_rgb_primaries);
}
