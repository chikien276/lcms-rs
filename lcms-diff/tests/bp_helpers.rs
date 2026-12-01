//! Differential tests for the bp-helpers unit (lcms_core::samp::helpers) against the static helpers of
//! src/cmssamp.c, exposed through lcms-diff/c/shim_samp.c. All float comparisons are bit-exact.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::profile::Profile;
use lcms_core::samp::helpers::*;
use lcms_core::sig::*;
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyz, DateTime};
use lcms_core::virt::{rgb, simple};
use lcms_diff as _;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn ref_is_ink_colorspace(sig: u32) -> i32;
    fn ref_root_lsq_quadratic(n: i32, x: *mut f64, y: *mut f64) -> f64;
    fn ref_black_as_darker_colorant(h: H, intent: u32, out: *mut f64) -> i32;
    fn ref_black_using_perceptual_black(h: H, out: *mut f64) -> i32;
    fn ref_roundtrip_apply(h: H, intent: u32, i: *const f64, o: *mut f64, n: u32) -> i32;
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn bits(v: [f64; 3]) -> [u64; 3] {
    [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()]
}
fn xyz(v: &CieXyz) -> [f64; 3] {
    [v.X, v.Y, v.Z]
}

#[test]
fn min_max_nan_and_zero_semantics() {
    assert!(cmsmax(-50.0, f64::NAN).is_nan());
    assert!(cmsmin(50.0, cmsmax(-50.0, f64::NAN)).is_nan());
    assert!(cmsmax(0.0, cmsmin(50.0, f64::NAN)).is_nan());
    assert_eq!(cmsmax(0.0, -0.0).to_bits(), (-0.0f64).to_bits());
    assert_eq!(cmsmin(0.0, -0.0).to_bits(), (-0.0f64).to_bits());
    assert_eq!(cmsmax(-0.0, 0.0).to_bits(), 0.0f64.to_bits());
}

#[test]
fn ink_colorspace_matches_c() {
    // Every signature we define, plus a sweep of random words.
    let mut sigs: Vec<u32> = vec![0, 1, 0x58595A20, 0x4C616220, 0x52474220, 0x47524159, 0x434D594B, 0x434D5920];
    for d in 0..16u32 {
        sigs.push(0x4D434800 | (if d < 10 { 0x30 + d } else { 0x41 + d - 10 }));
        sigs.push(0x434C5200 | 0x31 + d);
        sigs.push((0x30 + (d % 10)) << 24 | 0x434C52 + (d << 16));
    }
    for c in 0x31..=0x46u32 {
        sigs.push(c << 24 | 0x434C52);
        sigs.push(0x4D434800 | c);
    }
    let mut r = Rng(42);
    for _ in 0..20000 {
        sigs.push(r.next() as u32);
    }
    let mut ink = 0;
    for s in sigs {
        let rs = is_ink_colorspace(ColorSpaceSig(s));
        let cs = unsafe { ref_is_ink_colorspace(s) } != 0;
        assert_eq!(rs, cs, "sig {s:#x}");
        ink += rs as u32;
    }
    assert!(ink >= 30, "expected the ink signatures to be covered, got {ink}");
}

fn fit_case(x: &[f64], y: &[f64], n: i32, tag: &str) {
    let mut xc = x.to_vec();
    let mut yc = y.to_vec();
    let r = root_of_least_squares_fit_quadratic_curve(n, x, y);
    let c = unsafe { ref_root_lsq_quadratic(n, xc.as_mut_ptr(), yc.as_mut_ptr()) };
    assert_eq!(r.to_bits(), c.to_bits(), "{tag}: n={n} rust={r} c={c}");
}

#[test]
fn quadratic_fit_random_and_edges() {
    let mut r = Rng(0xC0FFEE);
    for n in [0usize, 1, 3, 4, 5, 8, 50, 100, 256] {
        for t in 0..300 {
            let mut x = vec![0.0; 256];
            let mut y = vec![0.0; 256];
            for i in 0..n {
                x[i] = r.unit() * 100.0;
                y[i] = match t % 4 {
                    0 => r.unit(),
                    1 => {
                        // genuinely quadratic data
                        let xv = x[i] / 100.0;
                        let (a, b, c) = (r.unit() * 2.0 - 1.0, r.unit() * 2.0 - 1.0, r.unit() * 0.2);
                        a * xv * xv + b * xv + c
                    }
                    2 => x[i] / 100.0, // exactly linear: a ~ 0 branch
                    _ => (x[i] / 100.0) * (x[i] / 100.0),
                };
            }
            fit_case(&x, &y, n as i32, "random");
        }
    }
}

#[test]
fn quadratic_fit_degenerate() {
    let xs: Vec<f64> = (0..20).map(|i| i as f64 * 5.0).collect();
    // constant x: singular matrix
    fit_case(&[7.0; 20], &xs, 20, "const-x");
    // all zero
    fit_case(&[0.0; 20], &[0.0; 20], 20, "zeros");
    // exactly linear and constant y
    fit_case(&xs, &xs.iter().map(|v| v / 100.0).collect::<Vec<_>>(), 20, "linear");
    fit_case(&xs, &[0.5; 20], 20, "const-y");
    // d <= 0: concave-up curve without root
    let y: Vec<f64> = xs.iter().map(|v| 1.0 + (v / 100.0) * (v / 100.0)).collect();
    fit_case(&xs, &y, 20, "no-root");
    // root inside and clamp both ends
    for (a, b, c) in [(1e-3, -0.5, 0.2), (-1e-3, 0.4, -0.1), (2e-9, 1.0, -30.0), (1.0, 1.0, -1e6), (3e-11, 0.01, 0.5)] {
        let y: Vec<f64> = xs.iter().map(|&v| a * v * v + b * v + c).collect();
        fit_case(&xs, &y, 20, "clamp");
    }
    // NaN / Inf inputs
    let mut xn = xs.clone();
    xn[3] = f64::NAN;
    fit_case(&xn, &xs, 20, "nan-x");
    let mut yi = xs.clone();
    yi[5] = f64::INFINITY;
    fit_case(&xs, &yi, 20, "inf-y");
    // n larger than 4 but exactly 4 and 3 points
    fit_case(&xs, &xs, 4, "n4");
    fit_case(&xs, &xs, 3, "n3");
    fit_case(&xs, &xs, -5, "neg-n");
}

// ---- profile-based tests ----

fn clut_lut(ctx: &Context, n_in: u32, n_out: u32, seed: u64, scale: u64) -> Pipeline {
    let mut r = Rng(seed | 1);
    let mut lut = Pipeline::new(n_in, n_out).unwrap();
    let grid = if n_in >= 4 { 3 } else { 5 };
    let size = (grid as usize).pow(n_in) * n_out as usize;
    let tab: Vec<u16> = (0..size).map(|_| ((r.next() % 65536) * scale / 100) as u16).collect();
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_in).unwrap()).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, grid, n_in, n_out, Some(&tab)).unwrap()).unwrap();
    lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_out).unwrap()).unwrap();
    lut
}

const KINDS: usize = 11;

fn build(kind: usize) -> Vec<u8> {
    let ctx = Context::new();
    let ck = FixedClock(DateTime::default());
    let p = match kind {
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
        6..=9 => {
            // CMYK output profiles. 8: v4. 9: input class (not output).
            let mut p = Profile::placeholder_with_clock(&ctx, &ck);
            p.set_version(if kind == 8 { 4.3 } else { 2.1 });
            p.set_device_class(if kind == 9 { ProfileClassSig::INPUT } else { ProfileClassSig::OUTPUT });
            p.set_color_space(ColorSpaceSig::CMYK);
            p.set_pcs(ColorSpaceSig::LAB);
            let seed = 11 + kind as u64;
            let scale = if kind == 7 { 40 } else { 100 };
            for (i, (a, b)) in [
                (TagSig::A_TO_B0, TagSig::B_TO_A0),
                (TagSig::A_TO_B1, TagSig::B_TO_A1),
                (TagSig::A_TO_B2, TagSig::B_TO_A2),
            ]
            .iter()
            .enumerate()
            {
                p.write_tag(*a, Some(TagValue::Lut(clut_lut(&ctx, 4, 3, seed + i as u64, scale)))).unwrap();
                p.write_tag(*b, Some(TagValue::Lut(clut_lut(&ctx, 3, 4, seed + 7 + i as u64, 100)))).unwrap();
            }
            p
        }
        _ => {
            // RGB profile with only AToB0 (no B2A, perceptual only)
            let mut p = Profile::placeholder_with_clock(&ctx, &ck);
            p.set_version(2.1);
            p.set_device_class(ProfileClassSig::INPUT);
            p.set_color_space(ColorSpaceSig::RGB);
            p.set_pcs(ColorSpaceSig::LAB);
            p.write_tag(TagSig::A_TO_B0, Some(TagValue::Lut(clut_lut(&ctx, 3, 3, 77, 100)))).unwrap();
            p
        }
    };
    p.save_to_vec(&ck).unwrap()
}

fn open_c(b: &[u8]) -> H {
    let h = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), b.as_ptr(), b.len() as u32) };
    assert!(!h.is_null());
    h
}

/// Transform creation forces BPC for v4 profiles with perceptual/saturation intent, which calls
/// cmsDetectBlackPoint (STUB(bp-detect) on the Rust side until that unit lands). Those combinations are
/// skipped in the round-trip tests; they become reachable once bp-detect is ported.
fn needs_bp_detect(p: &Profile, intent: u32) -> bool {
    let _ = (p, intent);
    false // bp-detect has landed
}

const INTENTS: [u32; 6] = [0, 1, 2, 3, 4, 99];

#[test]
fn darker_colorant_matches_c() {
    let ctx = Context::new();
    let mut ok_count = 0;
    for kind in 0..KINDS {
        let img = build(kind);
        let rp = Profile::open_mem(&ctx, &img).unwrap();
        let cp = open_c(&img);
        for intent in INTENTS {
            let (rok, rbp) = black_point_as_darker_colorant(&rp, intent);
            let mut out = [0f64; 3];
            let cok = unsafe { ref_black_as_darker_colorant(cp, intent, out.as_mut_ptr()) } != 0;
            assert_eq!(rok, cok, "kind {kind} intent {intent}");
            assert_eq!(bits(xyz(&rbp)), bits(out), "kind {kind} intent {intent}: {rbp:?} vs {out:?}");
            ok_count += rok as u32;
        }
        unsafe { cmsCloseProfile(cp) };
    }
    assert!(ok_count > 10);
}

#[test]
fn perceptual_black_matches_c() {
    let ctx = Context::new();
    for kind in 0..KINDS {
        let img = build(kind);
        let rp = Profile::open_mem(&ctx, &img).unwrap();
        let cp = open_c(&img);
        if needs_bp_detect(&rp, 0) {
            continue;
        }
        let (rok, rbp) = black_point_using_perceptual_black(&rp);
        let mut out = [0f64; 3];
        let cok = unsafe { ref_black_using_perceptual_black(cp, out.as_mut_ptr()) } != 0;
        assert_eq!(rok, cok, "kind {kind}");
        assert_eq!(bits(xyz(&rbp)), bits(out), "kind {kind}: {rbp:?} vs {out:?}");
        unsafe { cmsCloseProfile(cp) };
    }
}

#[test]
fn roundtrip_xform_matches_c() {
    let ctx = Context::new();
    let mut r = Rng(99);
    for kind in 0..KINDS {
        let img = build(kind);
        let rp = Profile::open_mem(&ctx, &img).unwrap();
        let cp = open_c(&img);
        for intent in INTENTS {
            if needs_bp_detect(&rp, intent) {
                continue;
            }
            let n = 64usize;
            let mut inp = vec![0f64; n * 3];
            for i in 0..n {
                inp[i * 3] = if i == 0 { 0.0 } else { r.unit() * 100.0 };
                inp[i * 3 + 1] = if i == 0 { 0.0 } else { r.unit() * 200.0 - 100.0 };
                inp[i * 3 + 2] = if i == 0 { 0.0 } else { r.unit() * 200.0 - 100.0 };
            }
            let mut co = vec![0f64; n * 3];
            let cok = unsafe { ref_roundtrip_apply(cp, intent, inp.as_ptr(), co.as_mut_ptr(), n as u32) } != 0;
            let rt = create_roundtrip_xform(&rp, intent);
            assert_eq!(rt.is_some(), cok, "kind {kind} intent {intent}");
            if let Some(t) = rt {
                let ib: Vec<u8> = inp.iter().flat_map(|v| v.to_ne_bytes()).collect();
                let mut ob = vec![0u8; n * 24];
                t.apply(&ib, &mut ob, n as u32);
                for (j, ch) in ob.chunks(8).enumerate() {
                    let v = f64::from_ne_bytes(ch.try_into().unwrap());
                    assert_eq!(v.to_bits(), co[j].to_bits(), "kind {kind} intent {intent} sample {j}");
                }
            }
        }
        unsafe { cmsCloseProfile(cp) };
    }
}
