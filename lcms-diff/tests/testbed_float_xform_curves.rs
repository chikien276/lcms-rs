//! Differential tests for the testbed float transform / curve / OkLab / gamma-detection checks
//! (unit `test-float-xform-curves`, C `testbed/testcms2.c` 7607-7961 and 8685-8812). Every scenario of
//! the testbed runs in C and in Rust on the same inputs and the outputs are compared bit for bit, with
//! extra inputs (ramps, randoms) beyond the fixed testbed points. All C calls are the public API.
extern crate lcms_diff;
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::gamma::ToneCurve;
use lcms_core::gmt::detect::detect_rgb_profile_gamma;
use lcms_core::sig::*;
use lcms_core::virt::oklab::create_oklab_profile;
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::virt::simple::{create_lab4_profile, create_xyz_profile};
use lcms_core::xform::Transform;

#[path = "../../lcms-core/tests/common/float_xform.rs"]
mod fx;
use fx::*;

type H = *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
struct CSeg {
    x0: f32,
    x1: f32,
    ty: i32,
    params: [f64; 10],
    n_grid: u32,
    sampled: *mut f32,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct CXyY {
    x: f64,
    y: f64,
    yy: f64,
}
#[repr(C)]
struct CTriple {
    r: CXyY,
    g: CXyY,
    b: CXyY,
}

extern "C" {
    fn cmsCreateProfilePlaceholder(ctx: H) -> H;
    fn cmsSetProfileVersion(h: H, v: f64);
    fn cmsSetDeviceClass(h: H, c: u32);
    fn cmsSetColorSpace(h: H, c: u32);
    fn cmsSetPCS(h: H, c: u32);
    fn cmsSetHeaderRenderingIntent(h: H, i: u32);
    fn cmsWriteTag(h: H, sig: u32, data: *const c_void) -> i32;
    fn cmsD50_XYZ() -> *const c_void;
    fn cmsPipelineAlloc(ctx: H, i: u32, o: u32) -> H;
    fn cmsPipelineInsertStage(p: H, loc: u32, s: H) -> i32;
    fn cmsPipelineFree(p: H);
    fn cmsStageAllocMatrix(ctx: H, rows: u32, cols: u32, m: *const f64, off: *const f64) -> H;
    fn cmsCreate_sRGBProfile() -> H;
    fn cmsCreateXYZProfile() -> H;
    fn cmsCreateLab4Profile(wp: *const c_void) -> H;
    fn cmsCreate_OkLabProfile(ctx: H) -> H;
    fn cmsCreateRGBProfile(wp: *const CXyY, p: *const CTriple, g: *const H) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsCreateTransform(i: H, inf: u32, o: H, outf: u32, intent: u32, flags: u32) -> H;
    fn cmsDoTransform(t: H, i: *const u8, o: *mut u8, n: u32);
    fn cmsDeleteTransform(t: H);
    fn cmsBuildGamma(ctx: H, g: f64) -> H;
    fn cmsBuildParametricToneCurve(ctx: H, ty: i32, p: *const f64) -> H;
    fn cmsBuildSegmentedToneCurve(ctx: H, n: u32, s: *const CSeg) -> H;
    fn cmsBuildTabulatedToneCurveFloat(ctx: H, n: u32, v: *const f32) -> H;
    fn cmsFreeToneCurve(c: H);
    fn cmsEvalToneCurveFloat(c: H, v: f32) -> f32;
    fn cmsDetectRGBProfileGamma(h: H, threshold: f64) -> f64;
}

const NULL: H = core::ptr::null_mut();

fn bytes_f32(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}
fn bytes_f64(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

/// C: `IdentityMatrixProfile` through the public API.
fn c_identity_profile(cs: ColorSpaceSig) -> H {
    unsafe {
        let p = cmsCreateProfilePlaceholder(NULL);
        cmsSetProfileVersion(p, 4.3);
        cmsSetDeviceClass(p, ProfileClassSig::COLOR_SPACE.0);
        cmsSetColorSpace(p, cs.0);
        cmsSetPCS(p, ColorSpaceSig::XYZ.0);
        cmsSetHeaderRenderingIntent(p, INTENT_RELATIVE_COLORIMETRIC);
        assert!(cmsWriteTag(p, TagSig::MEDIA_WHITE_POINT.0, cmsD50_XYZ()) != 0);
        let id = [1.0f64, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
        let zero = [0.0f64; 3];
        for sig in [TagSig::D_TO_B1, TagSig::B_TO_D1] {
            let pl = cmsPipelineAlloc(NULL, 3, 3);
            cmsPipelineInsertStage(pl, 1, cmsStageAllocMatrix(NULL, 3, 3, id.as_ptr(), zero.as_ptr()));
            assert!(cmsWriteTag(p, sig.0, pl) != 0);
            cmsPipelineFree(pl);
        }
        p
    }
}

fn c_run(i: H, fi: PixelFormat, o: H, fo: PixelFormat, intent: u32, flags: u32, input: &[u8], out_len: usize) -> Vec<u8> {
    unsafe {
        let t = cmsCreateTransform(i, fi.0, o, fo.0, intent, flags);
        assert!(!t.is_null(), "C transform creation failed");
        let mut out = vec![0u8; out_len];
        cmsDoTransform(t, input.as_ptr(), out.as_mut_ptr(), 1);
        cmsDeleteTransform(t);
        out
    }
}

fn rs_run(x: &Transform, input: &[u8], out_len: usize) -> Vec<u8> {
    let mut out = vec![0u8; out_len];
    x.apply(input, &mut out, 1);
    out
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

/// Inputs: the testbed point plus ramps and randoms, 4 floats each (alpha last).
fn float_inputs() -> Vec<[f32; 4]> {
    let mut v = vec![[1.0, 1.0, 1.0, 0.5], [0.0, 0.0, 0.0, 0.0], [0.25, 0.5, 0.75, 1.0], [-0.1, 1.2, 0.5, 0.3]];
    for i in 0..=100 {
        let g = i as f32 / 100.0;
        v.push([g, g, g, 0.0]);
    }
    let mut r = Rng(0x9E3779B97F4A7C15);
    for _ in 0..300 {
        v.push([r.unit(), r.unit(), r.unit(), r.unit()]);
    }
    v
}

#[test]
fn float_xyz_vs_c() {
    let ctx = Context::new();
    let rxyz = create_xyz_profile(&ctx).unwrap();
    let cxyz = unsafe { cmsCreateXYZProfile() };
    // (profile space, profile is input, in fmt, out fmt, flags, output bytes)
    let cases: [(ColorSpaceSig, bool, PixelFormat, PixelFormat, u32, usize); 4] = [
        (ColorSpaceSig::RGB, true, TYPE_RGB_FLT, TYPE_XYZ_FLT, 0, 12),
        (ColorSpaceSig::XYZ, true, TYPE_XYZ_FLT, TYPE_XYZ_FLT, 0, 12),
        (ColorSpaceSig::XYZ, true, TYPE_XYZA_FLT, TYPE_XYZA_FLT, FLAGS_COPY_ALPHA, 16),
        (ColorSpaceSig::RGB, false, TYPE_XYZ_FLT, TYPE_RGB_FLT, 0, 12),
    ];
    for (cs, is_in, fi, fo, fl, n_out) in cases {
        let rp = identity_matrix_profile(&ctx, cs).unwrap();
        let cp = c_identity_profile(cs);
        let rx = if is_in {
            Transform::new(&ctx, &rp, fi, Some(&rxyz), fo, INTENT_RELATIVE_COLORIMETRIC, fl)
        } else {
            Transform::new(&ctx, &rxyz, fi, Some(&rp), fo, INTENT_RELATIVE_COLORIMETRIC, fl)
        }
        .unwrap();
        for inp in float_inputs() {
            let b = bytes_f32(&inp);
            let c = if is_in {
                c_run(cp, fi, cxyz, fo, INTENT_RELATIVE_COLORIMETRIC, fl, &b, n_out)
            } else {
                c_run(cxyz, fi, cp, fo, INTENT_RELATIVE_COLORIMETRIC, fl, &b, n_out)
            };
            assert_eq!(c, rs_run(&rx, &b, n_out), "{cs:?} in={is_in} fmt {:x} input {inp:?}", fi.0);
        }
        unsafe { cmsCloseProfile(cp) };
    }
    // Optimizer should remove a stage: RGB -> RGB with the same profile.
    let rp = identity_matrix_profile(&ctx, ColorSpaceSig::RGB).unwrap();
    let cp = c_identity_profile(ColorSpaceSig::RGB);
    let rx = Transform::new(&ctx, &rp, TYPE_RGB_FLT, Some(&rp), TYPE_RGB_FLT, INTENT_RELATIVE_COLORIMETRIC, 0).unwrap();
    for inp in float_inputs() {
        let b = bytes_f32(&inp);
        let c = c_run(cp, TYPE_RGB_FLT, cp, TYPE_RGB_FLT, INTENT_RELATIVE_COLORIMETRIC, 0, &b, 12);
        assert_eq!(c, rs_run(&rx, &b, 12), "RGB->RGB input {inp:?}");
    }
    unsafe {
        cmsCloseProfile(cp);
        cmsCloseProfile(cxyz);
    }
}

#[test]
fn srgb_lab_flt_vs_c() {
    let ctx = Context::new();
    let (rs, rl) = (create_srgb_profile(&ctx).unwrap(), create_lab4_profile(&ctx, None).unwrap());
    let (cs, cl) = unsafe { (cmsCreate_sRGBProfile(), cmsCreateLab4Profile(core::ptr::null())) };
    let fl = FLAGS_NOCACHE | FLAGS_NOOPTIMIZE;
    let x1 = Transform::new(&ctx, &rs, TYPE_RGBA_FLT, Some(&rl), TYPE_LabA_FLT, 0, fl).unwrap();
    let x2 = Transform::new(&ctx, &rl, TYPE_LabA_FLT, Some(&rs), TYPE_RGBA_FLT, 0, fl).unwrap();
    for inp in float_inputs() {
        let b = bytes_f32(&inp);
        let c1 = c_run(cs, TYPE_RGBA_FLT, cl, TYPE_LabA_FLT, 0, fl, &b, 16);
        let r1 = rs_run(&x1, &b, 16);
        assert_eq!(c1, r1, "RGB->Lab input {inp:?}");
        let c2 = c_run(cl, TYPE_LabA_FLT, cs, TYPE_RGBA_FLT, 0, fl, &c1, 16);
        assert_eq!(c2, rs_run(&x2, &r1, 16), "Lab->RGB input {inp:?}");
    }
    unsafe {
        cmsCloseProfile(cs);
        cmsCloseProfile(cl);
    }
}

/// Compare a Rust curve with a C curve on the testbed grid, all 256 8-bit values, and a dense ramp.
fn compare_curve(name: &str, r: &ToneCurve, c: H) {
    let mut xs: Vec<f32> = (0..K_NUM_POINTS * 3).map(|i| i as f32 / (K_NUM_POINTS * 3 - 1) as f32).collect();
    xs.extend((0..256).map(|i| i as f32 / 255.0f32));
    xs.extend((0..=4096).map(|i| -0.1 + 1.2 * i as f32 / 4096.0));
    xs.extend([0.0, 1.0, -1e30, 1e30, 0.1f32, 0.9f32, f32::NAN]);
    for x in xs {
        let (a, b) = (r.eval_f32(x), unsafe { cmsEvalToneCurveFloat(c, x) });
        assert!(a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()), "{name} x={x}: rust {a} C {b}");
    }
}

#[test]
fn rec709_vs_c() {
    let ctx = Context::new();
    let params = [0.45, libm::pow(1.099, 1.0 / 0.45), 0.0, 4.5, 0.018, -0.099, 0.0];
    let c = unsafe { cmsBuildParametricToneCurve(NULL, 5, params.as_ptr()) };
    let r = rec709_curve(&ctx).unwrap();
    compare_curve("Rec709", &r, c);
    unsafe { cmsFreeToneCurve(c) };
}

#[test]
fn float_samples_vs_c() {
    let ctx = Context::new();
    let y: Vec<f32> = (0..K_NUM_POINTS).map(|i| straight_line(i as f32 / (K_NUM_POINTS - 1) as f32)).collect();
    let c = unsafe { cmsBuildTabulatedToneCurveFloat(NULL, K_NUM_POINTS as u32, y.as_ptr()) };
    compare_curve("Float Samples", &float_samples_curve(&ctx).unwrap(), c);
    unsafe { cmsFreeToneCurve(c) };
}

#[test]
fn float_segments_vs_c() {
    let ctx = Context::new();
    let mut y: Vec<f32> = (0..K_NUM_POINTS)
        .map(|i| straight_line((0.1 + (i as f32 / (K_NUM_POINTS - 1) as f32) as f64 * (0.9 - 0.1)) as f32))
        .collect();
    let mut p = [0.0f64; 10];
    p[..5].copy_from_slice(&[1.0, 0.9f32 as f64, 0.0, 0.1f32 as f64, 0.0]);
    let seg = |x0, x1, ty, n, s| CSeg { x0, x1, ty, params: p, n_grid: n, sampled: s };
    let segs = [
        seg(-1e22f32, 0.1f32, 6, 0, core::ptr::null_mut()),
        seg(0.1f32, 0.9f32, 0, K_NUM_POINTS as u32, y.as_mut_ptr()),
        seg(0.9f32, 1e22f32, 6, 0, core::ptr::null_mut()),
    ];
    let c = unsafe { cmsBuildSegmentedToneCurve(NULL, 3, segs.as_ptr()) };
    compare_curve("Float Segments", &float_segments_curve(&ctx).unwrap(), c);
    unsafe { cmsFreeToneCurve(c) };
}

#[test]
fn oklab_vs_c() {
    let ctx = Context::new();
    let (rok, rxyz) = (create_oklab_profile(&ctx).unwrap(), create_xyz_profile(&ctx).unwrap());
    let (cok, cxyz) = unsafe { (cmsCreate_OkLabProfile(NULL), cmsCreateXYZProfile()) };
    let it = INTENT_RELATIVE_COLORIMETRIC;
    let x = Transform::new(&ctx, &rxyz, TYPE_XYZ_DBL, Some(&rok), TYPE_OKLAB_DBL, it, 0).unwrap();
    let x2 = Transform::new(&ctx, &rok, TYPE_OKLAB_DBL, Some(&rxyz), TYPE_XYZ_DBL, it, 0).unwrap();
    let mut pts: Vec<[f64; 3]> = vec![
        [0.9642, 1.0, 0.8249],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
        [0.143046, 0.060610, 0.713913],
    ];
    let mut r = Rng(12345);
    for _ in 0..300 {
        pts.push([r.unit() as f64 * 0.96, r.unit() as f64, r.unit() as f64 * 0.82]);
    }
    for p in pts {
        let b = bytes_f64(&p);
        let c1 = c_run(cxyz, TYPE_XYZ_DBL, cok, TYPE_OKLAB_DBL, it, 0, &b, 24);
        let r1 = rs_run(&x, &b, 24);
        assert_eq!(c1, r1, "XYZ->OkLab {p:?}");
        let c2 = c_run(cok, TYPE_OKLAB_DBL, cxyz, TYPE_XYZ_DBL, it, 0, &c1, 24);
        assert_eq!(c2, rs_run(&x2, &r1, 24), "OkLab->XYZ {p:?}");
    }
    unsafe {
        cmsCloseProfile(cok);
        cmsCloseProfile(cxyz);
    }
}

#[test]
fn oklab2_vs_c() {
    let ctx = Context::new();
    let (rl, rr) = (create_oklab_profile(&ctx).unwrap(), create_srgb_profile(&ctx).unwrap());
    let (cl, cr) = unsafe { (cmsCreate_OkLabProfile(NULL), cmsCreate_sRGBProfile()) };
    let it = INTENT_RELATIVE_COLORIMETRIC;
    let back = Transform::new(&ctx, &rl, TYPE_LABA_F32, Some(&rr), TYPE_RGB_16, it, 0).unwrap();
    let forth = Transform::new(&ctx, &rr, TYPE_RGB_16, Some(&rl), TYPE_LABA_F32, it, 0).unwrap();
    let mut rng = Rng(777);
    let mut pts: Vec<[u16; 3]> = vec![[0, 0, 65535], [0, 0, 0], [65535, 65535, 65535], [65535, 0, 0], [0, 65535, 0]];
    for _ in 0..500 {
        pts.push([rng.next() as u16, rng.next() as u16, rng.next() as u16]);
    }
    for p in pts {
        let b: Vec<u8> = p.iter().flat_map(|v| v.to_ne_bytes()).collect();
        let c1 = c_run(cr, TYPE_RGB_16, cl, TYPE_LABA_F32, it, 0, &b, 16);
        let r1 = rs_run(&forth, &b, 16);
        assert_eq!(c1, r1, "RGB16->OkLab {p:?}");
        let c2 = c_run(cl, TYPE_LABA_F32, cr, TYPE_RGB_16, it, 0, &c1, 6);
        assert_eq!(c2, rs_run(&back, &r1, 6), "OkLab->RGB16 {p:?}");
    }
    // The testbed's own assertion: exact round trip of (0, 0, 65535).
    let b: Vec<u8> = [0u16, 0, 65535].iter().flat_map(|v| v.to_ne_bytes()).collect();
    let l = rs_run(&forth, &b, 16);
    assert_eq!(rs_run(&back, &l, 6), b);
    unsafe {
        cmsCloseProfile(cl);
        cmsCloseProfile(cr);
    }
}

#[test]
fn gamma_detection_vs_c() {
    let ctx = Context::new();
    let d65 = CXyY { x: 0.3127, y: 0.3290, yy: 1.0 };
    let prim = CTriple {
        r: CXyY { x: 0.64, y: 0.33, yy: 1.0 },
        g: CXyY { x: 0.30, y: 0.60, yy: 1.0 },
        b: CXyY { x: 0.15, y: 0.06, yy: 1.0 },
    };
    // Accumulating loop of the testbed, plus a finer sweep.
    let mut gs = Vec::new();
    let mut i = 0.5f64;
    while i < 3.0 {
        gs.push(i);
        i += 0.1;
    }
    gs.extend((0..60).map(|k| 0.3 + 0.05 * k as f64));
    for g in gs {
        let rp = create_rgb_gamma(&ctx, g).unwrap();
        let rg = detect_rgb_profile_gamma(&rp, 0.01);
        let (cg, cp) = unsafe {
            let curve = cmsBuildGamma(NULL, g);
            let tr = [curve, curve, curve];
            let p = cmsCreateRGBProfile(&d65, &prim, tr.as_ptr());
            cmsFreeToneCurve(curve);
            (cmsDetectRGBProfileGamma(p, 0.01), p)
        };
        unsafe { cmsCloseProfile(cp) };
        assert_eq!(rg.to_bits(), cg.to_bits(), "gamma {g}: rust {rg} C {cg}");
        assert!((rg - g).abs() <= 0.1 || g < 0.5 || g >= 3.0, "gamma {g} detected as {rg}");
    }
}
