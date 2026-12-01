//! Differential tests: `lcms_core::ps2` public entry points (unit ps2-crd-api: `WriteOutputLUT`,
//! `WriteNamedColorCRD`, `GenerateCRD`, `cmsGetPostScript{ColorResource,CRD,CSA}`) against `src/cmsps2.c`
//! through `c/shim_ps2.c`. Profiles are built and serialised by C, then opened by both sides. The CRD header
//! time is fixed on both sides (C `time()` is redirected, TZ is UTC).
use lcms_core::context::Context;
use lcms_core::io::{FixedClock, IoHandler, MemIo, NullIo};
use lcms_core::profile::Profile;
use lcms_core::ps2::{get_postscript_color_resource, get_postscript_crd, get_postscript_csa, PsResourceType};
use lcms_core::types::DateTime;
use lcms_diff::set_fixed_time;
use std::ffi::c_void;
use std::sync::{Mutex, MutexGuard, Once};

extern "C" {
    fn ref_io_mem_open(buf: *mut u8, n: u32) -> *mut c_void;
    fn ref_io_used(io: *mut c_void) -> u32;
    fn ref_io_close(io: *mut c_void);
    fn ref_set_utc();
    fn ref_GetPostScriptCRD(h: *mut c_void, intent: u32, flags: u32, buf: *mut u8, len: u32) -> u32;
    fn ref_GetPostScriptCSA(h: *mut c_void, intent: u32, flags: u32, buf: *mut u8, len: u32) -> u32;
    fn ref_GetPostScriptResource(ty: i32, h: *mut c_void, intent: u32, flags: u32, io: *mut c_void) -> u32;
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
static UTC: Once = Once::new();
const T: i64 = 1_700_000_000;

fn lock() -> MutexGuard<'static, ()> {
    let g = C_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    UTC.call_once(|| unsafe { ref_set_utc() });
    set_fixed_time(T);
    g
}

/// 2023-11-14 22:13:20 UTC, the instant of `T`.
fn clock() -> FixedClock {
    FixedClock(DateTime { year: 2023, month: 11, day: 14, hours: 22, minutes: 13, seconds: 20 })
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

fn rnd_table(seed: u64, n: usize) -> Vec<u16> {
    let mut s = seed;
    (0..n).map(|_| lcg(&mut s) as u16).collect()
}

/// Compares CRD and CSA through the buffer API (full, size-only, truncated) and the io API.
fn compare(bytes: &[u8], intent: u32, flags: u32, label: &str) -> u32 {
    let _g = lock();
    let ctx = Context::new();
    let rp = Profile::open_mem(&ctx, bytes).expect("rust open");
    let cp = unsafe { cmsOpenProfileFromMem(bytes.as_ptr().cast(), bytes.len() as u32) };
    assert!(!cp.is_null());
    let clk = clock();
    let mut full_crd = 0;

    for crd in [true, false] {
        let name = if crd { "CRD" } else { "CSA" };
        let c_call = |buf: *mut u8, len: u32| unsafe {
            if crd { ref_GetPostScriptCRD(cp, intent, flags, buf, len) } else { ref_GetPostScriptCSA(cp, intent, flags, buf, len) }
        };
        let r_call = |buf: Option<&mut [u8]>| {
            if crd { get_postscript_crd(&rp, intent, flags, buf, &clk) } else { get_postscript_csa(&rp, intent, flags, buf) }
        };

        // size query
        let cn = c_call(std::ptr::null_mut(), 0);
        let rn = r_call(None);
        assert_eq!(cn, rn, "{label} {name}: size query");

        let mut caps = vec![1usize, 7, 100];
        if cn > 0 {
            let f = cn as usize;
            caps.extend([f.saturating_sub(1).max(1), f, f + 1, 1 << 22]);
        } else {
            caps.push(1 << 16);
        }
        for cap in caps {
            // Non-zero fill: the tail beyond the written prefix must stay untouched on both sides.
            let mut cb = vec![0xA5u8; cap];
            let mut rb = vec![0xA5u8; cap];
            let cu = c_call(cb.as_mut_ptr(), cap as u32);
            let ru = r_call(Some(&mut rb));
            assert_eq!(cu, ru, "{label} {name} cap {cap}: return");
            assert_eq!(cb, rb, "{label} {name} cap {cap}: bytes\nC:\n{}\nR:\n{}", String::from_utf8_lossy(&cb), String::from_utf8_lossy(&rb));
        }
        if cn > 0 && crd {
            full_crd = cn;
        }
    }

    // io API with the CRD resource type (and CSA)
    for (ty, kind) in [(1, PsResourceType::Crd), (0, PsResourceType::Csa)] {
        let cap = 1 << 22;
        let mut cb = vec![0u8; cap];
        let io = unsafe { ref_io_mem_open(cb.as_mut_ptr(), cap as u32) };
        let cr = unsafe { ref_GetPostScriptResource(ty, cp, intent, flags, io) };
        let cu = unsafe { ref_io_used(io) };
        unsafe { ref_io_close(io) };
        let mut mio = MemIo::open_write(cap as u32).unwrap();
        let rr = get_postscript_color_resource(kind, &rp, intent, flags, &mut mio, &clk);
        assert_eq!(cr, rr, "{label} resource {ty}: return");
        assert_eq!(cu, mio.used_space(), "{label} resource {ty}: used");
        assert_eq!(&cb[..cu as usize], &mio.data()[..cu as usize], "{label} resource {ty}: bytes");
        let mut n = NullIo::new();
        let rn = get_postscript_color_resource(kind, &rp, intent, flags, &mut n, &clk);
        assert_eq!(cr, rn, "{label} resource {ty}: null handler");
    }
    unsafe { cmsCloseProfile(cp) };
    full_crd
}

const INTENTS: [u32; 4] = [0, 1, 2, 3];
const FLAGS: [u32; 6] = [0, 0x2000, 0x0004, 0x0400, 0x0800, 0x0100_0000];

fn all(bytes: &[u8], label: &str) -> u32 {
    let mut max = 0;
    for &i in &INTENTS {
        for &f in &FLAGS {
            max = max.max(compare(bytes, i, f, &format!("{label} intent {i} flags {f:#x}")));
        }
    }
    max
}

#[test]
fn srgb() {
    let p = make(0, [0.0; 3], &[], b"").unwrap();
    assert!(all(&p, "sRGB") > 1000);
}

#[test]
fn matrix_shaper_gammas() {
    let mut s = 7u64;
    for k in 0..6 {
        let g = |s: &mut u64| 0.5 + (lcg(s) % 1700) as f64 / 1000.0;
        let (a, b, c) = (g(&mut s), g(&mut s), g(&mut s));
        let p = make(3, [a, b, c], &[], b"").unwrap();
        compare(&p, k % 4, if k % 2 == 0 { 0 } else { 0x2000 }, &format!("rgb gammas {a} {b} {c}"));
    }
}

#[test]
fn gray_profiles() {
    for g in [1.0, 2.2] {
        let p = make(1, [g, 0.0, 0.0], &[], b"").unwrap();
        all(&p, &format!("gray gamma {g}"));
    }
    let mut v = rnd_table(99, 17);
    v.sort_unstable();
    let p = make(2, [0.0; 3], &v, b"").unwrap();
    all(&p, "gray tab");
}

#[test]
fn lab_xyz_and_links() {
    for k in [4, 5, 6] {
        let p = make(k, [0.0; 3], &[], b"").unwrap();
        all(&p, &format!("kind {k}"));
    }
    let p = make(10, [10.0, 1.2, 0.0], &[], b"").unwrap();
    all(&p, "bchs abstract");
}

#[test]
fn clut_profiles_rgb_and_cmyk() {
    for seed in 1..2u64 {
        let t = rnd_table(seed, 8 * 3);
        let p = make(8, [0.0; 3], &t, b"").unwrap();
        let n = all(&p, &format!("rgb clut {seed}"));
        eprintln!("rgb clut crd {n}");
        let t = rnd_table(seed + 50, 16 * 3);
        let p = make(7, [0.0; 3], &t, b"").unwrap();
        let n = all(&p, &format!("cmyk clut {seed}"));
        eprintln!("cmyk clut crd {n}");
    }
}

/// Lab-to-device (B2A) profiles, so that the CRD path (CLUT sampling, white fixup) is exercised.
#[test]
fn b2a_profiles_crd() {
    for seed in 1..2u64 {
        let t = rnd_table(seed, 8 * 3);
        let p = make(13, [0.0; 3], &t, b"").unwrap();
        let n = all(&p, &format!("rgb b2a {seed}"));
        assert!(n > 1000, "rgb b2a CRD size {n}");
        let t = rnd_table(seed + 9, 8 * 4);
        let p = make(14, [0.0; 3], &t, b"").unwrap();
        let n = all(&p, &format!("cmyk b2a {seed}"));
        assert!(n > 1000, "cmyk b2a CRD size {n}");
    }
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
    if let Some(p) = make(11, [0.0; 3], &[], b"") {
        all(&p, "2-channel");
    }
    if let Some(p) = make(12, [2.2, 2.2, 2.2], &[], b"") {
        all(&p, "rgb lab pcs");
    }
}
