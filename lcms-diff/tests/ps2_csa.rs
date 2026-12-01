//! Differential tests: `lcms_core::ps2::csa` (unit ps2-csa) against `GenerateCSA`, `ExtractGray2Y` and the
//! helpers behind them in `src/cmsps2.c`, reached through `c/shim_ps2.c`. Test profiles are built and
//! serialised by C, then opened by both sides. Bytes and used space are compared at several block sizes.
use lcms_core::context::Context;
use lcms_core::io::{IoHandler, MemIo};
use lcms_core::profile::Profile;
use lcms_core::ps2::csa::{extract_gray2y, generate_csa};
use lcms_core::ps2::emit::PsWriter;
use lcms_diff::set_fixed_time as _link_lcms_diff;
use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard};

extern "C" {
    fn ref_io_mem_open(buf: *mut u8, n: u32) -> *mut c_void;
    fn ref_io_used(io: *mut c_void) -> u32;
    fn ref_io_close(io: *mut c_void);
    fn ref_ps_reset_column();
    fn ref_GenerateCSA(io: *mut c_void, h: *mut c_void, intent: u32, flags: u32) -> u32;
    fn ref_ExtractGray2Y(h: *mut c_void, intent: u32, out: *mut u16) -> i32;
    fn ref_make_profile(
        kind: i32,
        p0: f64,
        p1: f64,
        p2: f64,
        table: *const u16,
        n: u32,
        names: *const u8,
        out: *mut u8,
        cap: u32,
    ) -> u32;
    fn cmsOpenProfileFromMem(p: *const c_void, n: u32) -> *mut c_void;
    fn cmsCloseProfile(h: *mut c_void) -> i32;
}

static C_LOCK: Mutex<()> = Mutex::new(());
const _: fn(i64) = _link_lcms_diff;
fn lock() -> MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn make(kind: i32, p: [f64; 3], table: &[u16], names: &[u8]) -> Option<Vec<u8>> {
    unsafe {
        let n = ref_make_profile(kind, p[0], p[1], p[2], table.as_ptr(), table.len() as u32, names.as_ptr(), std::ptr::null_mut(), 0);
        if n == 0 {
            return None;
        }
        let mut v = vec![0u8; n as usize];
        ref_make_profile(kind, p[0], p[1], p[2], table.as_ptr(), table.len() as u32, names.as_ptr(), v.as_mut_ptr(), n);
        Some(v)
    }
}

fn lcg(s: &mut u64) -> u32 {
    *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*s >> 33) as u32
}

/// Runs C and Rust on `bytes` and requires identical success, used space and output bytes.
fn compare(bytes: &[u8], intent: u32, flags: u32, label: &str) -> usize {
    let _g = lock();
    let ctx = Context::new();
    let rp = Profile::open_mem(&ctx, bytes).expect("rust open");
    let cp = unsafe { cmsOpenProfileFromMem(bytes.as_ptr().cast(), bytes.len() as u32) };
    assert!(!cp.is_null());

    let run_c = |cap: usize| {
        let mut buf = vec![0u8; cap];
        let io = unsafe { ref_io_mem_open(buf.as_mut_ptr(), cap as u32) };
        unsafe { ref_ps_reset_column() };
        let rv = unsafe { ref_GenerateCSA(io, cp, intent, flags) };
        let used = unsafe { ref_io_used(io) };
        unsafe { ref_io_close(io) };
        (buf, used, rv)
    };
    let run_r = |cap: usize| {
        let mut io = MemIo::open_write(cap as u32).unwrap();
        let ok = {
            let mut w = PsWriter::new(&mut io);
            generate_csa(&mut w, &rp, intent, flags).is_ok()
        };
        let used = io.used_space();
        (io.into_data(), used, ok)
    };

    let (cb, cu, crv) = run_c(1 << 22);
    let (rb, ru, rok) = run_r(1 << 22);
    assert_eq!(crv != 0, rok, "{label}: success mismatch (C rv {crv})");
    assert_eq!(cu, ru, "{label}: used space");
    assert_eq!(&cb[..cu as usize], &rb[..ru as usize], "{label}: bytes\nC:\n{}\nR:\n{}",
        String::from_utf8_lossy(&cb[..cu as usize]), String::from_utf8_lossy(&rb[..ru as usize]));
    if rok {
        assert_eq!(crv, cu, "{label}: return value is used space");
        let full = cu as usize;
        for cap in [1usize, 7, 100, full.saturating_sub(1).max(1), full, full + 1] {
            let (cb, cu, crv) = run_c(cap);
            let (rb, ru, rok) = run_r(cap);
            assert_eq!(crv != 0, rok, "{label}: cap {cap} success");
            assert_eq!(cu, ru, "{label}: cap {cap} used");
            assert_eq!(&cb[..cu as usize], &rb[..ru as usize], "{label}: cap {cap} bytes");
        }
    }
    unsafe { cmsCloseProfile(cp) };
    cu as usize
}

const INTENTS: [u32; 4] = [0, 1, 2, 3];
const FLAGS: [u32; 4] = [0, 0x2000, 0x0040, 0x0400]; // none, BPC, NOWHITEONWHITEFIXUP, HIGHRESPRECALC

fn all(bytes: &[u8], label: &str) -> usize {
    let mut max = 0;
    for &i in &INTENTS {
        for &f in &FLAGS {
            max = max.max(compare(bytes, i, f, &format!("{label} intent {i} flags {f:#x}")));
        }
    }
    max
}

fn rnd_table(seed: u64, n: usize) -> Vec<u16> {
    let mut s = seed;
    (0..n).map(|_| lcg(&mut s) as u16).collect()
}

#[test]
fn srgb_matrix_shaper() {
    let p = make(0, [0.0; 3], &[], b"").unwrap();
    assert!(all(&p, "sRGB") > 100);
}

#[test]
fn rgb_matrix_shaper_random_gammas() {
    let mut s = 7u64;
    for k in 0..12 {
        let g = |s: &mut u64| 0.5 + (lcg(s) % 1700) as f64 / 1000.0;
        let (a, b, c) = (g(&mut s), if k % 3 == 0 { 0.0 } else { g(&mut s) }, g(&mut s));
        let b = if b == 0.0 { a } else { b };
        let p = make(3, [a, b, c], &[], b"").unwrap();
        compare(&p, k % 4, 0, &format!("rgb gammas {a} {b} {c}"));
    }
}

#[test]
fn gray_gamma_and_linear() {
    for g in [1.0, 2.2, 1.8, 0.45] {
        let p = make(1, [g, 0.0, 0.0], &[], b"").unwrap();
        all(&p, &format!("gray gamma {g}"));
    }
}

#[test]
fn gray_tabulated_table_path() {
    let mut s = 99u64;
    for n in [2usize, 5, 17, 256, 1024] {
        // monotone but irregular
        let mut v: Vec<u16> = (0..n).map(|_| lcg(&mut s) as u16).collect();
        v.sort_unstable();
        let p = make(2, [0.0; 3], &v, b"").unwrap();
        all(&p, &format!("gray tab {n}"));
    }
    // non-monotone
    let v = rnd_table(5, 64);
    let p = make(2, [0.0; 3], &v, b"").unwrap();
    all(&p, "gray tab random");
}

#[test]
fn lab_xyz_profiles() {
    for k in [4, 5] {
        let p = make(k, [0.0; 3], &[], b"").unwrap();
        all(&p, &format!("kind {k}"));
    }
}

#[test]
fn device_link_and_abstract() {
    let p = make(6, [0.0; 3], &[], b"").unwrap();
    all(&p, "srgb->lab devicelink");
    let p = make(10, [10.0, 1.2, 0.0], &[], b"").unwrap();
    all(&p, "bchs abstract");
}

fn clut_seeds(seeds: std::ops::Range<u64>) {
    for seed in seeds {
        let t = rnd_table(seed, 8 * 3);
        let p = make(8, [0.0; 3], &t, b"").unwrap();
        assert!(all(&p, &format!("rgb clut {seed}")) > 1000);
        let t = rnd_table(seed + 50, 16 * 3);
        let p = make(7, [0.0; 3], &t, b"").unwrap();
        assert!(all(&p, &format!("cmyk clut {seed}")) > 1000);
    }
}

#[test]
fn clut_profiles_rgb_and_cmyk() {
    clut_seeds(1..2);
}

#[test]
#[ignore = "slow (> 30 s in release): more random CLUT profiles"]
fn clut_profiles_more_seeds() {
    clut_seeds(2..6);
}

#[test]
fn named_colors() {
    let names: &[u8] = b"Plain\0With (paren)\0Back\\slash, comma\0\xe9high\x7f\0";
    let p = make(9, [4.0, 0.0, 0.0], &[], names).unwrap();
    all(&p, "named");
    let p = make(9, [0.0, 0.0, 0.0], &[], b"").unwrap();
    all(&p, "named empty");
}

#[test]
fn error_profiles() {
    // 2 channel profile and Lab PCS matrix-shaper-ish profile; whatever C does, Rust must do too.
    if let Some(p) = make(11, [0.0; 3], &[], b"") {
        all(&p, "2-channel");
    }
    if let Some(p) = make(12, [2.2, 2.2, 2.2], &[], b"") {
        all(&p, "rgb lab pcs");
    }
}

#[test]
fn extract_gray2y_matches() {
    let _g = lock();
    let ctx = Context::new();
    let mut s = 3u64;
    let mut profiles = vec![];
    for g in [1.0, 1.8, 2.2, 3.0] {
        profiles.push(make(1, [g, 0.0, 0.0], &[], b"").unwrap());
    }
    let mut v: Vec<u16> = (0..40).map(|_| lcg(&mut s) as u16).collect();
    v.sort_unstable();
    profiles.push(make(2, [0.0; 3], &v, b"").unwrap());
    for (k, bytes) in profiles.iter().enumerate() {
        let rp = Profile::open_mem(&ctx, bytes).unwrap();
        let cp = unsafe { cmsOpenProfileFromMem(bytes.as_ptr().cast(), bytes.len() as u32) };
        for intent in 0..4u32 {
            let mut ct = [0u16; 256];
            assert_eq!(unsafe { ref_ExtractGray2Y(cp, intent, ct.as_mut_ptr()) }, 1);
            let rt = extract_gray2y(&rp, intent).unwrap();
            assert_eq!(rt.table16(), &ct[..], "profile {k} intent {intent}");
        }
        unsafe { cmsCloseProfile(cp) };
    }
}
