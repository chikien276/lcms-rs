//! Testbed port (unit `test-cmyk-gamut`). C: `testbed/testcms2.c` 6942-7014 and 7393-7526. Helpers live in
//! `common/cmyk_gamut.rs`; bit-exact comparison with C is in `lcms-diff/tests/testbed_cmyk_gamut.rs`.
mod common;

use common::cmyk_gamut::*;
use common::*;

#[test]
fn black_point() {
    check("CheckBlackPoint", check_black_point);
}

#[test]
fn tac() {
    check("CheckTAC", check_tac);
}

#[test]
fn gbd() {
    check("Segment maxima GBD", check_gbd);
}
