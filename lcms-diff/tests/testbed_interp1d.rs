//! Differential tests for the testbed 1D interpolation checks (unit `test-interp1d`).
//!
//! Replays `Check1D` (ascending and descending tables) on the Rust port and on the C library
//! (`_cmsComputeInterpParamsEx`, as `_cmsComputeInterpParams` is not exported, + `Interpolation.Lerp16`) and compares the full 65536-entry output bit for bit.
use lcms_core::intrp::InterpParams;
use lcms_core::sig::CMS_LERP_FLAGS_16BITS;
use lcms_core::Context;
use std::ffi::c_void;

extern "C" {
    fn _cmsComputeInterpParamsEx(
        ctx: *mut c_void,
        samples: *const u32,
        n_in: u32,
        n_out: u32,
        table: *const c_void,
        flags: u32,
    ) -> *mut c_void;
    fn _cmsFreeInterpParams(p: *mut c_void);
}
type Lerp16 = unsafe extern "C" fn(*const u16, *mut u16, *const c_void);

/// C: `BuildTable`.
fn build_table(n: i32, descending: bool) -> Vec<u16> {
    let mut tab = vec![0u16; n as usize];
    for i in 0..n {
        let v = (65535.0f64 * i as f64) / (n - 1) as f64;
        tab[if descending { n - i - 1 } else { i } as usize] = (v + 0.5).floor() as u16;
    }
    tab
}

fn c_outputs(n: u32, tab: &[u16]) -> Vec<u16> {
    unsafe {
        let p = _cmsComputeInterpParamsEx(
            std::ptr::null_mut(),
            &n,
            1,
            1,
            tab.as_ptr() as *const c_void,
            CMS_LERP_FLAGS_16BITS,
        );
        assert!(!p.is_null());
        // Layout of cmsInterpParams on LP64: Interpolation at offset 208 (see intrp16.rs).
        let f: Option<Lerp16> = *((p as *const u8).add(208) as *const Option<Lerp16>);
        let f = f.unwrap();
        let mut out = Vec::with_capacity(65536);
        for i in 0..=0xffffu32 {
            let inp = i as u16;
            let mut o = 0u16;
            f(&inp, &mut o, p);
            out.push(o);
        }
        _cmsFreeInterpParams(p);
        out
    }
}

fn rust_outputs(ctx: &Context, n: u32, tab: &[u16]) -> Vec<u16> {
    let p = InterpParams::new_uniform(ctx, n, 1, 1, CMS_LERP_FLAGS_16BITS).unwrap();
    (0..=0xffffu32)
        .map(|i| {
            let mut o = [0u16; 1];
            p.eval16(tab, &[i as u16], &mut o);
            o[0]
        })
        .collect()
}

fn compare(ctx: &Context, n: u32, tab: &[u16]) {
    let c = c_outputs(n, tab);
    let r = rust_outputs(ctx, n, tab);
    if let Some(i) = (0..65536).find(|&i| c[i] != r[i]) {
        panic!("n={n} input={i:#x}: C={:#x} Rust={:#x}", c[i], r[i]);
    }
}

#[test]
fn check1d_testbed_sizes_bit_exact() {
    let ctx = Context::new();
    for (n, down) in [
        (2, false),
        (3, false),
        (4, false),
        (6, false),
        (18, false),
        (2, true),
        (3, true),
        (6, true),
        (18, true),
    ] {
        compare(&ctx, n as u32, &build_table(n, down));
    }
}

#[test]
fn check1d_sizes_sweep_bit_exact() {
    let ctx = Context::new();
    for n in (10..=300).chain([511, 512, 513, 1000, 1024, 1025, 4095, 4096]) {
        for down in [false, true] {
            compare(&ctx, n as u32, &build_table(n, down));
        }
    }
}

#[test]
fn check1d_random_tables_bit_exact() {
    let ctx = Context::new();
    let mut s = 0x2545F4914F6CDD1Du64;
    let mut next = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    for _ in 0..300 {
        let n = 2 + (next() % 1024) as u32;
        let tab: Vec<u16> = (0..n).map(|_| next() as u16).collect();
        compare(&ctx, n, &tab);
    }
}

#[test]
#[ignore = "exhaustive: 4095 sizes x 2 directions x 65536 inputs, twice"]
fn check1d_all_sizes_bit_exact() {
    let ctx = Context::new();
    for n in 2..=4096 {
        for down in [false, true] {
            compare(&ctx, n as u32, &build_table(n, down));
        }
    }
}

#[test]
fn link_anchor() {
    // Forces linking of the C reference archive through lcms_diff.
    assert!(lcms_diff::ffi::cmsCreate_sRGBProfile as usize != 0);
}
