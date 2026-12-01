//! Differential tests for the simple transform checks of `testbed/testcms2.c` (unit `test-gray-simple-xforms`).
//!
//! The C side is `testbed/testcms2.c` compiled unmodified through `c/shim_gray_simple_xforms.c`, so the real
//! `CheckInputGray`, `CheckOutputGray`, `CheckGamutCheckFloats`, ... run here. The Rust side is
//! `lcms-core/tests/common/gray_simple_xforms.rs`, pulled in with `#[path]`.
//!
//! * `check_verdicts_match_c`: each check gives the same verdict. A C check passes when it returns 1 and its
//!   `Fail()` buffer is empty. The same test also asserts that every check passes on both sides.
//! * The helper tests compare `CheckGray` and `CheckOutGray` verdicts and Fail() texts on a grid.
//! * The sweep tests compare output bytes of every transform the checks build, against C's own `cmsDoTransform`.
//!
//! Global state: C alarm codes and the working directory are process-wide. Every C call takes `C_LOCK` and sets
//! what it needs first.
#![allow(dead_code)]

#[path = "../../lcms-core/tests/common/mod.rs"]
mod common;

use common::gray_simple_xforms::*;
use common::profiles::{create_above_rgb, create_gray22, create_gray_lab, save_bytes};
use common::{Harness, TestResult};
use core::ffi::{c_char, c_void};
use lcms_core::format::*;
use lcms_core::profile::Profile;
use lcms_core::sig::{
    FLAGS_GAMUTCHECK, INTENT_ABSOLUTE_COLORIMETRIC, INTENT_PERCEPTUAL, INTENT_RELATIVE_COLORIMETRIC,
};
use lcms_core::tagtypes::TagValue;
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::{create_lab4_profile, create_null_profile};
use lcms_core::xform::Transform;
use lcms_core::sig::TagSig;
use lcms_core::Context;
use std::ffi::CStr;
use std::sync::Mutex;

// Links the C reference (liblcms2ref). Nothing else in this file uses the lcms-diff crate.
use lcms_diff as _;
use lcms_diff::ffi::save_profile_to_vec;

type H = *mut c_void;

/// Serialises every call into the C reference, which keeps global alarm codes and the working directory.
static C_LOCK: Mutex<()> = Mutex::new(());

fn c_guard() -> std::sync::MutexGuard<'static, ()> {
    C_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

extern "C" {
    fn gsx_check_gray(x: H, g: u8, l: f64) -> i32;
    fn gsx_check_out_gray(x: H, l: f64, g: u8) -> i32;
    fn gsx_check_input_gray() -> i32;
    fn gsx_check_lab_input_gray() -> i32;
    fn gsx_check_output_gray() -> i32;
    fn gsx_check_lab_output_gray() -> i32;
    fn gsx_check_v4gamma() -> i32;
    fn gsx_check_float_null_xform() -> i32;
    fn gsx_check_remove_tag() -> i32;
    fn gsx_check_planar8opt() -> i32;
    fn gsx_check_planar_float2int() -> i32;
    fn gsx_check_proofing_intersection() -> i32;
    fn gsx_check_proofing_xform_float() -> i32;
    fn gsx_check_proofing_xform16() -> i32;
    fn gsx_check_gamut_check() -> i32;
    fn gsx_check_gamut_check_floats() -> i32;
    fn gsx_reason() -> *const c_char;
    fn gsx_gray_xform(kind: i32) -> H;
    fn gsx_gamut_xform(kind: i32) -> H;
    fn gsx_set_default_alarms();
    fn gsx_set_alarms(a: *const u16);
    fn gsx_null_float_run(i: *const f32, o: *mut f32, n: u32);
    fn gsx_planar8_run(i: *const u8, o: *mut u8, n: u32);
    fn gsx_planar_float2int_run(i: *const f32, o: *mut u16, n: u32);
    fn gsx_v4gamma_profile() -> H;
    fn gsx_remove_tag_profile() -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsDeleteTransform(x: H);
    fn cmsDoTransform(x: H, input: *const c_void, out: *mut c_void, n: u32);
}

/// Runs one C check with the default alarm codes. Returns (passed, Fail() text). A C check passes when it
/// returns 1 and left its Fail() buffer empty.
fn c_run(f: unsafe extern "C" fn() -> i32) -> (bool, String) {
    let _g = c_guard();
    unsafe {
        gsx_set_default_alarms();
        let rc = f();
        let reason = CStr::from_ptr(gsx_reason()).to_string_lossy().into_owned();
        (rc == 1 && reason.is_empty(), reason)
    }
}

/// Runs one Rust check. Passes when it returns `Ok` and the library signalled no error.
fn rs_run(f: fn(&mut Harness) -> TestResult) -> (bool, String) {
    let mut h = Harness::new();
    let r = f(&mut h);
    let trapped = h.sink.events();
    match r {
        Ok(()) if trapped.is_empty() => (true, String::new()),
        Ok(()) => (false, format!("library signalled {} error(s)", trapped.len())),
        Err(e) => (false, e),
    }
}

/// Runs one C check that writes a file in the working directory (CheckV4gamma), from a fresh temporary
/// directory. Takes `C_LOCK` itself, so the caller must not hold it.
fn c_run_in_temp_dir(name: &str, f: unsafe extern "C" fn() -> i32) -> (bool, String) {
    let _g = c_guard();
    let dir = std::env::temp_dir().join(format!("lcms-gsx-{}-{}", name, std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let old = std::env::current_dir().unwrap();
    std::env::set_current_dir(&dir).unwrap();
    let r = unsafe {
        gsx_set_default_alarms();
        let rc = f();
        let reason = CStr::from_ptr(gsx_reason()).to_string_lossy().into_owned();
        (rc == 1 && reason.is_empty(), reason)
    };
    std::env::set_current_dir(old).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    r
}

fn norm(mut v: Vec<u8>) -> Vec<u8> {
    v[24..36].fill(0);
    v
}

fn c_profile_bytes(h: H) -> Vec<u8> {
    unsafe {
        let b = norm(save_profile_to_vec(h));
        cmsCloseProfile(h);
        b
    }
}

fn rs_profile_bytes(p: &Profile) -> Vec<u8> {
    norm(save_bytes(p).unwrap())
}

fn c_xform_run(x: H, input: &[u8], out_len: usize, pixels: u32) -> Vec<u8> {
    let mut out = vec![0u8; out_len];
    unsafe { cmsDoTransform(x, input.as_ptr().cast(), out.as_mut_ptr().cast(), pixels) };
    out
}

/// Rust side of `gsx_gray_xform(kind)`.
fn rs_gray_xform(ctx: &Context, kind: i32) -> Transform {
    let gray = if kind == 1 || kind == 3 { create_gray_lab(ctx) } else { create_gray22(ctx) }.unwrap();
    let lab = create_lab4_profile(ctx, None).unwrap();
    if kind < 2 {
        Transform::new(ctx, &gray, TYPE_GRAY_8, Some(&lab), TYPE_Lab_DBL, INTENT_RELATIVE_COLORIMETRIC, 0)
    } else {
        Transform::new(ctx, &lab, TYPE_Lab_DBL, Some(&gray), TYPE_GRAY_8, INTENT_RELATIVE_COLORIMETRIC, 0)
    }
    .unwrap()
}

/// Rust side of `gsx_gamut_xform(kind)`. Alarm codes are set in the same order as the C side.
fn rs_gamut_xform(ctx: &Context, kind: i32) -> Transform {
    let srgb = create_srgb_profile(ctx).unwrap();
    let above = create_above_rgb(ctx).unwrap();
    match kind {
        0 => {
            let lab = create_lab4_profile(ctx, None).unwrap();
            let null = create_null_profile(ctx).unwrap();
            Transform::new_proofing(
                ctx,
                &lab,
                TYPE_Lab_DBL,
                &null,
                TYPE_GRAY_8,
                &srgb,
                INTENT_RELATIVE_COLORIMETRIC,
                INTENT_ABSOLUTE_COLORIMETRIC,
                FLAGS_GAMUTCHECK,
            )
        }
        1 => {
            ctx.set_alarm_codes(&[0xDEAD, 0xBABE, 0xFACE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            Transform::new_proofing(
                ctx,
                &above,
                TYPE_RGB_FLT,
                &above,
                TYPE_RGB_FLT,
                &above,
                INTENT_RELATIVE_COLORIMETRIC,
                INTENT_RELATIVE_COLORIMETRIC,
                FLAGS_GAMUTCHECK,
            )
        }
        _ => {
            ctx.set_alarm_codes(&[0xDEAD, 0xBABE, 0xFACE, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            Transform::new_proofing(
                ctx,
                &above,
                TYPE_RGB_16,
                &above,
                TYPE_RGB_16,
                &srgb,
                INTENT_RELATIVE_COLORIMETRIC,
                INTENT_RELATIVE_COLORIMETRIC,
                FLAGS_GAMUTCHECK,
            )
        }
    }
    .unwrap()
}

fn f32_at(v: &[u8], i: usize) -> f32 {
    f32::from_ne_bytes(v[4 * i..4 * i + 4].try_into().unwrap())
}

#[test]
fn check_verdicts_match_c() {
    type CFn = unsafe extern "C" fn() -> i32;
    type RFn = fn(&mut Harness) -> TestResult;
    let cases: [(&str, CFn, RFn); 14] = [
        ("CheckInputGray", gsx_check_input_gray, check_input_gray),
        ("CheckLabInputGray", gsx_check_lab_input_gray, check_lab_input_gray),
        ("CheckOutputGray", gsx_check_output_gray, check_output_gray),
        ("CheckLabOutputGray", gsx_check_lab_output_gray, check_lab_output_gray),
        ("CheckV4gamma", gsx_check_v4gamma, check_v4gamma),
        ("CheckFloatNULLxform", gsx_check_float_null_xform, check_float_null_xform),
        ("CheckRemoveTag", gsx_check_remove_tag, check_remove_tag),
        ("CheckPlanar8opt", gsx_check_planar8opt, check_planar8opt),
        ("CheckPlanarFloat2int", gsx_check_planar_float2int, check_planar_float2int),
        ("CheckProofingIntersection", gsx_check_proofing_intersection, check_proofing_intersection),
        ("CheckProofingXFORMFloat", gsx_check_proofing_xform_float, check_proofing_xform_float),
        ("CheckProofingXFORM16", gsx_check_proofing_xform16, check_proofing_xform16),
        ("CheckGamutCheck", gsx_check_gamut_check, check_gamut_check),
        ("CheckGamutCheckFloats", gsx_check_gamut_check_floats, check_gamut_check_floats),
    ];
    for (name, c, r) in cases {
        let (c_ok, c_reason) = if name == "CheckV4gamma" { c_run_in_temp_dir("v4", c) } else { c_run(c) };
        let (r_ok, r_reason) = rs_run(r);
        assert!(c_ok, "C {name} does not pass: {c_reason}");
        assert!(r_ok, "Rust {name} does not pass: {r_reason}");
    }
}

#[test]
fn gray_helpers_verdicts_and_texts_match_c() {
    // C: CheckGray on the CheckInputGray transform, and CheckOutGray on the CheckOutputGray transform.
    let _g = c_guard();
    let c_in = unsafe { gsx_gray_xform(0) };
    let c_out = unsafe { gsx_gray_xform(2) };
    drop(_g);
    let ctx = Context::new();
    let r_in = rs_gray_xform(&ctx, 0);
    let r_out = rs_gray_xform(&ctx, 2);

    let grays = [0u8, 1, 50, 100, 125, 128, 200, 254, 255];
    for &g in &grays {
        for i in 0..=200 {
            let l = i as f64 * 0.5;
            let _g = c_guard();
            let (c_rc, c_text) = unsafe {
                gsx_set_default_alarms();
                let rc = gsx_check_gray(c_in, g, l);
                (rc, CStr::from_ptr(gsx_reason()).to_string_lossy().into_owned())
            };
            drop(_g);
            let mut h = Harness::new();
            let r = check_gray(&mut h, &r_in, g, l);
            let r_text = r.clone().err().unwrap_or_default();
            assert_eq!(c_rc == 1, r.is_ok(), "CheckGray g={g} L={l}: C text '{c_text}', Rust text '{r_text}'");
            if c_rc == 0 {
                assert_eq!(c_text, r_text, "CheckGray text g={g} L={l}");
            }
        }
    }

    for i in 0..=200 {
        let l = i as f64 * 0.5;
        for g in (0..=255u8).step_by(5) {
            let _g = c_guard();
            let (c_rc, c_text) = unsafe {
                gsx_set_default_alarms();
                let rc = gsx_check_out_gray(c_out, l, g);
                (rc, CStr::from_ptr(gsx_reason()).to_string_lossy().into_owned())
            };
            drop(_g);
            let mut h = Harness::new();
            let r = check_out_gray(&mut h, &r_out, l, g);
            let r_text = r.clone().err().unwrap_or_default();
            assert_eq!(c_rc == 1, r.is_ok(), "CheckOutGray L={l} g={g}: C '{c_text}', Rust '{r_text}'");
            if c_rc == 0 {
                assert_eq!(c_text, r_text, "CheckOutGray text L={l} g={g}");
            }
        }
    }
}

#[test]
fn gray_transform_outputs_bit_exact_with_c() {
    let _g = c_guard();
    let ctx = Context::new();
    for kind in 0..4 {
        let c = unsafe { gsx_gray_xform(kind) };
        let r = rs_gray_xform(&ctx, kind);
        let out_len = if kind < 2 { 24 } else { 1 };
        let mut inputs: Vec<Vec<u8>> = Vec::new();
        if kind < 2 {
            for g in 0..=255u8 {
                inputs.push(vec![g]);
            }
        } else {
            for i in 0..=1000 {
                let l = i as f64 / 10.0;
                for (a, b) in [(0.0, 0.0), (-100.0, 50.0), (37.5, -12.25), (100.0, 100.0)] {
                    inputs.push(lab_bytes(l, a, b).to_vec());
                }
            }
        }
        for inp in &inputs {
            let want = c_xform_run(c, inp, out_len, 1);
            let mut got = vec![0u8; out_len];
            r.apply(inp, &mut got, 1);
            assert_eq!(got, want, "gray kind {kind} input {inp:02x?}");
        }
        unsafe { cmsDeleteTransform(c) };
    }
}

#[test]
fn gamut_check_transform_outputs_bit_exact_with_c() {
    let ctx = Context::new();
    // kind 0: CheckGamutCheckFloats. Lab grid through the 8-bit gray gamut check, with the alarm set after
    // creation, as the check does.
    {
        let _g = c_guard();
        let c = unsafe { gsx_gamut_xform(0) };
        let r = rs_gamut_xform(&ctx, 0);
        unsafe { gsx_set_alarms(GAMUT_FLOATS_ALARMS.as_ptr()) };
        ctx.set_alarm_codes(&GAMUT_FLOATS_ALARMS);
        let mut n = 0;
        for l in [0.0, 25.0, 50.0, 75.0, 100.0] {
            for a in (-128..=128).step_by(16) {
                for b in (-128..=128).step_by(16) {
                    let inp = lab_bytes(l, a as f64, b as f64);
                    let want = c_xform_run(c, &inp, 1, 1);
                    let mut got = [0u8; 1];
                    r.apply(&inp, &mut got, 1);
                    assert_eq!(got[0], want[0], "gamut floats L={l} a={a} b={b}");
                    n += 1;
                }
            }
        }
        assert!(n > 1000);
        unsafe { cmsDeleteTransform(c) };
    }
    // kind 1 (float) and kind 2 (16 bits): RGB grid through the gamut check against AboveRGB, with the alarms set
    // before creation, as the check does.
    {
        let _g = c_guard();
        let c = unsafe { gsx_gamut_xform(1) };
        let r = rs_gamut_xform(&ctx, 1);
        let vals = [-0.5f32, 0.0, 0.25, 0.5, 0.75, 1.0, 1.5];
        for &x in &vals {
            for &y in &vals {
                for &z in &vals {
                    let mut inp = [0u8; 12];
                    inp[0..4].copy_from_slice(&x.to_ne_bytes());
                    inp[4..8].copy_from_slice(&y.to_ne_bytes());
                    inp[8..12].copy_from_slice(&z.to_ne_bytes());
                    let want = c_xform_run(c, &inp, 12, 1);
                    let mut got = [0u8; 12];
                    r.apply(&inp, &mut got, 1);
                    assert_eq!(got, want.as_slice(), "gamut float input {x} {y} {z}");
                }
            }
        }
        unsafe { cmsDeleteTransform(c) };
    }
    {
        let _g = c_guard();
        let c = unsafe { gsx_gamut_xform(2) };
        let r = rs_gamut_xform(&ctx, 2);
        let vals = [0u16, 0x1000, 0x4000, 0x7fff, 0x8000, 0xc000, 0xffff];
        for &x in &vals {
            for &y in &vals {
                for &z in &vals {
                    let mut inp = [0u8; 6];
                    inp[0..2].copy_from_slice(&x.to_ne_bytes());
                    inp[2..4].copy_from_slice(&y.to_ne_bytes());
                    inp[4..6].copy_from_slice(&z.to_ne_bytes());
                    let want = c_xform_run(c, &inp, 6, 1);
                    let mut got = [0u8; 6];
                    r.apply(&inp, &mut got, 1);
                    assert_eq!(got.as_slice(), want.as_slice(), "gamut 16-bit input {x:#x} {y:#x} {z:#x}");
                }
            }
        }
        unsafe { cmsDeleteTransform(c) };
    }
}

#[test]
fn null_float_transform_bit_exact_with_c() {
    let _g = c_guard();
    let ctx = Context::new();
    let p = Profile::placeholder(&ctx);
    let r = Transform::new(&ctx, &p, TYPE_GRAY_FLT, Some(&p), TYPE_GRAY_FLT, INTENT_PERCEPTUAL, lcms_core::sig::FLAGS_NULLTRANSFORM)
        .unwrap();
    let mut seed: u32 = 0x1234_5678;
    let mut inputs: Vec<f32> = vec![0.0, -0.0, 1.0, 2.0, 9.0, f32::MIN_POSITIVE, 1e-40, 1e30, -1e30, f32::INFINITY, f32::NEG_INFINITY, f32::NAN, 0.1, 0.5];
    for _ in 0..4096 {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        inputs.push(f32::from_bits(seed));
    }
    for chunk in inputs.chunks(16) {
        let n = chunk.len() as u32;
        let mut want = vec![0f32; chunk.len()];
        unsafe { gsx_null_float_run(chunk.as_ptr(), want.as_mut_ptr(), n) };
        let inb: Vec<u8> = chunk.iter().flat_map(|v| v.to_ne_bytes()).collect();
        let mut got = vec![0u8; inb.len()];
        r.apply(&inb, &mut got, n);
        for i in 0..chunk.len() {
            assert_eq!(f32_at(&got, i).to_bits(), want[i].to_bits(), "null float input {:#x}", chunk[i].to_bits());
        }
    }
}

#[test]
fn planar8_transform_bit_exact_with_c() {
    let _g = c_guard();
    let ctx = Context::new();
    let above = create_above_rgb(&ctx).unwrap();
    let srgb = create_srgb_profile(&ctx).unwrap();
    let r = Transform::new(&ctx, &srgb, TYPE_RGB_8_PLANAR, Some(&above), TYPE_RGB_8_PLANAR, INTENT_PERCEPTUAL, 0)
        .unwrap();
    for (n, seed) in [(97u32, 1u32), (256, 7), (33, 99)] {
        let mut s = seed;
        let inp: Vec<u8> = (0..3 * n as usize)
            .map(|_| {
                s = s.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (s >> 16) as u8
            })
            .collect();
        let mut want = vec![0u8; 3 * n as usize];
        unsafe { gsx_planar8_run(inp.as_ptr(), want.as_mut_ptr(), n) };
        let mut got = vec![0u8; 3 * n as usize];
        r.apply(&inp, &mut got, n);
        assert_eq!(got, want, "planar 8-bit, {n} pixels, seed {seed}");
    }
}

#[test]
fn planar_float2int_transform_bit_exact_with_c() {
    let _g = c_guard();
    let ctx = Context::new();
    let srgb = create_srgb_profile(&ctx).unwrap();
    let r = Transform::new(&ctx, &srgb, TYPE_RGB_FLT_PLANAR, Some(&srgb), TYPE_RGB_16_PLANAR, INTENT_PERCEPTUAL, 0)
        .unwrap();
    let mut seed: u32 = 42;
    for n in [4u32, 33, 128] {
        let mut inp: Vec<f32> = PLANAR_FLOAT_INPUT.iter().copied().cycle().take(3 * n as usize).collect();
        if n == 4 {
            inp.copy_from_slice(&PLANAR_FLOAT_INPUT);
        } else {
            for v in inp.iter_mut() {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                // Values in [-0.25, 1.25): includes out-of-range samples, which the 16-bit packer clamps.
                *v = (seed >> 8) as f32 / (1u32 << 24) as f32 * 1.5 - 0.25;
            }
        }
        let mut want = vec![0u16; 3 * n as usize];
        unsafe { gsx_planar_float2int_run(inp.as_ptr(), want.as_mut_ptr(), n) };
        let inb: Vec<u8> = inp.iter().flat_map(|v| v.to_ne_bytes()).collect();
        let mut got_b = vec![0u8; 6 * n as usize];
        r.apply(&inb, &mut got_b, n);
        let got: Vec<u16> = got_b.chunks(2).map(|c| u16::from_ne_bytes([c[0], c[1]])).collect();
        assert_eq!(got, want, "planar float to 16 bits, {n} pixels");
    }
}

#[test]
fn v4_gamma_profile_bytes_match_c() {
    let _g = c_guard();
    let ctx = Context::new();
    let want = unsafe { c_profile_bytes(gsx_v4gamma_profile()) };
    drop(_g);
    let curve = lcms_core::gamma::ToneCurve::build_tabulated16(&ctx, &[0, 0xffff]).unwrap();
    let mut p = Profile::placeholder(&ctx);
    p.set_version(4.3);
    p.write_tag(TagSig::GRAY_TRC, Some(TagValue::Curve(curve))).unwrap();
    assert_eq!(rs_profile_bytes(&p), want);
}

#[test]
fn remove_tag_profile_bytes_match_c() {
    let _g = c_guard();
    let ctx = Context::new();
    let want = unsafe { c_profile_bytes(gsx_remove_tag_profile()) };
    drop(_g);
    let mut p = create_srgb_profile(&ctx).unwrap();
    let fresh = rs_profile_bytes(&p);
    let mut mlu = lcms_core::named::Mlu::alloc(1);
    assert!(mlu.set_ascii(b"en", b"US", b"bar"));
    p.write_tag(TagSig::DEVICE_MFG_DESC, Some(TagValue::Mlu(mlu))).unwrap();
    p.write_tag(TagSig::DEVICE_MFG_DESC, None).unwrap();
    assert_eq!(rs_profile_bytes(&p), want, "bytes after the remove");
    assert_eq!(fresh, want, "a removed tag leaves no trace in the saved profile");
}
