use lcms_diff::ffi::*;
use lcms_diff::*;

#[test]
fn srgb_profile_via_ffi() {
    unsafe {
        let h = cmsCreate_sRGBProfile();
        assert!(!h.is_null());
        assert_eq!(cmsGetColorSpace(h), u32::from_be_bytes(*b"RGB "));
        assert_eq!(cmsGetPCS(h), u32::from_be_bytes(*b"XYZ "));
        let v = cmsGetProfileVersion(h);
        assert!((v - 4.4).abs() < 0.2, "version {v}");
        cmsCloseProfile(h);
    }
}

#[test]
fn c_build_routes_libm_to_rust() {
    // Parametric type 1 (Y = X^gamma) evaluates through pow().
    reset_counters();
    unsafe {
        let g = [2.2f64];
        let c = cmsBuildParametricToneCurve(core::ptr::null_mut(), 1, g.as_ptr());
        assert!(!c.is_null());
        let y = cmsEvalToneCurveFloat(c, 0.5);
        let expect = lcms_core::math::pow(0.5f64, 2.2) as f32;
        assert_eq!(y.to_bits(), expect.to_bits());
        cmsFreeToneCurve(c);
    }
    assert!(libm_export::call_count("pow") > 0, "C code did not call lcmsref_pow");
}

#[test]
fn fixed_clock_and_deterministic_profiles() {
    unsafe {
        let h = cmsCreate_sRGBProfile();
        let mut tm = Tm::default();
        assert!(cmsGetHeaderCreationDateTime(h, &mut tm) != 0);
        // 1_700_000_000 = 2023-11-14 22:13:20 UTC
        assert_eq!(
            (tm.tm_year, tm.tm_mon, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec),
            (123, 10, 14, 22, 13, 20)
        );
        let a = save_profile_to_vec(h);
        cmsCloseProfile(h);
        let h2 = cmsCreate_sRGBProfile();
        let b = save_profile_to_vec(h2);
        cmsCloseProfile(h2);
        assert_bits_eq!(a, b);
    }
}

#[test]
fn shim_exports_link() {
    // Interp params are opaque; just check the symbols resolve by taking their addresses.
    assert!(ref_UnrollChunkyBytes as usize != 0);
    assert!(ref_LinLerp1D as usize != 0 && ref_Eval1Input as usize != 0);
}

proptest::proptest! {
    #[test]
    fn strategies_produce_sane_formats(f in strat::fmt_strategy()) {
        proptest::prop_assert!(f.channels() >= 1);
        proptest::prop_assert!(strat::pixel_size(f) > 0);
    }
}
