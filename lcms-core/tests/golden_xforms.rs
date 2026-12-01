//! Exact-golden transform checks (unit `test-exact-golden-xforms`). C: `testbed/testcms2.c`
//! `CheckMatrixSimplify` .. `CheckSaveLinearizationDevicelink`. Differential tests against the C
//! reference are in `lcms-diff/tests/testbed_golden_xforms.rs`.
mod common;

use common::golden_xforms::*;
use common::*;

#[test]
fn matrix_simplify() {
    check("CheckMatrixSimplify", check_matrix_simplify);
}
#[test]
fn transform_line_stride() {
    check("CheckTransformLineStride", check_transform_line_stride);
}
#[test]
fn planar_half2int8() {
    check("CheckPlanarHalf2int8", check_planar_half2int8);
}
#[test]
fn planar_lab_double_from16() {
    check("CheckPlanarLabDoubleFrom16", check_planar_lab_double_from16);
}
#[test]
fn se() {
    check("CheckSE", check_se);
}
#[test]
fn srgb_roundtrips() {
    check("Check_sRGB_Rountrips", check_srgb_roundtrips);
}
#[test]
fn centering_of_lab() {
    check("CheckCenteringOfLab", check_centering_of_lab);
}
#[test]
fn int_to_float_transform() {
    check("CheckIntToFloatTransform", check_int_to_float_transform);
}
#[test]
fn save_linearization_devicelink() {
    check("CheckSaveLinearizationDevicelink", check_save_linearization_devicelink);
}
#[test]
fn distance_is_euclidean() {
    assert_eq!(distance(&[0, 0, 0], &[3, 4, 0]), 5.0);
    assert_eq!(distance(&[0xffff, 0, 0], &[0, 0, 0]), 65535.0);
    assert_eq!(distance(&[1, 2, 3], &[1, 2, 3]), 0.0);
}
