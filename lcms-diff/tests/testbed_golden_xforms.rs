//! Differential tests for the exact-golden transform checks (unit `test-exact-golden-xforms`).
//!
//! The C checks of `testbed/testcms2.c` run unmodified through `c/shim_golden_xforms.c`. The Rust side is
//! `lcms-core/tests/common/golden_xforms.rs`. Each test compares the C verdict with the Rust verdict and then
//! widens the check: both sides transform the same inputs (sweeps over formats and profiles) and the output
//! bytes must match exactly.
#![allow(dead_code)]
use core::ffi::{c_char, c_void, CStr};
use std::path::PathBuf;

#[path = "../../lcms-core/tests/common/mod.rs"]
mod common;

use common::golden_xforms::*;
use common::*;
use lcms_core::format::*;
use lcms_core::profile::Profile;
use lcms_core::sig::*;
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::create_lab4_profile;
use lcms_core::xform::Transform;
use lcms_diff::ffi::save_profile_to_vec;

type H = *mut c_void;

extern "C" {
    fn ge_chdir(dir: *const c_char) -> i32;
    fn ge_matrix_simplify() -> i32;
    fn ge_line_stride() -> i32;
    fn ge_planar_half2int8() -> i32;
    fn ge_planar_lab_double() -> i32;
    fn ge_se() -> i32;
    fn ge_srgb_roundtrips() -> i32;
    fn ge_centering_of_lab() -> i32;
    fn ge_int_to_float() -> i32;
    fn ge_save_linearization() -> i32;
    fn ge_reason() -> *const c_char;
    fn ge_distance(a: *const u16, b: *const u16) -> f64;
    fn ge_above_rgb() -> H;
    fn cmsCreate_sRGBProfile() -> H;
    fn cmsCreateLab4Profile(wp: *const c_void) -> H;
    fn cmsOpenProfileFromMem(p: *const c_void, n: u32) -> H;
    fn cmsCreateTransform(i: H, inf: u32, o: H, outf: u32, intent: u32, flags: u32) -> H;
    fn cmsChangeBuffersFormat(x: H, inf: u32, outf: u32) -> i32;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsDeleteTransform(x: H);
    fn cmsDoTransform(x: H, input: *const c_void, out: *mut c_void, n: u32);
    fn cmsDoTransformLineStride(x: H, i: *const c_void, o: *mut c_void, ppl: u32, lines: u32, bli: u32, blo: u32, bpi: u32, bpo: u32);
}

/// The C checks use relative file names and chdir is process-wide.
static CWD: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn testbed_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../littlecms/testbed")
}

/// Runs a C check inside `dir` and returns (verdict, reason).
fn run_c(f: unsafe extern "C" fn() -> i32, dir: &std::path::Path) -> (bool, String) {
    let _g = CWD.lock().unwrap_or_else(|e| e.into_inner());
    let d = std::ffi::CString::new(dir.to_str().unwrap()).unwrap();
    unsafe {
        assert_eq!(ge_chdir(d.as_ptr()), 0);
        let r = f() != 0;
        (r, CStr::from_ptr(ge_reason()).to_string_lossy().into_owned())
    }
}

fn rust_ok(f: fn(&mut Harness) -> TestResult) -> bool {
    let mut h = Harness::new();
    f(&mut h).is_ok() && h.sink.is_empty()
}

fn verdict(name: &str, c: unsafe extern "C" fn() -> i32, r: fn(&mut Harness) -> TestResult) {
    let dir = if name == "save_linearization" { std::env::temp_dir() } else { testbed_dir() };
    let (cv, reason) = run_c(c, &dir);
    assert!(cv, "{name}: C check failed: {reason}");
    assert!(rust_ok(r), "{name}: Rust check failed");
}

#[test]
fn verdicts_match_c() {
    verdict("matrix_simplify", ge_matrix_simplify, check_matrix_simplify);
    verdict("line_stride", ge_line_stride, check_transform_line_stride);
    verdict("planar_half2int8", ge_planar_half2int8, check_planar_half2int8);
    verdict("planar_lab_double", ge_planar_lab_double, check_planar_lab_double_from16);
    verdict("se", ge_se, check_se);
    verdict("srgb_roundtrips", ge_srgb_roundtrips, check_srgb_roundtrips);
    verdict("centering_of_lab", ge_centering_of_lab, check_centering_of_lab);
    verdict("int_to_float", ge_int_to_float, check_int_to_float_transform);
    verdict("save_linearization", ge_save_linearization, check_save_linearization_devicelink);
}

// ---- paired C / Rust transforms -----------------------------------------------------------------------

#[derive(Clone, Copy)]
enum P {
    Srgb,
    Lab4,
    Above,
    Fix(&'static str),
}

fn rs_prof(h: &Harness, p: P) -> Profile {
    match p {
        P::Srgb => create_srgb_profile(&h.ctx).unwrap(),
        P::Lab4 => create_lab4_profile(&h.ctx, None).unwrap(),
        P::Above => common::profiles::create_above_rgb(&h.ctx).unwrap(),
        P::Fix(n) => Profile::open_mem(&h.ctx, fixture(n)).unwrap(),
    }
}

fn c_prof(p: P) -> H {
    unsafe {
        match p {
            P::Srgb => cmsCreate_sRGBProfile(),
            P::Lab4 => cmsCreateLab4Profile(core::ptr::null()),
            P::Above => ge_above_rgb(),
            P::Fix(n) => {
                let b = fixture(n);
                cmsOpenProfileFromMem(b.as_ptr() as *const c_void, b.len() as u32)
            }
        }
    }
}

struct Pair {
    rs: Transform,
    c: H,
}

impl Drop for Pair {
    fn drop(&mut self) {
        unsafe { cmsDeleteTransform(self.c) }
    }
}

fn pair(h: &Harness, a: P, inf: PixelFormat, b: P, outf: PixelFormat, intent: u32, flags: u32) -> Pair {
    let (ra, rb) = (rs_prof(h, a), rs_prof(h, b));
    let rs = Transform::new(&h.ctx, &ra, inf, Some(&rb), outf, intent, flags).unwrap();
    let (ca, cb) = (c_prof(a), c_prof(b));
    let c = unsafe { cmsCreateTransform(ca, inf.0, cb, outf.0, intent, flags) };
    assert!(!c.is_null());
    unsafe {
        cmsCloseProfile(ca);
        cmsCloseProfile(cb);
    }
    Pair { rs, c }
}

fn psize(f: PixelFormat) -> usize {
    ((f.channels() + f.extra()) * f.bytes_per_sample()) as usize
}

impl Pair {
    /// Transforms `n` contiguous pixels with both sides and asserts identical output bytes.
    fn same(&self, what: &str, input: &[u8], n: usize, out_px: usize) {
        let mut o1 = vec![0u8; n * out_px];
        let mut o2 = vec![0u8; n * out_px];
        self.rs.apply(input, &mut o1, n as u32);
        unsafe { cmsDoTransform(self.c, input.as_ptr() as *const c_void, o2.as_mut_ptr() as *mut c_void, n as u32) };
        if let Some(i) = (0..o1.len()).position(|i| o1[i] != o2[i]) {
            let px = i / out_px;
            panic!(
                "{what}: pixel {px} in {:?}: Rust {:?} vs C {:?}",
                &input[px * (input.len() / n)..(px + 1) * (input.len() / n)],
                &o1[px * out_px..(px + 1) * out_px],
                &o2[px * out_px..(px + 1) * out_px]
            );
        }
    }
}

fn rgb8_grid(step: usize, extra: Option<u8>) -> Vec<u8> {
    let mut v = Vec::new();
    let mut vals: Vec<usize> = (0..256).step_by(step).collect();
    if !vals.contains(&255) {
        vals.push(255);
    }
    for &r in &vals {
        for &g in &vals {
            for &b in &vals {
                v.extend_from_slice(&[r as u8, g as u8, b as u8]);
                if let Some(a) = extra {
                    v.push(a);
                }
            }
        }
    }
    v
}

fn rgb16_grid(step: usize) -> Vec<u8> {
    let mut vals: Vec<u16> = (0..=65535u32).step_by(step).map(|x| x as u16).collect();
    vals.push(65535);
    let mut v = Vec::new();
    for &r in &vals {
        for &g in &vals {
            for &b in &vals {
                for x in [r, g, b] {
                    v.extend_from_slice(&x.to_ne_bytes());
                }
            }
        }
    }
    v
}

#[test]
fn matrix_simplify_sweeps_match_c() {
    let h = Harness::new();
    // The golden point, then the grid, for RGB8 and RGB16 outputs and Lab16.
    let p = pair(&h, P::Srgb, TYPE_RGB_8, P::Fix("ibm-t61.icc"), TYPE_RGB_8, INTENT_PERCEPTUAL, 0);
    p.same("golden", &[127, 32, 64], 1, 3);
    let g = rgb8_grid(5, None);
    p.same("rgb8->rgb8 perceptual", &g, g.len() / 3, 3);
    for intent in [INTENT_RELATIVE_COLORIMETRIC, INTENT_ABSOLUTE_COLORIMETRIC, INTENT_SATURATION] {
        let p = pair(&h, P::Srgb, TYPE_RGB_8, P::Fix("ibm-t61.icc"), TYPE_RGB_8, intent, 0);
        p.same("rgb8->rgb8 intents", &g, g.len() / 3, 3);
    }
    let p = pair(&h, P::Srgb, TYPE_RGB_16, P::Fix("ibm-t61.icc"), TYPE_RGB_16, INTENT_PERCEPTUAL, 0);
    let g16 = rgb16_grid(2731);
    p.same("rgb16->rgb16", &g16, g16.len() / 6, 6);
    let p = pair(&h, P::Srgb, TYPE_RGB_16, P::Lab4, TYPE_Lab_16, INTENT_PERCEPTUAL, 0);
    p.same("rgb16->lab16", &g16, g16.len() / 6, 6);
    let p = pair(&h, P::Fix("ibm-t61.icc"), TYPE_RGB_8, P::Srgb, TYPE_RGB_8, INTENT_PERCEPTUAL, 0);
    p.same("t61 rgb8->srgb8", &g, g.len() / 3, 3);
}

#[test]
fn se_sweeps_match_c() {
    let h = Harness::new();
    let fmts_out = [TYPE_RGBA_16_SE, TYPE_RGBA_16, TYPE_RGBA_8, TYPE_BGRA_8, TYPE_RGB_16_SE, TYPE_BGR_16, TYPE_RGB_8_PLANAR];
    let g = rgb8_grid(17, Some(0xfa));
    for &o in &fmts_out {
        let (inf, flags) = (TYPE_RGBA_8, if o.extra() > 0 { FLAGS_COPY_ALPHA } else { 0 });
        let p = pair(&h, P::Above, inf, P::Srgb, o, INTENT_RELATIVE_COLORIMETRIC, flags);
        p.same("above->srgb", &g, g.len() / 4, psize(o).max(1));
    }
    // Gray ramp, all 256 values, with the golden pixel.
    let mut ramp = Vec::new();
    for i in 0..=255u8 {
        ramp.extend_from_slice(&[i, i, i, i]);
    }
    ramp.extend_from_slice(&[40, 41, 41, 0xfa]);
    let p = pair(&h, P::Above, TYPE_RGBA_8, P::Srgb, TYPE_RGBA_16_SE, INTENT_RELATIVE_COLORIMETRIC, FLAGS_COPY_ALPHA);
    p.same("gray ramp SE", &ramp, ramp.len() / 4, 8);
}

/// Small deterministic generator (xorshift) so the tests need no rand dependency.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn line_stride_random_buffers_match_c() {
    let h = Harness::new();
    let mut rng = Rng(0x9e3779b97f4a7c15);
    // (in fmt, out fmt, in pixel bytes, out pixel bytes)
    let cases = [
        (TYPE_RGB_8, TYPE_RGB_8, 3usize, 3usize),
        (TYPE_RGBA_8, TYPE_RGBA_8, 4, 4),
        (TYPE_RGBA_16, TYPE_RGBA_16, 8, 8),
        (TYPE_RGBA_8, TYPE_RGBA_16, 4, 8),
    ];
    for (inf, outf, ip, op) in cases {
        let p = pair(&h, P::Srgb, inf, P::Fix("ibm-t61.icc"), outf, INTENT_PERCEPTUAL, FLAGS_COPY_ALPHA);
        for _ in 0..40 {
            let ppl = 1 + (rng.next() % 5) as usize;
            let lines = 1 + (rng.next() % 5) as usize;
            let pad_i = (rng.next() % 4) as usize;
            let pad_o = (rng.next() % 4) as usize;
            let (bli, blo) = (ppl * ip + pad_i, ppl * op + pad_o);
            let mut inb = vec![0u8; bli * lines];
            for l in 0..lines {
                for b in 0..ppl * ip {
                    inb[l * bli + b] = rng.next() as u8;
                }
            }
            // 16-bit sources: keep the words in the full range; random bytes are fine.
            let mut o1 = vec![0u8; blo * lines];
            let mut o2 = vec![0u8; blo * lines];
            p.rs.apply_line_stride(&inb, &mut o1, ppl as u32, lines as u32, bli as u32, blo as u32, 0, 0);
            unsafe {
                cmsDoTransformLineStride(
                    p.c,
                    inb.as_ptr() as *const c_void,
                    o2.as_mut_ptr() as *mut c_void,
                    ppl as u32,
                    lines as u32,
                    bli as u32,
                    blo as u32,
                    0,
                    0,
                )
            };
            assert_eq!(o1, o2, "line stride {:?}->{:?} ppl {ppl} lines {lines} pad {pad_i}/{pad_o}", inf, outf);
        }
    }
}

#[test]
fn planar_half_and_lab_match_c() {
    let h = Harness::new();
    let planar_half = planar(TYPE_RGB_HALF_FLT);
    // Half to 8 bits, planar and chunky, on a sweep of half values.
    for (mk_in, in_f, out_f) in [
        (TYPE_RGB_16_PLANAR, planar_half, TYPE_RGB_8_PLANAR),
        (TYPE_RGB_16, TYPE_RGB_HALF_FLT, TYPE_RGB_8),
    ] {
        let mut p = pair(&h, P::Srgb, mk_in, P::Srgb, out_f, INTENT_PERCEPTUAL, 0);
        p.rs.change_buffers_format(in_f, out_f).unwrap();
        assert_ne!(unsafe { cmsChangeBuffersFormat(p.c, in_f.0, out_f.0) }, 0);
        let mut input = Vec::new();
        let n = 4096usize;
        for i in 0..n * 3 {
            let v = lcms_core::half::float_to_half(((i * 7919) % 1200) as f32 / 1000.0 - 0.1);
            input.extend_from_slice(&v.to_ne_bytes());
        }
        p.same("half->8", &input, n, 3);
    }
    // 16-bit to Lab double, chunky and planar.
    let mut input = Vec::new();
    let n = 2048usize;
    let mut rng = Rng(12345);
    for _ in 0..n * 3 {
        input.extend_from_slice(&(rng.next() as u16).to_ne_bytes());
    }
    let mut p = pair(&h, P::Srgb, TYPE_RGB_16, P::Lab4, TYPE_Lab_16, INTENT_PERCEPTUAL, 0);
    p.rs.change_buffers_format(TYPE_RGB_16, TYPE_Lab_DBL).unwrap();
    assert_ne!(unsafe { cmsChangeBuffersFormat(p.c, TYPE_RGB_16.0, TYPE_Lab_DBL.0) }, 0);
    p.same("rgb16->labdbl", &input, n, 24);
    let mut p = pair(&h, P::Srgb, TYPE_RGB_16_PLANAR, P::Lab4, planar(TYPE_Lab_16), INTENT_PERCEPTUAL, 0);
    p.rs.change_buffers_format(TYPE_RGB_16_PLANAR, planar(TYPE_Lab_DBL)).unwrap();
    assert_ne!(unsafe { cmsChangeBuffersFormat(p.c, TYPE_RGB_16_PLANAR.0, planar(TYPE_Lab_DBL).0) }, 0);
    p.same("planar rgb16->planar labdbl", &input, n, 24);
}

#[test]
fn distance_matches_c() {
    let mut rng = Rng(777);
    for _ in 0..10_000 {
        let a = [rng.next() as u16, rng.next() as u16, rng.next() as u16];
        let b = [rng.next() as u16, rng.next() as u16, rng.next() as u16];
        let c = unsafe { ge_distance(a.as_ptr(), b.as_ptr()) };
        assert_eq!(distance(&a, &b).to_bits(), c.to_bits());
    }
}

#[test]
fn srgb_roundtrip_finals_match_c() {
    let h = Harness::new();
    let p = pair(&h, P::Srgb, TYPE_RGB_16, P::Lab4, TYPE_Lab_DBL, INTENT_RELATIVE_COLORIMETRIC, 0);
    let q = pair(&h, P::Lab4, TYPE_Lab_DBL, P::Srgb, TYPE_RGB_16, INTENT_RELATIVE_COLORIMETRIC, 0);
    for iters in [1usize, 50] {
        let (_, finals) = srgb_roundtrips(&h, iters).unwrap();
        let mut idx = 0;
        for r in (0..=255u32).step_by(16) {
            for g in (0..=255u32).step_by(16) {
                for b in (0..=255u32).step_by(16) {
                    let mut rgb = [((r << 8) | r) as u16, ((g << 8) | g) as u16, ((b << 8) | b) as u16];
                    for _ in 0..iters {
                        let mut lab = [0u8; 24];
                        let mut out = [0u16; 3];
                        unsafe {
                            cmsDoTransform(p.c, rgb.as_ptr() as *const c_void, lab.as_mut_ptr() as *mut c_void, 1);
                            cmsDoTransform(q.c, lab.as_ptr() as *const c_void, out.as_mut_ptr() as *mut c_void, 1);
                        }
                        rgb = out;
                    }
                    assert_eq!(finals[idx], rgb, "iters {iters} seed {r},{g},{b}");
                    idx += 1;
                }
            }
        }
    }
    // Lab doubles of one forward step, exact.
    let mut inp = Vec::new();
    for r in (0..=255u32).step_by(16) {
        for g in (0..=255u32).step_by(16) {
            for b in (0..=255u32).step_by(16) {
                for v in [r, g, b] {
                    inp.extend_from_slice(&(((v << 8) | v) as u16).to_ne_bytes());
                }
            }
        }
    }
    p.same("forward Lab doubles", &inp, inp.len() / 6, 24);
}

#[test]
fn centering_of_lab_matches_c() {
    let h = Harness::new();
    let hp = P::Fix("test4.icc");
    let x1 = pair(&h, hp, TYPE_BGR_16, P::Lab4, TYPE_Lab_16, INTENT_RELATIVE_COLORIMETRIC, FLAGS_HIGHRESPRECALC);
    let x2 = pair(&h, P::Lab4, TYPE_Lab_16, hp, TYPE_BGR_16, INTENT_RELATIVE_COLORIMETRIC, FLAGS_HIGHRESPRECALC);
    let white: Vec<u8> = [0xffffu16; 3].iter().flat_map(|x| x.to_ne_bytes()).collect();
    x1.same("white to Lab16", &white, 1, 6);
    let mut lab = [0u8; 6];
    x1.rs.apply(&white, &mut lab, 1);
    x2.same("Lab16 to white", &lab, 1, 6);
    // Sweep: gray axis and a coarse grid through the Lab16 CLUT.
    let g = rgb16_grid(4369);
    x1.same("bgr16->lab16 grid", &g, g.len() / 6, 6);
    x2.same("lab16->bgr16 grid", &g, g.len() / 6, 6);
    let bgr = centering_of_lab(&h).unwrap();
    let mut c_out = [0u8; 6];
    x2.same("centering", &lab, 1, 6);
    unsafe { cmsDoTransform(x2.c, lab.as_ptr() as *const c_void, c_out.as_mut_ptr() as *mut c_void, 1) };
    let c_bgr = [0, 1, 2].map(|k| u16::from_ne_bytes([c_out[k * 2], c_out[k * 2 + 1]]));
    assert_eq!(bgr, c_bgr);
}

#[test]
fn int_to_float_matches_c_bits() {
    let h = Harness::new();
    let p = pair(&h, P::Above, TYPE_RGB_8, P::Srgb, TYPE_RGB_DBL, INTENT_PERCEPTUAL, 0);
    p.same("golden point", &[12, 253, 21], 1, 24);
    let g = rgb8_grid(15, None);
    p.same("grid", &g, g.len() / 3, 24);
    let d = int_to_float(&h).unwrap();
    assert!(d[0] < 0.0 && d[2] < 0.0);
}

#[test]
fn linearization_devicelink_matches_c() {
    let h = Harness::new();
    let rs = linearization_devicelink_bytes(&h).unwrap();
    // C side: build the same profile and save it with the creation date zeroed.
    extern "C" {
        fn cmsBuildTabulatedToneCurveFloat(ctx: H, n: u32, v: *const f32) -> H;
        fn cmsCreateLinearizationDeviceLink(cs: u32, c: *const H) -> H;
        fn cmsFreeToneCurve(c: H);
    }
    let (cbytes, cx) = unsafe {
        let t = [0.0f32, 0.5, 1.0];
        let tone = cmsBuildTabulatedToneCurveFloat(core::ptr::null_mut(), 3, t.as_ptr());
        let cs = [tone, tone, tone];
        let dl = cmsCreateLinearizationDeviceLink(ColorSpaceSig::RGB.0, cs.as_ptr());
        cmsFreeToneCurve(tone);
        let bytes = save_profile_to_vec(dl);
        let c_x = cmsCreateTransform(dl, TYPE_RGB_8.0, core::ptr::null_mut(), TYPE_RGB_8.0, INTENT_PERCEPTUAL, 0);
        cmsCloseProfile(dl);
        (bytes, c_x)
    };
    let norm = |mut v: Vec<u8>| {
        v[24..36].fill(0);
        v
    };
    assert_eq!(norm(rs.clone()), norm(cbytes), "saved devicelink bytes");
    // Gray ramp through both transforms, plus every 8-bit RGB combination on a coarse grid.
    let dl = Profile::open_mem(&h.ctx, &rs).unwrap();
    let rx = Transform::new(&h.ctx, &dl, TYPE_RGB_8, None, TYPE_RGB_8, INTENT_PERCEPTUAL, 0).unwrap();
    let mut input = Vec::new();
    for i in 0..=255u8 {
        input.extend_from_slice(&[i, i, i]);
    }
    input.extend(rgb8_grid(9, None));
    let n = input.len() / 3;
    let mut o1 = vec![0u8; n * 3];
    let mut o2 = vec![0u8; n * 3];
    rx.apply(&input, &mut o1, n as u32);
    unsafe {
        cmsDoTransform(cx, input.as_ptr() as *const c_void, o2.as_mut_ptr() as *mut c_void, n as u32);
        cmsDeleteTransform(cx);
    }
    assert_eq!(o1, o2);
    assert_eq!(&o1[..768], &input[..768], "gray ramp is identity");
}
