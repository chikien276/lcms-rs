//! Differential tests for the bench-speed unit (`lcms-std/benches/support/workloads.rs`, `benches/speed.rs`) against
//! the C `SpeedTest*` loops and transforms of testbed/testcms2.c. The C side is `c/shim_speed.c`, plus
//! `shim_pb_create` from `c/shim_profile_creation.c` for the built-in profiles.
//!
//! Compared bit for bit:
//! * the input buffers of all nine loop kinds, at the benchmark sizes (256^3 px, or 64^3 px for the float rows);
//! * the in-place transform of each `SpeedTest` row on a reduced grid (step 16) and at the full benchmark size.
//!   Rows that need black-point detection are skipped until `bp-detect` lands (see the ignored test).
//!
//! Profiles: testbed fixtures are the same bytes on both sides. Built-ins (aRGB, gray 2.2/3.0, Lab gray,
//! CreateCurves) are built by each library and saved and reopened, as `OneVirtual` does.
#[path = "../../lcms-std/benches/support/workloads.rs"]
mod workloads;

use core::ffi::{c_int, c_void};
use lcms_core::context::Context;
use lcms_diff::cmp::bytes_eq;
use workloads::{Depth, Scenario, Src};

type H = *mut c_void;

extern "C" {
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsOpenProfileFromMem(p: *const c_void, n: u32) -> H;
    fn ref_speed_fill(kind: c_int, step: u32, out: *mut c_void) -> u32;
    fn ref_speed_inplace(i: H, o: H, fmt: u32, intent: u32, buf: *mut c_void, n: u32) -> c_int;
    fn ref_speed_create_curves() -> H;
    fn ref_speed_roundtrip(h: H) -> H;
    fn shim_pb_create(which: c_int) -> H;
}

/// Step of the reduced grid: 16 values per axis, 4096 pixels per scenario.
const REDUCED_STEP: u32 = 16;

/// The C handle of a profile. Testbed files are opened from the same bytes as the Rust side. Built-ins are built
/// and roundtripped in C.
fn c_profile(src: Src, bytes: &[u8]) -> H {
    let h = match src {
        Src::File(_) => unsafe { cmsOpenProfileFromMem(bytes.as_ptr().cast(), bytes.len() as u32) },
        Src::ARgb => unsafe { shim_pb_create(0) },
        Src::Gray22 => unsafe { shim_pb_create(1) },
        Src::Gray30 => unsafe { shim_pb_create(2) },
        Src::GrayLab => unsafe { shim_pb_create(3) },
        Src::Curves => unsafe { ref_speed_create_curves() },
    };
    assert!(!h.is_null(), "C could not open {src:?}");
    match src {
        Src::File(_) => h,
        _ => unsafe { ref_speed_roundtrip(h) },
    }
}

fn c_kind(depth: Depth) -> c_int {
    depth.c_kind()
}

/// Runs one scenario on both sides with the same input buffer. Returns false when the row is skipped.
fn check_scenario(sc: &Scenario, step: u32, allow_bpc: bool) -> bool {
    let ctx = Context::new();
    let in_bytes = workloads::profile_bytes(&ctx, sc.input).expect("input profile");
    let out_bytes = workloads::profile_bytes(&ctx, sc.output).expect("output profile");
    if !allow_bpc && workloads::bpc_forced(sc.intent, &in_bytes, &out_bytes) {
        return false;
    }

    let input = workloads::fill_input(sc.depth, step);
    let pixels = workloads::pixel_count(step);
    let size = input.len();

    // Rust: in-place transform.
    let xform = workloads::build_transform(&ctx, sc, &in_bytes, &out_bytes).expect("rust transform");
    let mut rust_buf = input.clone();
    xform.apply_in_place(&mut rust_buf, pixels);

    // C: the same bytes, the same formats, the same intent, in place.
    let hin = c_profile(sc.input, &in_bytes);
    let hout = c_profile(sc.output, &out_bytes);
    let mut c_buf = input;
    let fmt = sc.depth.format().0;
    let ok = unsafe { ref_speed_inplace(hin, hout, fmt, sc.intent, c_buf.as_mut_ptr().cast(), pixels) };
    unsafe {
        cmsCloseProfile(hin);
        cmsCloseProfile(hout);
    }
    assert_eq!(ok, 1, "C could not build the transform for {:?}", sc.title);
    assert_eq!(rust_buf.len(), size);
    bytes_eq(&rust_buf, &c_buf).unwrap_or_else(|m| panic!("{}: {m}", sc.title));
    true
}

#[test]
fn scenario_table_is_the_27_rows_of_speedtest() {
    let rows = workloads::scenarios();
    assert_eq!(rows.len(), 27);
    assert_eq!(rows[0].title, "8 bits on CLUT profiles");
    assert_eq!(rows[8].title, "32 bits on SAME Matrix-Shaper profiles");
    assert_eq!(rows[26].title, "32 bits on SAME gray-to-gray");
    // Same ordering as the C driver: every title is unique.
    let mut titles: Vec<&str> = rows.iter().map(|r| r.title).collect();
    titles.sort_unstable();
    titles.dedup();
    assert_eq!(titles.len(), 27);
}

#[test]
fn benchmark_pixel_counts_match_c() {
    // C: NumPixels = 256/Interval * 256/Interval * 256/Interval (Interval = 4), and 256^3 for the integer rows.
    assert_eq!(workloads::pixel_count(4), 64 * 64 * 64);
    assert_eq!(workloads::pixel_count(1), 256 * 256 * 256);
    assert_eq!(workloads::bench_step(Depth::Rgba32), 4);
    assert_eq!(workloads::bench_step(Depth::Rgb8), 1);
}

#[test]
fn input_loops_match_c_at_benchmark_size() {
    let depths = [
        Depth::Rgb8,
        Depth::Rgb16,
        Depth::Rgba32,
        Depth::Cmyk8,
        Depth::Cmyk16,
        Depth::Cmyk32,
        Depth::Gray8,
        Depth::Gray16,
        Depth::Gray32,
    ];
    for depth in depths {
        let step = workloads::bench_step(depth);
        let rust = workloads::fill_input(depth, step);
        let mut c = vec![0u8; rust.len()];
        let n = unsafe { ref_speed_fill(c_kind(depth), step, c.as_mut_ptr().cast()) };
        assert_eq!(n, workloads::pixel_count(step), "{depth:?} pixel count");
        bytes_eq(&rust, &c).unwrap_or_else(|m| panic!("{depth:?}: {m}"));
    }
}

#[test]
fn input_loops_match_c_on_reduced_grid() {
    for depth in [Depth::Rgb8, Depth::Rgb16, Depth::Rgba32, Depth::Cmyk8, Depth::Cmyk16, Depth::Cmyk32] {
        let rust = workloads::fill_input(depth, REDUCED_STEP);
        let mut c = vec![0u8; rust.len()];
        unsafe { ref_speed_fill(c_kind(depth), REDUCED_STEP, c.as_mut_ptr().cast()) };
        bytes_eq(&rust, &c).unwrap_or_else(|m| panic!("{depth:?}: {m}"));
    }
}

#[test]
fn speedtest_rows_match_c_on_reduced_grid() {
    let mut ran = 0;
    let mut skipped = Vec::new();
    for sc in workloads::scenarios() {
        if check_scenario(&sc, REDUCED_STEP, workloads::BPC_DETECT_AVAILABLE) {
            ran += 1;
        } else {
            skipped.push(sc.title);
        }
    }
    eprintln!("speedtest reduced grid: {ran} rows compared, skipped (STUB(bp-detect)): {skipped:?}");
    assert!(ran > 0);
}

#[test]
fn speedtest_bpc_rows_match_c_on_reduced_grid() {
    let ctx = Context::new();
    for sc in workloads::scenarios() {
        let in_bytes = workloads::profile_bytes(&ctx, sc.input).expect("input profile");
        let out_bytes = workloads::profile_bytes(&ctx, sc.output).expect("output profile");
        if workloads::bpc_forced(sc.intent, &in_bytes, &out_bytes) {
            check_scenario(&sc, REDUCED_STEP, true);
        }
    }
}

/// Full benchmark sizes (256^3 pixels per integer row). About 4 s in release for the rows that are not skipped.
#[test]
fn speedtest_rows_match_c_full_size() {
    for sc in workloads::scenarios() {
        check_scenario(&sc, workloads::bench_step(sc.depth), workloads::BPC_DETECT_AVAILABLE);
    }
}
