//! Testbed port, 1D interpolation part (unit `test-interp1d`).
//!
//! C: `testbed/testcms2.c` lines 1005-1153 (`BuildTable`, `Check1D`, `Check1DLERP*`, `ExhaustiveCheck1DLERP*`).
//! Bit-exact comparison against the C library lives in `lcms-diff/tests/testbed_interp1d.rs`.
//!
//! The table is built before the params are created: `InterpParams` owns no table (PLAN D5), so the C order
//! (params first, table filled later) has no counterpart. The malloc/free and `printf` progress output are dropped.
mod common;

use common::*;
use lcms_core::intrp::InterpParams;
use lcms_core::math;
use lcms_core::sig::CMS_LERP_FLAGS_16BITS;

/// C: `BuildTable`. `floor((65535.0 * i) / (n - 1) + 0.5)`, multiply before divide, libm floor.
fn build_table(n: i32, tab: &mut [u16], descending: bool) {
    for i in 0..n {
        let v = (65535.0 * i as f64) / (n - 1) as f64;
        let idx = if descending { n - i - 1 } else { i };
        tab[idx as usize] = math::floor(v + 0.5) as u16;
    }
}

/// C: `Check1D`.
fn check_1d(h: &mut Harness, n_nodes: i32, down: bool, max_err: i32) -> TestResult {
    let mut tab = vec![0u16; n_nodes as usize];
    build_table(n_nodes, &mut tab, down);
    let p = InterpParams::new_uniform(&h.ctx, n_nodes as u32, 1, 1, CMS_LERP_FLAGS_16BITS)
        .map_err(|e| format!("cannot create interpolation params: {e:?}"))?;

    for i in 0..=0xffffu32 {
        let input = i as u16;
        let mut out = [0u16; 1];
        p.eval16(&tab, &[input], &mut out);
        let mut o = out[0];
        if down {
            o = 0xffff - o;
        }
        if (o as i32 - input as i32).abs() > max_err {
            return Err(format!("({n_nodes}p): Must be {input:x}, But is {o:x} : "));
        }
    }
    Ok(())
}

macro_rules! lerp_test {
    ($name:ident, $title:expr, $n:expr, $down:expr, $tol:expr) => {
        #[test]
        fn $name() {
            check($title, |h| check_1d(h, $n, $down, $tol));
        }
    };
}

// C: Check1DLERP2 .. Check1DLERP18Down
lerp_test!(check_1d_lerp2, "1D interpolation in 2pt tables", 2, false, 0);
lerp_test!(check_1d_lerp3, "1D interpolation in 3pt tables", 3, false, 1);
lerp_test!(check_1d_lerp4, "1D interpolation in 4pt tables", 4, false, 0);
lerp_test!(check_1d_lerp6, "1D interpolation in 6pt tables", 6, false, 0);
lerp_test!(check_1d_lerp18, "1D interpolation in 18pt tables", 18, false, 0);
lerp_test!(check_1d_lerp2_down, "1D interpolation in descending 2pt tables", 2, true, 0);
lerp_test!(check_1d_lerp3_down, "1D interpolation in descending 3pt tables", 3, true, 1);
lerp_test!(check_1d_lerp6_down, "1D interpolation in descending 6pt tables", 6, true, 0);
lerp_test!(check_1d_lerp18_down, "1D interpolation in descending 18pt tables", 18, true, 0);

/// C: `ExhaustiveCheck1DLERP` (only run with `--exhaustive` in C).
#[test]
#[ignore = "exhaustive: 4087 table sizes x 65536 inputs"]
fn exhaustive_check_1d_lerp() {
    check("1D interpolation in n tables", |h| {
        for j in 10..=4096 {
            check_1d(h, j, false, 1)?;
        }
        Ok(())
    });
}

/// C: `ExhaustiveCheck1DLERPDown`.
#[test]
#[ignore = "exhaustive: 4087 table sizes x 65536 inputs"]
fn exhaustive_check_1d_lerp_down() {
    check("1D interpolation in descending tables", |h| {
        for j in 10..=4096 {
            check_1d(h, j, true, 1)?;
        }
        Ok(())
    });
}

#[test]
fn build_table_shape() {
    let mut t = [0u16; 3];
    build_table(3, &mut t, false);
    assert_eq!(t, [0, 32768, 65535]);
    build_table(3, &mut t, true);
    assert_eq!(t, [65535, 32768, 0]);
}
