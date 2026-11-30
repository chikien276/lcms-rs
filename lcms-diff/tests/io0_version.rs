//! Differential tests for io0-version: BaseToBase, _validatedVersion, validDeviceClass, SupportedICCVersion,
//! cmsSet/GetProfileVersion (via a shim TU, c/shim_io0_version.c).
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::profile::version::{
    base_to_base, supported_icc_version, valid_device_class, validated_version,
};
use lcms_core::profile::Profile;
use lcms_core::sig::ProfileClassSig;
use lcms_diff as _;
use proptest::prelude::*;

type H = *mut c_void;
extern "C" {
    fn ref_base_to_base(v: u32, a: i32, b: i32) -> u32;
    fn ref_validated_version(w: u32) -> u32;
    fn ref_valid_device_class(cl: u32) -> i32;
    fn ref_supported_icc_version(ctx: *mut c_void) -> u32;
    fn cmsCreateProfilePlaceholder(ctx: *mut c_void) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsSetProfileVersion(h: H, v: f64);
    fn cmsGetProfileVersion(h: H) -> f64;
    fn cmsGetEncodedICCversion(h: H) -> u32;
    fn cmsSetEncodedICCversion(h: H, v: u32);
}

#[test]
fn base_to_base_diff() {
    for v in 0..200_000u32 {
        for (a, b) in [(10, 16), (16, 10)] {
            assert_eq!(
                base_to_base(v, a as u32, b as u32),
                unsafe { ref_base_to_base(v, a, b) },
                "{v} {a}->{b}"
            );
        }
    }
    for v in [u32::MAX, 0x8000_0000, 0xFFFF, 99_999_999] {
        for (a, b) in [(10, 16), (16, 10)] {
            assert_eq!(base_to_base(v, a as u32, b as u32), unsafe { ref_base_to_base(v, a, b) });
        }
    }
}

#[test]
fn validated_version_exhaustive_two_bytes() {
    for b0 in 0..=255u32 {
        for b1 in 0..=255u32 {
            for (b2, b3) in [(0u8, 0u8), (1, 2), (0xFF, 0xFF)] {
                let bytes = [b0 as u8, b1 as u8, b2, b3];
                // C operates on in-memory (file-order) bytes: build the word with native layout.
                let c = unsafe { ref_validated_version(u32::from_ne_bytes(bytes)) };
                // the C result is again in file order in memory; adjust like the call site does.
                let c_host = u32::from_be_bytes(c.to_ne_bytes());
                assert_eq!(validated_version(bytes), c_host, "{bytes:?}");
            }
        }
    }
}

#[test]
fn device_class_diff() {
    let known = [
        ProfileClassSig::INPUT,
        ProfileClassSig::DISPLAY,
        ProfileClassSig::OUTPUT,
        ProfileClassSig::LINK,
        ProfileClassSig::ABSTRACT,
        ProfileClassSig::COLOR_SPACE,
        ProfileClassSig::NAMED_COLOR,
        ProfileClassSig::COLOR_ENCODING_SPACE,
        ProfileClassSig::MULTIPLEX_IDENTIFICATION,
        ProfileClassSig::MULTIPLEX_LINK,
        ProfileClassSig::MULTIPLEX_VISUALIZATION,
    ];
    for k in known {
        assert!(valid_device_class(k));
        assert_eq!(unsafe { ref_valid_device_class(k.0) }, 1);
    }
    for v in [0u32, 1, 0x73636E71, 0x73636E73, 0xFFFF_FFFF, 0x6D696421] {
        assert_eq!(
            valid_device_class(ProfileClassSig(v)) as i32,
            unsafe { ref_valid_device_class(v) },
            "{v:#x}"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(50_000))]
    #[test]
    fn device_class_prop(v in any::<u32>()) {
        prop_assert_eq!(valid_device_class(ProfileClassSig(v)) as i32, unsafe { ref_valid_device_class(v) });
    }
    #[test]
    fn get_version_roundtrip_any_u32(v in any::<u32>()) {
        let ctx = Context::new();
        let mut p = Profile::placeholder(&ctx);
        p.set_encoded_icc_version(v);
        unsafe {
            let h = cmsCreateProfilePlaceholder(core::ptr::null_mut());
            cmsSetEncodedICCversion(h, v);
            let c = cmsGetProfileVersion(h);
            cmsCloseProfile(h);
            prop_assert_eq!(p.version().to_bits(), c.to_bits());
        }
    }
}

#[test]
fn set_get_version_sweep() {
    let ctx = Context::new();
    let mut vals: Vec<f64> = (0..=9999).map(|i| i as f64 / 100.0).collect();
    vals.extend([4.2, 2.1, 4.3, 2.4, 0.005, 4.195, 9.999, 99.995, 0.0, 0.004, 100.0, 1234.5]);
    for v in vals {
        let mut p = Profile::placeholder(&ctx);
        p.set_version(v);
        unsafe {
            let h = cmsCreateProfilePlaceholder(core::ptr::null_mut());
            cmsSetProfileVersion(h, v);
            assert_eq!(p.encoded_icc_version(), cmsGetEncodedICCversion(h), "set {v}");
            assert_eq!(p.version().to_bits(), cmsGetProfileVersion(h).to_bits(), "get {v}");
            cmsCloseProfile(h);
        }
    }
}

#[test]
fn supported_version_default() {
    let ctx = Context::new();
    assert_eq!(supported_icc_version(&ctx), unsafe { ref_supported_icc_version(core::ptr::null_mut()) });
}
