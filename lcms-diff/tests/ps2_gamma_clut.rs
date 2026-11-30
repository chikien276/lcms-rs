//! Differential tests: `lcms_core::ps2::clut` (unit ps2-gamma-clut) against `Emit1Gamma`, `EmitNGamma`,
//! `WriteCLUT` and `EmitCIEBasedDEF` of `src/cmsps2.c`, reached through `c/shim_ps2.c`. Output bytes and
//! used-space counts are compared at several memory block sizes (PLAN 4.7).
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::lut::Stage;
use lcms_core::ps2::clut::*;
use lcms_core::ps2::emit::PsWriter;
use lcms_core::sig::ColorSpaceSig;
use lcms_core::types::CieXyz;
use lcms_diff::set_fixed_time as _link_lcms_diff;
use proptest::prelude::*;
use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard};

extern "C" {
    fn ref_io_mem_open(buf: *mut u8, n: u32) -> *mut c_void;
    fn ref_io_used(io: *mut c_void) -> u32;
    fn ref_io_close(io: *mut c_void);
    fn ref_ps_reset_column();
    fn ref_Emit1Gamma(io: *mut c_void, curve: *mut c_void);
    fn ref_EmitNGamma3(io: *mut c_void, c0: *mut c_void, c1: *mut c_void, c2: *mut c_void);
    fn ref_pipeline_build(
        n_in: u32,
        n_out: u32,
        curves: *mut *mut c_void,
        grid: *const u32,
        table: *const u16,
    ) -> *mut c_void;
    fn ref_pipeline_free(p: *mut c_void);
    fn ref_WriteCLUT(
        io: *mut c_void,
        lut: *mut c_void,
        pre_maj: *const u8,
        post_maj: *const u8,
        pre_min: *const u8,
        post_min: *const u8,
        fix_white: i32,
        space: u32,
    );
    fn ref_EmitCIEBasedDEF(io: *mut c_void, lut: *mut c_void, intent: u32, x: f64, y: f64, z: f64) -> i32;
    fn cmsBuildGamma(ctx: *mut c_void, gamma: f64) -> *mut c_void;
    fn cmsBuildTabulatedToneCurve16(ctx: *mut c_void, n: u32, v: *const u16) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
}

static C_LOCK: Mutex<()> = Mutex::new(());
const _: fn(i64) = _link_lcms_diff;
fn lock() -> MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn c_mem<T>(cap: usize, f: impl FnOnce(*mut c_void) -> T) -> (Vec<u8>, u32, T) {
    let mut buf = vec![0u8; cap];
    let io = unsafe { ref_io_mem_open(buf.as_mut_ptr(), cap as u32) };
    unsafe { ref_ps_reset_column() };
    let res = f(io);
    let used = unsafe { ref_io_used(io) };
    unsafe { ref_io_close(io) };
    (buf, used, res)
}

fn r_mem<T>(cap: usize, f: impl FnOnce(&mut PsWriter<'_>) -> T) -> (Vec<u8>, u32, T) {
    let mut io = MemIo::open_write(cap as u32).unwrap();
    let res = {
        let mut w = PsWriter::new(&mut io);
        f(&mut w)
    };
    let used = io.used_space();
    (io.into_data(), used, res)
}

/// Compares C and Rust output at the full length and at truncating block sizes.
fn check<T: PartialEq + std::fmt::Debug>(
    c: impl Fn(*mut c_void) -> T,
    r: impl Fn(&mut PsWriter<'_>) -> T,
) -> Result<(), TestCaseError> {
    let full = c_mem(1 << 22, |io| c(io)).1 as usize;
    let mut caps = vec![1usize, 7, 100, full.saturating_sub(1).max(1), full, full + 1];
    caps.dedup();
    for cap in caps {
        let (cb, cu, cr) = c_mem(cap, |io| c(io));
        let (rb, ru, rr) = r_mem(cap, |w| r(w));
        prop_assert_eq!(ru, cu, "used space at cap {}", cap);
        prop_assert_eq!(rr, cr);
        prop_assert!(
            rb == cb,
            "mismatch at cap {}\nrust {:?}\nc {:?}",
            cap,
            String::from_utf8_lossy(&rb[..ru as usize]),
            String::from_utf8_lossy(&cb[..cu as usize])
        );
    }
    Ok(())
}

struct CCurve(*mut c_void);
impl Drop for CCurve {
    fn drop(&mut self) {
        unsafe { cmsFreeToneCurve(self.0) }
    }
}
struct CPipe(*mut c_void);
impl Drop for CPipe {
    fn drop(&mut self) {
        unsafe { ref_pipeline_free(self.0) }
    }
}

fn c_gamma(g: f64) -> CCurve {
    CCurve(unsafe { cmsBuildGamma(std::ptr::null_mut(), g) })
}
fn c_tab(v: &[u16]) -> CCurve {
    CCurve(unsafe { cmsBuildTabulatedToneCurve16(std::ptr::null_mut(), v.len() as u32, v.as_ptr()) })
}

#[test]
fn gamma_values_match_c() {
    let _g = lock();
    let ctx = Context::new();
    for g in [1.0f64, 2.2, 1.0 / 2.4, 1.8, 0.5, 3.0, 0.1, 1e-3, 10.0, 2.19999] {
        let cc = c_gamma(g);
        let rc = ToneCurve::build_gamma(&ctx, g).unwrap();
        check(|io| unsafe { ref_Emit1Gamma(io, cc.0) }, |w| emit_1_gamma(w, Some(&rc))).unwrap();
    }
}

#[test]
fn gamma_none_and_linear() {
    let _g = lock();
    let ctx = Context::new();
    let lin: Vec<u16> = (0..256u32).map(|i| (i * 257) as u16).collect();
    let cc = c_tab(&lin);
    let rc = ToneCurve::build_tabulated16(&ctx, &lin).unwrap();
    check(|io| unsafe { ref_Emit1Gamma(io, cc.0) }, |w| emit_1_gamma(w, Some(&rc))).unwrap();
    let (b, u, ()) = r_mem(100, |w| emit_1_gamma(w, None));
    assert_eq!(&b[..u as usize], b"{ 1 } bind ");
}

#[test]
fn gamma_table_path_known() {
    // A non-exponential shape: estimate_gamma fails, so the table is written.
    let _g = lock();
    let ctx = Context::new();
    let v: Vec<u16> = vec![0, 60000, 1000, 65535, 20, 30000, 65535, 0, 7, 8, 9, 10, 11];
    let cc = c_tab(&v);
    let rc = ToneCurve::build_tabulated16(&ctx, &v).unwrap();
    check(|io| unsafe { ref_Emit1Gamma(io, cc.0) }, |w| emit_1_gamma(w, Some(&rc))).unwrap();
    let (b, u, ()) = r_mem(1 << 14, |w| emit_1_gamma(w, Some(&rc)));
    let s = String::from_utf8_lossy(&b[..u as usize]).to_string();
    assert!(s.contains("65535 div"), "{s}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]

    #[test]
    fn gamma_random_tables(v in proptest::collection::vec(any::<u16>(), 2..300)) {
        let _g = lock();
        let ctx = Context::new();
        let cc = c_tab(&v);
        let rc = ToneCurve::build_tabulated16(&ctx, &v).unwrap();
        check(|io| unsafe { ref_Emit1Gamma(io, cc.0) }, |w| emit_1_gamma(w, Some(&rc)))?;
    }

    #[test]
    fn gamma_random_exponentials(g in 0.05f64..8.0, n in 2usize..2000) {
        let _g = lock();
        let ctx = Context::new();
        // Sampled power curve: exercises the estimate_gamma success path on tabulated data.
        let v: Vec<u16> = (0..n).map(|i| {
            let x = i as f64 / (n - 1) as f64;
            (lcms_core::math::pow(x, g) * 65535.0 + 0.5) as u16
        }).collect();
        let cc = c_tab(&v);
        let rc = ToneCurve::build_tabulated16(&ctx, &v).unwrap();
        check(|io| unsafe { ref_Emit1Gamma(io, cc.0) }, |w| emit_1_gamma(w, Some(&rc)))?;
    }

    #[test]
    fn ngamma_three(
        pick in proptest::collection::vec(0usize..4, 3),
    ) {
        let _g = lock();
        let ctx = Context::new();
        let gs = [2.2f64, 2.2, 1.0, 1.8];
        let tab: Vec<u16> = vec![0, 60000, 1000, 65535];
        let mut rc = vec![];
        let mut cc = vec![];
        for &p in &pick {
            if p == 3 {
                rc.push(ToneCurve::build_tabulated16(&ctx, &tab).unwrap());
                cc.push(c_tab(&tab));
            } else {
                rc.push(ToneCurve::build_gamma(&ctx, gs[p]).unwrap());
                cc.push(c_gamma(gs[p]));
            }
        }
        check(|io| unsafe { ref_EmitNGamma3(io, cc[0].0, cc[1].0, cc[2].0) }, |w| emit_n_gamma(w, &rc))?;
    }
}

#[test]
fn gamma_table_equals_basics() {
    assert!(gamma_table_equals(&[1, 2, 3], &[1, 2, 3]));
    assert!(!gamma_table_equals(&[1, 2, 3], &[1, 2]));
    assert!(!gamma_table_equals(&[1, 2, 3], &[1, 2, 4]));
}

// ---- CLUT ----

/// Delimiter sets: (preMaj, postMaj, preMin, postMin) as used by DEF, DEFG and CRD.
const DELIMS: [(&str, &str, &str, &str); 3] =
    [("<", ">\n", "", ""), ("[", "]\n", "<", ">\n"), ("<", ">\n", "", "")];

fn nul(s: &str) -> Vec<u8> {
    let mut v = s.as_bytes().to_vec();
    v.push(0);
    v
}

fn table_for(grid: &[u32], n_out: u32, seed: &[u16]) -> Vec<u16> {
    let n: u32 = grid.iter().product::<u32>() * n_out;
    (0..n as usize).map(|i| seed[i % seed.len()].wrapping_add((i as u16).wrapping_mul(7))).collect()
}

fn run_clut(
    grid: &[u32],
    n_out: u32,
    table: &[u16],
    d: usize,
    fix: bool,
    space: ColorSpaceSig,
) -> Result<(), TestCaseError> {
    let ctx = Context::new();
    let n_in = grid.len() as u32;
    let pipe =
        unsafe { ref_pipeline_build(n_in, n_out, std::ptr::null_mut(), grid.as_ptr(), table.as_ptr()) };
    let pipe = CPipe(pipe);
    let mut dims = [0u32; 15];
    dims[..grid.len()].copy_from_slice(grid);
    let stage =
        Stage::alloc_clut_16bit_granular(&ctx, &dims[..grid.len()], n_in, n_out, Some(table)).unwrap();
    let (a, b, c, e) = DELIMS[d];
    let (na, nb, nc, ne) = (nul(a), nul(b), nul(c), nul(e));
    check(
        |io| unsafe {
            ref_WriteCLUT(io, pipe.0, na.as_ptr(), nb.as_ptr(), nc.as_ptr(), ne.as_ptr(), fix as i32, space.0)
        },
        |w| write_clut(w, &stage, a, b, c, e, fix, space),
    )
}

#[test]
fn write_clut_small_grids() {
    let _g = lock();
    let seed = [0u16, 0xFFFF, 0x8080, 128, 129, 257, 40000];
    for (grid, n_out) in [
        (vec![2u32, 2, 2], 3u32),
        (vec![3, 5, 2], 1),
        (vec![5, 5, 5], 3),
        (vec![2, 2, 2, 2], 3),
        (vec![3, 3, 3, 3], 4),
        (vec![9, 9, 9], 3),
    ] {
        let t = table_for(&grid, n_out, &seed);
        for d in 0..3 {
            run_clut(&grid, n_out, &t, d, false, ColorSpaceSig(0)).unwrap();
        }
    }
}

#[test]
fn write_clut_33_grid_wraps() {
    let _g = lock();
    let grid = vec![33u32, 33, 33];
    let t = table_for(&grid, 3, &[0, 100, 65535, 30000, 257, 12345]);
    run_clut(&grid, 3, &t, 0, false, ColorSpaceSig(0)).unwrap();
}

#[test]
fn write_clut_fix_white_spaces() {
    let _g = lock();
    let seed = [100u16, 200, 300, 400, 65535];
    for space in [
        ColorSpaceSig::RGB,
        ColorSpaceSig::CMYK,
        ColorSpaceSig::GRAY,
        ColorSpaceSig::LAB,
        ColorSpaceSig::CMY,
        ColorSpaceSig::XYZ, // unsupported: sampler returns 0 at the first white node
        ColorSpaceSig(0),
    ] {
        for (grid, n_out) in [(vec![5u32, 5, 5], 3u32), (vec![5, 5, 5], 4), (vec![17, 17, 17], 1)] {
            let t = table_for(&grid, n_out, &seed);
            run_clut(&grid, n_out, &t, 2, true, space).unwrap();
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn write_clut_random(
        n_in in 3usize..=4,
        g in proptest::collection::vec(2u32..7, 4),
        n_out in 1u32..=4,
        seed in proptest::collection::vec(any::<u16>(), 1..64),
        d in 0usize..3,
        fix in any::<bool>(),
        sp in 0usize..5,
    ) {
        let _g = lock();
        let grid: Vec<u32> = g[..n_in].to_vec();
        let t = table_for(&grid, n_out, &seed);
        let spaces = [ColorSpaceSig::RGB, ColorSpaceSig::CMYK, ColorSpaceSig::LAB, ColorSpaceSig::GRAY, ColorSpaceSig::XYZ];
        // The fixup writes end points of the space; keep n_out >= its channel count for C's sake.
        let ep_n = lcms_core::pcs::spaces::end_points_by_space(spaces[sp]).map(|e| e.n_outputs).unwrap_or(0);
        prop_assume!(!fix || n_out >= ep_n);
        run_clut(&grid, n_out, &t, d, fix, spaces[sp])?;
    }
}

// ---- EmitCIEBasedDEF ----

fn run_def(
    n_in: u32,
    n_out: u32,
    with_curves: bool,
    with_clut: bool,
    curve_pick: &[usize],
    intent: u32,
) -> Result<(), TestCaseError> {
    let ctx = Context::new();
    let bp = CieXyz { X: 0.0123, Y: 0.0, Z: 0.9 };
    let gs = [2.2f64, 1.0, 1.8];
    let tab: Vec<u16> = vec![0, 60000, 1000, 65535];
    let mut rcurves = vec![];
    let mut ccurves = vec![];
    for &p in curve_pick.iter().take(n_in as usize) {
        if p == 3 {
            rcurves.push(ToneCurve::build_tabulated16(&ctx, &tab).unwrap());
            ccurves.push(c_tab(&tab));
        } else {
            rcurves.push(ToneCurve::build_gamma(&ctx, gs[p]).unwrap());
            ccurves.push(c_gamma(gs[p]));
        }
    }
    let grid = vec![3u32; n_in as usize];
    let table = table_for(&grid, n_out, &[1, 2, 40000, 65535]);
    let mut cptrs: Vec<*mut c_void> = ccurves.iter().map(|c| c.0).collect();
    let pipe = CPipe(unsafe {
        ref_pipeline_build(
            n_in,
            n_out,
            if with_curves { cptrs.as_mut_ptr() } else { std::ptr::null_mut() },
            if with_clut { grid.as_ptr() } else { std::ptr::null() },
            table.as_ptr(),
        )
    });
    let mut stages = vec![];
    if with_curves {
        stages.push(Stage::alloc_tone_curves(&ctx, n_in, Some(&rcurves)).unwrap());
    }
    if with_clut {
        stages.push(Stage::alloc_clut_16bit_granular(&ctx, &grid, n_in, n_out, Some(&table)).unwrap());
    }
    check(
        |io| unsafe { ref_EmitCIEBasedDEF(io, pipe.0, intent, bp.X, bp.Y, bp.Z) },
        |w| emit_cie_based_def_stages(w, &stages, intent, &bp).is_ok() as i32,
    )
}

#[test]
fn def_variants_match_c() {
    let _g = lock();
    for intent in 0..5u32 {
        run_def(3, 3, true, true, &[0, 0, 0], intent).unwrap();
        run_def(3, 3, true, true, &[0, 1, 2], intent).unwrap();
        run_def(3, 3, true, true, &[3, 3, 0], intent).unwrap();
        run_def(3, 3, false, true, &[], intent).unwrap();
        run_def(3, 3, true, false, &[0, 1, 1], intent).unwrap();
        run_def(4, 3, true, true, &[0, 0, 1, 1], intent).unwrap();
        run_def(4, 3, false, true, &[], intent).unwrap();
        run_def(4, 3, true, false, &[3, 3, 3, 3], intent).unwrap();
    }
}

#[test]
fn def_wrong_channel_count_is_error() {
    let _g = lock();
    let ctx = Context::new();
    let st = Stage::alloc_clut_16bit(&ctx, 2, 2, 3, None).unwrap();
    let bp = CieXyz { X: 0.0, Y: 0.0, Z: 0.0 };
    let (_, used, r) = r_mem(1 << 12, |w| emit_cie_based_def_stages(w, &[st], 0, &bp).is_err());
    assert!(r);
    assert_eq!(used, 0);
    let (_, _, r) = r_mem(1 << 12, |w| emit_cie_based_def_stages(w, &[], 0, &bp).is_err());
    assert!(r);
}
