//! Differential tests for the virt-transform2devicelink unit: `cmsTransform2DeviceLink` (and its statics
//! FixColorSpaces, CreateNamedColorDevicelink, FindCombination) against the C reference (src/cmsvirt.c).
//!
//! Profiles are built on the Rust side, saved and opened by both libraries. The resulting devicelink
//! profiles are saved and compared byte for byte, with the creation date (header bytes 24..36) zeroed.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::named::NamedColorList;
use lcms_core::profile::Profile;
use lcms_core::sig::*;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::DateTime;
use lcms_core::virt::devicelink::transform_to_device_link_with_clock;
use lcms_core::virt::{rgb, simple};
use lcms_core::xform::Transform;
use lcms_diff::ffi::save_profile_to_vec;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsCreateTransformTHR(ctx: H, i: H, inf: u32, o: H, outf: u32, intent: u32, flags: u32) -> H;
    fn cmsDeleteTransform(t: H);
    fn cmsTransform2DeviceLink(t: H, version: f64, flags: u32) -> H;
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

const KINDS: usize = 9;
fn clut_lut(ctx: &Context, n_in: u32, n_out: u32, seed: u64) -> Pipeline {
    let mut r = Rng(seed | 1);
    let mut lut = Pipeline::new(n_in, n_out).unwrap();
    let grid = if n_in >= 4 { 3 } else { 5 };
    let size = (grid as usize).pow(n_in) * n_out as usize;
    let tab: Vec<u16> = (0..size).map(|_| r.next() as u16).collect();
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_in).unwrap()).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, grid, n_in, n_out, Some(&tab)).unwrap()).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_out).unwrap()).unwrap();
    lut
}

fn build(kind: usize) -> Vec<u8> {
    let ctx = Context::new();
    let ck = FixedClock(DateTime::default());
    let mut p = match kind {
        0 | 1 => {
            let mut p = rgb::create_srgb_profile_with_clock(&ctx, &ck).unwrap();
            if kind == 0 {
                p.set_version(2.1);
            }
            p
        }
        2 => {
            let g = ToneCurve::build_gamma(&ctx, 2.2).unwrap();
            let mut p = simple::create_gray_profile_with_clock(&ctx, &ck, None, Some(&g)).unwrap();
            p.set_version(2.1);
            p
        }
        3 => simple::create_lab2_profile_with_clock(&ctx, &ck, None).unwrap(),
        4 => simple::create_lab4_profile_with_clock(&ctx, &ck, None).unwrap(),
        5 => simple::create_xyz_profile_with_clock(&ctx, &ck).unwrap(),
        6 | 7 => {
            let mut p = Profile::placeholder_with_clock(&ctx, &ck);
            p.set_version(2.1);
            p.set_device_class(ProfileClassSig::OUTPUT);
            p.set_color_space(ColorSpaceSig::CMYK);
            p.set_pcs(ColorSpaceSig::LAB);
            let seed = if kind == 6 { 11 } else { 99 };
            for (i, (a, b)) in [
                (TagSig::A_TO_B0, TagSig::B_TO_A0),
                (TagSig::A_TO_B1, TagSig::B_TO_A1),
                (TagSig::A_TO_B2, TagSig::B_TO_A2),
            ]
            .iter()
            .enumerate()
            {
                p.write_tag(*a, Some(TagValue::Lut(clut_lut(&ctx, 4, 3, seed + i as u64)))).unwrap();
                p.write_tag(*b, Some(TagValue::Lut(clut_lut(&ctx, 3, 4, seed + 7 + i as u64)))).unwrap();
            }
            p
        }
        _ => {
            let g = [
                ToneCurve::build_gamma(&ctx, 1.0).unwrap(),
                ToneCurve::build_gamma(&ctx, 2.0).unwrap(),
                ToneCurve::build_gamma(&ctx, 0.5).unwrap(),
            ];
            let mut p = simple::create_linearization_device_link_with_clock(&ctx, &ck, ColorSpaceSig::RGB, &g).unwrap();
            p.set_version(2.1);
            p
        }
    };
    let _ = &mut p;
    p.save_to_vec(&ck).unwrap()
}



fn open_c(b: &[u8]) -> H {
    let h = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), b.as_ptr(), b.len() as u32) };
    assert!(!h.is_null());
    h
}

fn norm(mut v: Vec<u8>) -> Vec<u8> {
    v[24..36].fill(0);
    v
}

fn named_profile(ctx: &Context) -> Vec<u8> {
    let ck = FixedClock(DateTime::default());
    let mut p = Profile::placeholder_with_clock(ctx, &ck);
    p.set_version(4.3);
    p.set_device_class(ProfileClassSig::NAMED_COLOR);
    p.set_color_space(ColorSpaceSig::RGB);
    p.set_pcs(ColorSpaceSig::LAB);
    let mut l = NamedColorList::alloc(4, 3, b"pre", b"suf").unwrap();
    for i in 0..4u16 {
        l.append(Some(format!("color{i}").as_bytes()), Some(&[i * 1000, 30000 + i, 32768]), Some(&[i * 9000, 65535 - i * 5000, i * 333]));
    }
    p.write_tag(TagSig::NAMED_COLOR2, Some(TagValue::NamedColors(l))).unwrap();
    p.save_to_vec(&ck).unwrap()
}

/// Returns (rust bytes or None, c bytes or None).
fn run(a: &[u8], in_fmt: PixelFormat, b: Option<&[u8]>, out_fmt: PixelFormat, intent: u32, version: f64, flags: u32, tflags: u32) {
    let ctx = Context::new();
    let ck = FixedClock(DateTime::default());
    let ra = Profile::open_mem(&ctx, a).unwrap();
    let rb = b.map(|b| Profile::open_mem(&ctx, b).unwrap());
    let ca = open_c(a);
    let cb = b.map(open_c).unwrap_or(core::ptr::null_mut());
    let tag = format!("in={:#x} out={:#x} intent={intent} ver={version} flags={flags:#x} tflags={tflags:#x}", in_fmt.0, out_fmt.0);
    let mut rt = Transform::new(&ctx, &ra, in_fmt, rb.as_ref(), out_fmt, intent, tflags);
    let ct = unsafe { cmsCreateTransformTHR(core::ptr::null_mut(), ca, in_fmt.0, cb, out_fmt.0, intent, tflags) };
    assert_eq!(rt.is_ok(), !ct.is_null(), "{tag}: transform creation mismatch");
    if let Ok(t) = rt.as_mut() {
        let r = transform_to_device_link_with_clock(t, &ck, version, flags);
        let c = unsafe { cmsTransform2DeviceLink(ct, version, flags) };
        assert_eq!(r.is_ok(), !c.is_null(), "{tag}: devicelink success mismatch ({:?})", r.as_ref().err());
        if let Ok(p) = r {
            let rbytes = norm(p.save_to_vec(&ck).unwrap());
            let cbytes = norm(save_profile_to_vec(c));
            assert_eq!(rbytes.len(), cbytes.len(), "{tag}: profile size");
            assert!(rbytes == cbytes, "{tag}: profile bytes differ");
            unsafe { cmsCloseProfile(c) };
        }
        unsafe { cmsDeleteTransform(ct) };
    }
    unsafe {
        cmsCloseProfile(ca);
        if !cb.is_null() {
            cmsCloseProfile(cb);
        }
    }
}

const VERSIONS: [f64; 5] = [2.1, 3.4, 4.2, 4.3, 4.4];
const FLAGSETS: [u32; 7] = [
    0,
    FLAGS_FORCE_CLUT,
    FLAGS_8BITS_DEVICELINK,
    FLAGS_GUESSDEVICECLASS,
    FLAGS_NOWHITEONWHITEFIXUP,
    FLAGS_GUESSDEVICECLASS | FLAGS_FORCE_CLUT,
    FLAGS_8BITS_DEVICELINK | FLAGS_GUESSDEVICECLASS | FLAGS_NOWHITEONWHITEFIXUP,
];

fn fmt_for(kind: usize) -> PixelFormat {
    match kind {
        0 | 1 | 8 => TYPE_RGB_16,
        2 => TYPE_GRAY_16,
        3 | 4 => TYPE_Lab_16,
        5 => TYPE_XYZ_16,
        _ => TYPE_CMYK_16,
    }
}

#[test]
fn device_link_matches_c() {
    let imgs: Vec<Vec<u8>> = (0..KINDS).map(build).collect();
    let pairs: &[(usize, usize)] = &[
        (0, 1), (1, 1), (1, 4), (0, 3), (1, 5), (4, 1), (3, 4), (3, 3), (4, 4), (2, 2), (2, 1), (1, 2),
        (6, 4), (6, 3), (7, 1), (1, 6), (8, 1), (1, 8), (5, 4), (4, 5), (8, 8),
    ];
    for &(a, b) in pairs {
        for &v in &VERSIONS {
            for &f in &FLAGSETS {
                for intent in [1u32] {
                    run(&imgs[a], fmt_for(a), Some(&imgs[b]), fmt_for(b), intent, v, f, 0);
                }
            }
        }
    }
}

#[test]
fn device_link_transform_flags_match_c() {
    let imgs: Vec<Vec<u8>> = (0..KINDS).map(build).collect();
    for tflags in [FLAGS_NOOPTIMIZE, FLAGS_NOWHITEONWHITEFIXUP, FLAGS_KEEP_SEQUENCE, FLAGS_NOOPTIMIZE | FLAGS_KEEP_SEQUENCE] {
        for &(a, b) in &[(1usize, 4usize), (6, 4), (1, 6), (8, 1)] {
            for v in [2.1, 4.4] {
                for f in [0, FLAGS_FORCE_CLUT] {
                    run(&imgs[a], fmt_for(a), Some(&imgs[b]), fmt_for(b), 1, v, f, tflags);
                }
            }
        }
    }
}

#[test]
fn named_color_device_link_matches_c() {
    let ctx = Context::new();
    let named = named_profile(&ctx);
    let srgb = build(1);
    let lab = build(4);
    for v in [2.1, 4.3] {
        for f in [0, FLAGS_GUESSDEVICECLASS] {
            run(&named, TYPE_NAMED_COLOR_INDEX, Some(&srgb), TYPE_RGB_16, 1, v, f, 0);
            run(&named, TYPE_NAMED_COLOR_INDEX, Some(&lab), TYPE_Lab_16, 3, v, f, 0);
            run(&named, TYPE_NAMED_COLOR_INDEX, None, TYPE_RGB_16, 1, v, f, 0);
        }
    }
}
