//! Differential tests for the testbed transform sweeps (unit `test-xform-helpers`).
//!
//! The C side is `testbed/testcms2.c` compiled unmodified through `c/shim_xform_helpers.c`, so the real
//! `Check8linearXFORM`, `Compare8bitXFORM`, `Check16linearXFORM`, `Compare16bitXFORM`,
//! `CheckFloatlinearXFORM` and `CompareFloatXFORM` run here. The Rust side is
//! `lcms-core/tests/common/xform_helpers.rs`, pulled in with `#[path]` because the helpers live in the
//! lcms-core test tree. Each case builds the same transform on both sides and compares:
//! * the verdict (pass or fail);
//! * on failure, the exact `Fail()` text (C's `ReasonToFailBuffer`);
//! * for the float sweeps, the largest error `MaxErr` (C global, Rust `Harness::max_err`).
//!
//! Only sweeps whose C reads are fully defined are compared (see [`deterministic`]). The C sweeps read
//! uninitialised stack memory in two cases, and the Rust side zero-fills there, so those cases cannot be
//! compared bit for bit:
//! * input channels past `nChan` in the 16-bit and float sweeps (only `nChan` channels are written);
//! * output bytes the transform does not write (for example an 8-bit output read by a float sweep).
#[path = "../../lcms-core/tests/common/mod.rs"]
#[allow(dead_code)]
mod common;

use common::xform_helpers::*;
use common::{Harness, TestResult};
use core::ffi::{c_char, c_void};
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::sig::{INTENT_ABSOLUTE_COLORIMETRIC, INTENT_RELATIVE_COLORIMETRIC};
use lcms_core::types::MAX_CHANNELS;
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::{create_gray_profile, create_lab4_profile};
use lcms_core::xform::Transform;
use lcms_core::Context;
use std::ffi::CStr;

// Links the C reference (liblcms2ref). Nothing else in this file uses the lcms-diff crate.
use lcms_diff as _;

type H = *mut c_void;

extern "C" {
    fn xh_check8(x: H, n: i32) -> i32;
    fn xh_compare8(a: H, b: H, n: i32) -> i32;
    fn xh_check16(x: H, n: i32) -> i32;
    fn xh_compare16(a: H, b: H, n: i32) -> i32;
    fn xh_checkfloat(x: H, n: i32) -> i32;
    fn xh_comparefloat(a: H, b: H, n: i32) -> i32;
    fn xh_reason() -> *const c_char;
    fn xh_max_err() -> f64;
    fn cmsCreate_sRGBProfile() -> H;
    fn cmsCreateLab4Profile(wp: *const c_void) -> H;
    fn cmsCreateGrayProfile(wp: *const c_void, tc: *const c_void) -> H;
    fn cmsBuildGamma(ctx: H, gamma: f64) -> *mut c_void;
    fn cmsFreeToneCurve(c: *mut c_void);
    fn cmsCreateTransform(i: H, inf: u32, o: H, outf: u32, intent: u32, flags: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsDeleteTransform(x: H);
    fn cmsDoTransform(x: H, input: *const c_void, out: *mut c_void, n: u32);
}

#[derive(Clone, Copy, Debug)]
enum Prof {
    Srgb,
    Lab4,
    Gray22,
}

/// One transform under test: profiles, formats and intent.
#[derive(Clone, Copy, Debug)]
struct Spec {
    name: &'static str,
    src: Prof,
    dst: Prof,
    inf: PixelFormat,
    outf: PixelFormat,
    intent: u32,
}

fn specs() -> Vec<Spec> {
    let s = |name, src, dst, inf, outf, intent| Spec { name, src, dst, inf, outf, intent };
    let rel = INTENT_RELATIVE_COLORIMETRIC;
    vec![
        s("srgb8 rel", Prof::Srgb, Prof::Srgb, TYPE_RGB_8, TYPE_RGB_8, rel),
        s("srgb8 abs", Prof::Srgb, Prof::Srgb, TYPE_RGB_8, TYPE_RGB_8, INTENT_ABSOLUTE_COLORIMETRIC),
        s("srgb16 rel", Prof::Srgb, Prof::Srgb, TYPE_RGB_16, TYPE_RGB_16, rel),
        s("srgbflt rel", Prof::Srgb, Prof::Srgb, TYPE_RGB_FLT, TYPE_RGB_FLT, rel),
        s("bgr8->rgb8 (swapped)", Prof::Srgb, Prof::Srgb, TYPE_BGR_8, TYPE_RGB_8, rel),
        s("srgb8->gray8", Prof::Srgb, Prof::Gray22, TYPE_RGB_8, TYPE_GRAY_8, rel),
        s("srgb16->gray16", Prof::Srgb, Prof::Gray22, TYPE_RGB_16, TYPE_GRAY_16, rel),
        s("srgbflt->grayflt", Prof::Srgb, Prof::Gray22, TYPE_RGB_FLT, TYPE_GRAY_FLT, rel),
        s("lab16 rel", Prof::Lab4, Prof::Lab4, TYPE_Lab_16, TYPE_Lab_16, rel),
        s("srgb8->lab16", Prof::Srgb, Prof::Lab4, TYPE_RGB_8, TYPE_Lab_16, rel),
        s("gray16 rel", Prof::Gray22, Prof::Gray22, TYPE_GRAY_16, TYPE_GRAY_16, rel),
        s("grayflt rel", Prof::Gray22, Prof::Gray22, TYPE_GRAY_FLT, TYPE_GRAY_FLT, rel),
        s("gray16->srgb16", Prof::Gray22, Prof::Srgb, TYPE_GRAY_16, TYPE_RGB_16, rel),
    ]
}

/// Bytes per pixel of a (non-planar) format.
fn pixel_bytes(f: PixelFormat) -> usize {
    (f.channels() * f.bytes_per_sample()) as usize
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sweep {
    Eight,
    Sixteen,
    Float,
}

/// Whether the C sweep for `sweep` with channel count `n` only reads defined memory for a transform with
/// the given pixel sizes.
///
/// The 8-bit sweep sets all 16 input bytes. The 16-bit and float sweeps set `2n` and `4n` input bytes. The
/// transform reads `in_px` bytes, which must be set, and the sweep reads `k` output bytes, which the
/// transform must have written (`k <= out_px`).
fn deterministic(sweep: Sweep, n: usize, in_px: usize, out_px: usize) -> bool {
    if n == 0 || n > MAX_CHANNELS {
        return false;
    }
    let (set_in, k) = match sweep {
        Sweep::Eight => (MAX_CHANNELS, n),
        Sweep::Sixteen => (2 * n, 2 * n),
        Sweep::Float => (4 * n, 4 * n),
    };
    in_px <= set_in && k <= out_px
}

/// Channel counts to sweep. The C functions take `nChan` as an int, so 1 to 4 covers the shapes used here.
const N_RANGE: core::ops::RangeInclusive<usize> = 1..=4;

fn rust_profile(ctx: &Context, p: Prof) -> lcms_core::profile::Profile {
    match p {
        Prof::Srgb => create_srgb_profile(ctx).unwrap(),
        Prof::Lab4 => create_lab4_profile(ctx, None).unwrap(),
        Prof::Gray22 => {
            let g = ToneCurve::build_gamma(ctx, 2.2).unwrap();
            create_gray_profile(ctx, None, Some(&g)).unwrap()
        }
    }
}

fn rust_xform(ctx: &Context, s: &Spec) -> Transform {
    let a = rust_profile(ctx, s.src);
    let b = rust_profile(ctx, s.dst);
    Transform::new(ctx, &a, s.inf, Some(&b), s.outf, s.intent, 0).unwrap()
}

/// C profile for one side of a spec. Gray uses gamma 2.2 for both sides, like the Rust side.
fn c_profile(p: Prof) -> H {
    unsafe {
        match p {
            Prof::Srgb => cmsCreate_sRGBProfile(),
            Prof::Lab4 => cmsCreateLab4Profile(core::ptr::null()),
            Prof::Gray22 => {
                let g = cmsBuildGamma(core::ptr::null_mut(), 2.2);
                let h = cmsCreateGrayProfile(core::ptr::null(), g);
                cmsFreeToneCurve(g);
                h
            }
        }
    }
}

/// C transform for the same spec. Profiles are closed after creation, as the library keeps the pipelines.
fn c_xform(s: &Spec) -> H {
    unsafe {
        let a = c_profile(s.src);
        let b = c_profile(s.dst);
        let x = cmsCreateTransform(a, s.inf.0, b, s.outf.0, s.intent, 0);
        cmsCloseProfile(a);
        cmsCloseProfile(b);
        assert!(!x.is_null(), "C transform creation failed for {}", s.name);
        x
    }
}

fn c_reason() -> String {
    unsafe { CStr::from_ptr(xh_reason()).to_string_lossy().into_owned() }
}

/// Compares one sweep result with the C one: verdict, failure text, and (float only) `MaxErr`.
fn compare_verdict(what: &str, rust: TestResult, c_ok: i32, rust_max: f64, c_max: f64, float: bool) {
    assert_eq!(rust.is_ok(), c_ok != 0, "{what}: verdict differs (rust={rust:?}, c_ok={c_ok})");
    if let Err(r) = &rust {
        assert_eq!(r, &c_reason(), "{what}: failure text differs");
    }
    if float {
        assert_eq!(rust_max.to_bits(), c_max.to_bits(), "{what}: MaxErr differs ({rust_max} vs {c_max})");
    }
}

#[test]
fn single_transform_sweeps_match_c() {
    let ctx = Context::new();
    let mut ran = 0usize;
    for s in specs() {
        let rx = rust_xform(&ctx, &s);
        let cx = c_xform(&s);
        let (in_px, out_px) = (pixel_bytes(s.inf), pixel_bytes(s.outf));
        for n in N_RANGE {
            let tag = format!("{} n={n}", s.name);
            if deterministic(Sweep::Eight, n, in_px, out_px) {
                let r = check_8bit_linear(&rx, n);
                let c = unsafe { xh_check8(cx, n as i32) };
                compare_verdict(&format!("check8 {tag}"), r, c, 0.0, 0.0, false);
                ran += 1;
            }
            if deterministic(Sweep::Sixteen, n, in_px, out_px) {
                let r = check_16bit_linear(&rx, n);
                let c = unsafe { xh_check16(cx, n as i32) };
                compare_verdict(&format!("check16 {tag}"), r, c, 0.0, 0.0, false);
                ran += 1;
            }
            if deterministic(Sweep::Float, n, in_px, out_px) {
                let mut h = Harness::new();
                let r = check_float_linear(&mut h, &rx, n);
                let c = unsafe { xh_checkfloat(cx, n as i32) };
                let c_max = unsafe { xh_max_err() };
                compare_verdict(&format!("checkfloat {tag}"), r, c, h.max_err, c_max, true);
                ran += 1;
            }
        }
        unsafe { cmsDeleteTransform(cx) };
    }
    assert!(ran > 0, "no deterministic sweep was run");
}

#[test]
fn pair_sweeps_match_c() {
    let ctx = Context::new();
    let all = specs();
    let idx = |name: &str| all.iter().position(|s| s.name == name).unwrap();
    // (a, b): both transforms feed the same compare helper.
    let pairs = [
        ("srgb8 rel", "srgb8 abs"),            // near identity
        ("srgb8 rel", "bgr8->rgb8 (swapped)"), // fails
        ("srgb8 rel", "srgb8->gray8"),         // fails
        ("srgb16 rel", "srgbflt rel"),         // same values, different formats
        ("srgb16 rel", "srgb16->gray16"),      // fails
        ("lab16 rel", "srgb8->lab16"),
        ("gray16 rel", "grayflt rel"),
        ("gray16 rel", "gray16->srgb16"),
    ];
    let mut ran = 0usize;
    for (na, nb) in pairs {
        let sa = all[idx(na)];
        let sb = all[idx(nb)];
        let ra = rust_xform(&ctx, &sa);
        let rb = rust_xform(&ctx, &sb);
        let ca = c_xform(&sa);
        let cb = c_xform(&sb);
        let (ia, oa) = (pixel_bytes(sa.inf), pixel_bytes(sa.outf));
        let (ib, ob) = (pixel_bytes(sb.inf), pixel_bytes(sb.outf));
        for n in N_RANGE {
            let tag = format!("{} vs {} n={n}", sa.name, sb.name);
            if deterministic(Sweep::Eight, n, ia, oa) && deterministic(Sweep::Eight, n, ib, ob) {
                let r = compare_8bit(&ra, &rb, n);
                let c = unsafe { xh_compare8(ca, cb, n as i32) };
                compare_verdict(&format!("compare8 {tag}"), r, c, 0.0, 0.0, false);
                ran += 1;
            }
            if deterministic(Sweep::Sixteen, n, ia, oa) && deterministic(Sweep::Sixteen, n, ib, ob) {
                let r = compare_16bit(&ra, &rb, n);
                let c = unsafe { xh_compare16(ca, cb, n as i32) };
                compare_verdict(&format!("compare16 {tag}"), r, c, 0.0, 0.0, false);
                ran += 1;
            }
            if deterministic(Sweep::Float, n, ia, oa) && deterministic(Sweep::Float, n, ib, ob) {
                let mut h = Harness::new();
                let r = compare_float(&mut h, &ra, &rb, n);
                let c = unsafe { xh_comparefloat(ca, cb, n as i32) };
                let c_max = unsafe { xh_max_err() };
                compare_verdict(&format!("comparefloat {tag}"), r, c, h.max_err, c_max, true);
                ran += 1;
            }
        }
        unsafe {
            cmsDeleteTransform(ca);
            cmsDeleteTransform(cb);
        }
    }
    assert!(ran > 0, "no deterministic pair sweep was run");
}

#[test]
fn identity_sweeps_pass_on_both_sides() {
    // The identities the testbed relies on are identities on the C side too, and the Rust helpers agree.
    let ctx = Context::new();
    let all = specs();
    let idx = |name: &str| all.iter().position(|s| s.name == name).unwrap();

    let s8 = all[idx("srgb8 rel")];
    let rx = rust_xform(&ctx, &s8);
    let cx = c_xform(&s8);
    assert!(check_8bit_linear(&rx, 3).is_ok());
    assert_eq!(unsafe { xh_check8(cx, 3) }, 1);
    unsafe { cmsDeleteTransform(cx) };

    let sf = all[idx("srgbflt rel")];
    let rx = rust_xform(&ctx, &sf);
    let cx = c_xform(&sf);
    let mut h = Harness::new();
    assert!(check_float_linear(&mut h, &rx, 3).is_ok());
    assert_eq!(unsafe { xh_checkfloat(cx, 3) }, 1);
    unsafe { cmsDeleteTransform(cx) };
}

/// Bit-exact comparison of the transform output over the whole ramp, for every spec. These are the values
/// the sweeps see, so a difference here explains any sweep difference. Every input channel is filled, so
/// the comparison has no uninitialised bytes.
#[test]
fn ramp_outputs_bit_exact_with_c() {
    let ctx = Context::new();
    for s in specs() {
        let rx = rust_xform(&ctx, &s);
        let cx = c_xform(&s);
        let out_px = pixel_bytes(s.outf);
        let samples = s.inf.bytes_per_sample() as usize;
        let mut mismatches = 0usize;
        let mut first = None;
        for j in 0..0xFFFF_i32 {
            let mut inb = [0u8; 4 * MAX_CHANNELS];
            for c in 0..MAX_CHANNELS {
                let off = c * samples;
                match samples {
                    1 => inb[off] = j as u8,
                    2 => inb[off..off + 2].copy_from_slice(&(j as u16).to_ne_bytes()),
                    4 => inb[off..off + 4].copy_from_slice(&((j as f64 / 65535.0) as f32).to_ne_bytes()),
                    _ => {}
                }
            }
            let mut ro = [0u8; 4 * MAX_CHANNELS];
            rx.apply(&inb, &mut ro, 1);
            let mut co = [0u8; 4 * MAX_CHANNELS];
            unsafe { cmsDoTransform(cx, inb.as_ptr() as *const c_void, co.as_mut_ptr() as *mut c_void, 1) };
            if ro[..out_px] != co[..out_px] {
                mismatches += 1;
                if first.is_none() {
                    first = Some((j, ro[..out_px].to_vec(), co[..out_px].to_vec()));
                }
            }
        }
        unsafe { cmsDeleteTransform(cx) };
        assert_eq!(mismatches, 0, "{}: {mismatches} ramp values differ; first {:?}", s.name, first);
    }
}
