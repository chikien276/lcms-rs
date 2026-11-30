//! xform-create-helpers differential tests: AllocEmptyTransform, GetXFormColorSpaces, IsProperColorSpace,
//! NormalizeXYZ, SetWhitePoint and cmsChangeBuffersFormat (src/cmsxform.c, via c/shim_xform.c) against
//! `lcms_core::xform::create_helpers`.
use core::ffi::c_void;
use lcms_core::error::ErrorCode;
use lcms_core::format::*;
use lcms_core::lut::{Pipeline, Stage, StageLoc};
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, *};
use lcms_core::types::CieXyz;
use lcms_core::xform::create_helpers::*;
use lcms_core::Context;
use lcms_core::profile::Profile;
use lcms_diff::ffi::*;
use proptest::prelude::*;

extern "C" {
    fn ref_is_proper_color_space(sig: u32, fmt: u32) -> i32;
    fn ref_normalize_xyz(xyz: *mut f64);
    fn ref_set_white_point(out: *mut f64, src: *const f64);
    fn ref_get_xform_color_spaces(n: u32, profiles: *mut cmsHPROFILE, i: *mut u32, o: *mut u32) -> i32;
    fn ref_alloc_empty_transform(
        ctx: cmsContext, nin: u32, nout: u32, grid: u32, tab: *const u16, intent: u32, infmt: u32, outfmt: u32,
        flags: u32, try_change: i32, nin2: u32, nout2: u32, res: *mut u32,
    );
    fn cmsSetPCS(h: cmsHPROFILE, sig: u32);
}

const SPACES: [ColorSpaceSig; 18] = [
    ColorSpaceSig::XYZ, ColorSpaceSig::LAB, ColorSpaceSig::RGB, ColorSpaceSig::GRAY, ColorSpaceSig::CMYK,
    ColorSpaceSig::CMY, ColorSpaceSig::YCBCR, ColorSpaceSig::COLOR_1, ColorSpaceSig::COLOR_15,
    ColorSpaceSig::MCH5, ColorSpaceSig::HSV, ColorSpaceSig::HLS, ColorSpaceSig::LUV, ColorSpaceSig::YXY,
    ColorSpaceSig::LUV_K, ColorSpaceSig::NAMED, ColorSpaceSig(0), ColorSpaceSig(0x12345678),
];
const CLASSES: [ProfileClassSig; 6] = [
    ProfileClassSig::INPUT, ProfileClassSig::DISPLAY, ProfileClassSig::OUTPUT, ProfileClassSig::LINK,
    ProfileClassSig::ABSTRACT, ProfileClassSig::NAMED_COLOR,
];

#[test]
fn is_proper_color_space_exhaustive_spaces() {
    // Every space against every PT_* code, with 0..=16 channels, plus the 0 bypass.
    for sp in SPACES {
        assert_eq!(is_proper_color_space(sp, PixelFormat(0)), unsafe { ref_is_proper_color_space(sp.0, 0) } != 0);
        for pt in 0..32u32 {
            for ch in 0..=16u32 {
                for extra in [0u32, 1] {
                    let f = PixelFormat(colorspace_sh(pt) | channels_sh(ch) | bytes_sh(2) | extra_sh(extra));
                    let c = unsafe { ref_is_proper_color_space(sp.0, f.0) } != 0;
                    assert_eq!(is_proper_color_space(sp, f), c, "sp={:#x} pt={pt} ch={ch}", sp.0);
                }
            }
        }
    }
}

fn xyz_strategy() -> impl Strategy<Value = f64> {
    prop_oneof![
        Just(0.0), Just(2.0), Just(2.0000001), Just(20.0), Just(-5.0), Just(f64::MAX), Just(f64::NAN), // not INFINITY: the C loop never terminates on it
        Just(1e300), 0.0f64..3000.0, -10.0f64..100000.0,
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn normalize_and_white_point(a in xyz_strategy(), b in xyz_strategy(), c in xyz_strategy()) {
        let mut v = [a, b, c];
        unsafe { ref_normalize_xyz(v.as_mut_ptr()) };
        let mut r = CieXyz { X: a, Y: b, Z: c };
        normalize_xyz(&mut r);
        prop_assert_eq!([r.X.to_bits(), r.Y.to_bits(), r.Z.to_bits()], [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()]);

        let src = [a, b, c];
        let mut out = [0f64; 3];
        unsafe { ref_set_white_point(out.as_mut_ptr(), src.as_ptr()) };
        let mut w = CieXyz { X: -1.0, Y: -1.0, Z: -1.0 };
        set_white_point(&mut w, Some(&CieXyz { X: a, Y: b, Z: c }));
        prop_assert_eq!([w.X.to_bits(), w.Y.to_bits(), w.Z.to_bits()], [out[0].to_bits(), out[1].to_bits(), out[2].to_bits()]);
    }
}

#[test]
fn white_point_default_d50() {
    let mut out = [0f64; 3];
    unsafe { ref_set_white_point(out.as_mut_ptr(), core::ptr::null()) };
    let mut w = CieXyz { X: -1.0, Y: -1.0, Z: -1.0 };
    set_white_point(&mut w, None);
    assert_eq!([w.X.to_bits(), w.Y.to_bits(), w.Z.to_bits()], [out[0].to_bits(), out[1].to_bits(), out[2].to_bits()]);
    // The W2K x100 case.
    let mut w = CieXyz { X: 96.42, Y: 100.0, Z: 82.49 };
    normalize_xyz(&mut w);
    let mut v = [96.42, 100.0, 82.49];
    unsafe { ref_normalize_xyz(v.as_mut_ptr()) };
    assert_eq!([w.X.to_bits(), w.Y.to_bits(), w.Z.to_bits()], [v[0].to_bits(), v[1].to_bits(), v[2].to_bits()]);
}

#[derive(Clone, Copy, Debug)]
struct Spec {
    cs: usize,
    pcs: usize,
    cls: usize,
}

fn spec_strategy() -> impl Strategy<Value = Spec> {
    (0..SPACES.len(), 0..SPACES.len(), 0..CLASSES.len()).prop_map(|(cs, pcs, cls)| Spec { cs, pcs, cls })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(20000))]
    #[test]
    fn xform_color_spaces(specs in proptest::collection::vec(spec_strategy(), 0..6)) {
        let ctx = Context::default();
        let rp: Vec<Profile> = specs.iter().map(|s| {
            let mut p = Profile::placeholder(&ctx);
            p.set_color_space(SPACES[s.cs]);
            p.set_pcs(SPACES[s.pcs]);
            p.set_device_class(CLASSES[s.cls]);
            p
        }).collect();
        let refs: Vec<&Profile> = rp.iter().collect();
        let cp: Vec<cmsHPROFILE> = specs.iter().map(|s| unsafe {
            let h = cmsCreateProfilePlaceholder(core::ptr::null_mut());
            cmsSetColorSpace(h, SPACES[s.cs].0);
            cmsSetPCS(h, SPACES[s.pcs].0);
            cmsSetDeviceClass(h, CLASSES[s.cls].0);
            h
        }).collect();
        let (mut i, mut o) = (0u32, 0u32);
        let mut cpm = cp.clone();
        let ok = unsafe { ref_get_xform_color_spaces(cp.len() as u32, cpm.as_mut_ptr(), &mut i, &mut o) } != 0;
        let r = get_xform_color_spaces(&refs);
        for h in cp { unsafe { cmsCloseProfile(h) }; }
        prop_assert_eq!(r.is_some(), ok);
        if let Some((ri, ro)) = r {
            prop_assert_eq!((ri.0, ro.0), (i, o));
        }
    }
}

fn formats() -> Vec<PixelFormat> {
    vec![
        PixelFormat(0), TYPE_RGB_8, TYPE_RGB_16, TYPE_RGBA_8, TYPE_RGBA_16, TYPE_CMYK_8, TYPE_CMYK_16,
        TYPE_GRAY_8, TYPE_GRAY_16, TYPE_BGR_16, TYPE_RGB_16_PLANAR, TYPE_Lab_8, TYPE_Lab_16, TYPE_RGB_FLT,
        TYPE_RGB_DBL, TYPE_CMYK_FLT, TYPE_GRAY_FLT, TYPE_RGB_HALF_FLT, TYPE_XYZ_16, TYPE_Lab_DBL,
        TYPE_RGB_16_SE, TYPE_CMYK_8_PLANAR, TYPE_Lab_FLT,
        // Unsupported: zero channels, ridiculous bytes.
        PixelFormat(colorspace_sh(PT_RGB) | bytes_sh(1)),
        PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(3)),
    ]
}

fn flag_choices() -> Vec<u32> {
    vec![0, FLAGS_NOCACHE, FLAGS_NOOPTIMIZE, FLAGS_NULLTRANSFORM, FLAGS_GAMUTCHECK, FLAGS_COPY_ALPHA,
         FLAGS_NOCACHE | FLAGS_GAMUTCHECK, FLAGS_NOOPTIMIZE | FLAGS_NOCACHE, FLAGS_NULLTRANSFORM | FLAGS_NOCACHE,
         FLAGS_NOOPTIMIZE | FLAGS_COPY_ALPHA, FLAGS_NOOPTIMIZE | FLAGS_GAMUTCHECK,
         FLAGS_NOOPTIMIZE | FLAGS_NULLTRANSFORM | FLAGS_COPY_ALPHA, FLAGS_CAN_CHANGE_FORMATTER,
         FLAGS_FORCE_CLUT, FLAGS_NOOPTIMIZE | FLAGS_CAN_CHANGE_FORMATTER]
}

fn rust_summary(
    ctx: &Context, nin: u32, nout: u32, grid: u32, tab: &[u16], intent: u32, infmt: PixelFormat,
    outfmt: PixelFormat, flags: u32, change: Option<(PixelFormat, PixelFormat)>,
) -> [u32; 13] {
    let mut res = [u32::MAX; 13];
    let lut = if nin != 0 {
        let mut p = Pipeline::new(nin, nout).unwrap();
        p.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, grid, nin, nout, Some(tab)).unwrap()).unwrap();
        Some(p)
    } else {
        None
    };
    let (mut i, mut o, mut f) = (infmt, outfmt, flags);
    let Ok(mut x) = alloc_empty_transform(ctx, lut, intent, &mut i, &mut o, &mut f) else { return res };
    res[0] = x.builtin_kernel_index() as u32;
    res[1] = i.0;
    res[2] = o.0;
    res[3] = f;
    res[4] = x.flags();
    let (a, b) = x.formatters16();
    res[5] = a.is_some() as u32;
    res[6] = b.is_some() as u32;
    let (a, b) = x.formatters_float();
    res[7] = a.is_some() as u32;
    res[8] = b.is_some() as u32;
    res[9] = x.pipeline().map_or(u32::MAX, |p| p.stage_count());
    if let Some((i2, o2)) = change {
        match x.change_buffers_format(i2, o2) {
            Ok(()) => res[10] = 1,
            Err(e) => {
                assert!(matches!(e.code, ErrorCode::NotSuitable | ErrorCode::UnknownExtension));
                res[10] = 0
            }
        }
        res[11] = x.input_format().0;
        res[12] = x.output_format().0;
        let (a, b) = x.formatters16();
        res[5] = a.is_some() as u32;
        res[6] = b.is_some() as u32;
    }
    res
}

fn c_summary(
    nin: u32, nout: u32, grid: u32, tab: &[u16], intent: u32, infmt: PixelFormat, outfmt: PixelFormat, flags: u32,
    change: Option<(PixelFormat, PixelFormat)>,
) -> [u32; 13] {
    let mut res = [0u32; 13];
    let (c, a, b) = change.map_or((0, 0, 0), |(a, b)| (1, a.0, b.0));
    unsafe {
        let ctx = cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut());
        ref_alloc_empty_transform(ctx, nin, nout, grid, tab.as_ptr(), intent, infmt.0, outfmt.0, flags, c, a, b,
            res.as_mut_ptr());
        cmsDeleteContext(ctx);
    }
    res
}

fn check(nin: u32, nout: u32, grid: u32, tab: &[u16], intent: u32, i: PixelFormat, o: PixelFormat, flags: u32,
         change: Option<(PixelFormat, PixelFormat)>) {
    if std::env::var("XCH_TRACE").is_ok() { eprintln!("CASE nin={nin} nout={nout} grid={grid} intent={intent} in={:#x} out={:#x} flags={flags:#x}", i.0, o.0); }
    let ctx = Context::default();
    let r = rust_summary(&ctx, nin, nout, grid, tab, intent, i, o, flags, change);
    let c = c_summary(nin, nout, grid, tab, intent, i, o, flags, change);
    // On a creation failure C leaves the sentinel, as Rust does.
    assert_eq!(r, c, "nin={nin} nout={nout} intent={intent} in={:#x} out={:#x} flags={flags:#x} change={:?}", i.0, o.0,
        change.map(|(a, b)| (a.0, b.0)));
}

fn rnd_clut(seed: u64, n: usize) -> Vec<u16> {
    let mut s = seed | 1;
    (0..n).map(|_| { s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (s >> 40) as u16 }).collect()
}

#[test]
fn alloc_empty_no_lut_matrix() {
    for &i in &formats() {
        for &o in &formats() {
            for &f in &flag_choices() {
                check(0, 0, 0, &[], 0, i, o, f, None);
            }
        }
    }
}

#[test]
fn alloc_empty_with_lut_and_change_buffers() {
    let fs = formats();
    let tab3 = rnd_clut(7, 3 * 3 * 3 * 3);
    let tab31 = rnd_clut(9, 3 * 3 * 3);
    for (ni, no, tab) in [(3u32, 3u32, &tab3), (3, 1, &tab31)] {
        for &i in &fs {
            for &o in &fs {
                for &f in &flag_choices() {
                    check(ni, no, 3, tab, 0, i, o, f, None);
                }
            }
        }
    }
    // cmsChangeBuffersFormat matrix over (original, new) formats and flags.
    for &i in &fs {
        for &o in &[TYPE_RGB_8, TYPE_RGB_FLT, PixelFormat(0)] {
            for &f in &[0u32, FLAGS_NOOPTIMIZE, FLAGS_NOOPTIMIZE | FLAGS_NOCACHE, FLAGS_NULLTRANSFORM] {
                for &i2 in &fs {
                    for &o2 in &[TYPE_RGB_16, TYPE_CMYK_8, PixelFormat(0), TYPE_RGB_DBL] {
                        check(3, 3, 3, &tab3, 1, i, o, f, Some((i2, o2)));
                    }
                }
            }
        }
    }
    let _ = &(core::ptr::null::<c_void>());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]
    #[test]
    fn alloc_empty_random(
        ii in 0usize..25, oi in 0usize..25, fi in 0usize..15, intent in 0u32..4, seed in any::<u64>(),
        chans in 0usize..6, with_lut in any::<bool>(), i2 in 0usize..25, o2 in 0usize..25,
    ) {
        // (1,1), (2,2) and similar odd shapes make the C optimizer assert (NULL curve), so only real shapes.
        let (ni, no) = [(3u32, 3u32), (3, 4), (4, 3), (1, 3), (3, 1), (4, 4)][chans];
        let fs = formats();
        let grid = 2u32;
        let tab = rnd_clut(seed, (grid.pow(ni) * no) as usize);
        let (n_in, n_out) = if with_lut { (ni, no) } else { (0, 0) };
        let ch = Some((fs[i2], fs[o2]));
        if with_lut && (ni != 3 || no != 3) && (fs[ii].channels() != ni || fs[oi].channels() != no) {
            // Pipeline and format channel counts disagree: the C optimizer may assert (user error).
            return Ok(());
        }
        check(n_in, n_out, grid, &tab, intent, fs[ii], fs[oi], flag_choices()[fi], ch);
    }
}
