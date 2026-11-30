//! Differential tests: `lcms_core::profile::Profile` placeholder and accessors against the C reference
//! (`src/cmsio0.c`: `cmsCreateProfilePlaceholder`, the header getters/setters, the tag-count getters, the
//! user-data pair and the context/IO getters). Unit: io0-profile-struct.
//!
//! The extern block is local to this file, as in `io_handlers.rs`. `ffi.rs` belongs to the diff-harness unit.
//! Creation dates come from the fixed `time()` shim (`lcms_diff::FIXED_TIME_DEFAULT`), so they are deterministic.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::io::codec::unix_to_datetime;
use lcms_core::io::FixedClock;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig};
use lcms_core::types::ProfileId;
use lcms_diff::ffi::Tm;
use lcms_diff::FIXED_TIME_DEFAULT;
use proptest::prelude::*;
use std::sync::Arc;

type H = *mut c_void;

extern "C" {
    fn cmsCreateContext(plugin: *mut c_void, user: *mut c_void) -> *mut c_void;
    fn cmsDeleteContext(c: *mut c_void);
    fn cmsGetContextUserData(c: *mut c_void) -> *mut c_void;

    fn cmsCreateProfilePlaceholder(ctx: *mut c_void) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsGetProfileContextID(h: H) -> *mut c_void;
    fn cmsGetProfileIOhandler(h: H) -> *mut c_void;
    fn cmsGetTagCount(h: H) -> i32;
    fn cmsGetTagSignature(h: H, n: u32) -> u32;
    fn cmsGetTagOffsetAndSize(h: H, n: u32, offset: *mut u32, size: *mut u32) -> i32;

    fn cmsGetHeaderCMM(h: H) -> u32;
    fn _cmsSetHeaderCMM(h: H, cmm: u32);
    fn cmsGetHeaderRenderingIntent(h: H) -> u32;
    fn cmsSetHeaderRenderingIntent(h: H, v: u32);
    fn cmsGetHeaderFlags(h: H) -> u32;
    fn cmsSetHeaderFlags(h: H, v: u32);
    fn cmsGetHeaderManufacturer(h: H) -> u32;
    fn cmsSetHeaderManufacturer(h: H, v: u32);
    fn cmsGetHeaderCreator(h: H) -> u32;
    fn cmsGetHeaderModel(h: H) -> u32;
    fn cmsSetHeaderModel(h: H, v: u32);
    fn cmsGetHeaderAttributes(h: H, out: *mut u64);
    fn cmsSetHeaderAttributes(h: H, v: u64);
    fn cmsGetHeaderProfileID(h: H, id: *mut u8);
    fn cmsSetHeaderProfileID(h: H, id: *const u8);
    fn cmsGetHeaderCreationDateTime(h: H, dest: *mut Tm) -> i32;
    fn cmsGetPCS(h: H) -> u32;
    fn cmsSetPCS(h: H, v: u32);
    fn cmsGetColorSpace(h: H) -> u32;
    fn cmsSetColorSpace(h: H, v: u32);
    fn cmsGetDeviceClass(h: H) -> u32;
    fn cmsSetDeviceClass(h: H, v: u32);
    fn cmsGetEncodedICCversion(h: H) -> u32;
    fn cmsSetEncodedICCversion(h: H, v: u32);

    fn _cmsSetProfileUserData(
        h: H,
        data: *mut c_void,
        free: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
    );
    fn _cmsGetProfileUserData(h: H) -> *mut c_void;
}

/// Every header field the placeholder exposes, read through the C getters.
#[derive(Debug, PartialEq, Eq)]
struct CHeader {
    cmm: u32,
    intent: u32,
    flags: u32,
    manufacturer: u32,
    creator: u32,
    model: u32,
    attributes: u64,
    profile_id: [u8; 16],
    date: [i32; 6],
    pcs: u32,
    color_space: u32,
    device_class: u32,
    version: u32,
}

fn c_header(h: H) -> CHeader {
    unsafe {
        let mut attributes = 0u64;
        cmsGetHeaderAttributes(h, &mut attributes);
        let mut profile_id = [0u8; 16];
        cmsGetHeaderProfileID(h, profile_id.as_mut_ptr());
        let mut tm = Tm::default();
        assert!(cmsGetHeaderCreationDateTime(h, &mut tm) != 0, "C creation date getter returns TRUE");
        CHeader {
            cmm: cmsGetHeaderCMM(h),
            intent: cmsGetHeaderRenderingIntent(h),
            flags: cmsGetHeaderFlags(h),
            manufacturer: cmsGetHeaderManufacturer(h),
            creator: cmsGetHeaderCreator(h),
            model: cmsGetHeaderModel(h),
            attributes,
            profile_id,
            date: [tm.tm_year + 1900, tm.tm_mon + 1, tm.tm_mday, tm.tm_hour, tm.tm_min, tm.tm_sec],
            pcs: cmsGetPCS(h),
            color_space: cmsGetColorSpace(h),
            device_class: cmsGetDeviceClass(h),
            version: cmsGetEncodedICCversion(h),
        }
    }
}

fn rust_header(p: &Profile) -> CHeader {
    let d = p.header_creation_date_time();
    CHeader {
        cmm: p.header_cmm(),
        intent: p.header_rendering_intent(),
        flags: p.header_flags(),
        manufacturer: p.header_manufacturer(),
        creator: p.header_creator(),
        model: p.header_model(),
        attributes: p.header_attributes(),
        profile_id: p.header_profile_id().0,
        date: [
            d.year as i32,
            d.month as i32,
            d.day as i32,
            d.hours as i32,
            d.minutes as i32,
            d.seconds as i32,
        ],
        pcs: p.pcs().0,
        color_space: p.color_space().0,
        device_class: p.device_class().0,
        version: p.encoded_icc_version(),
    }
}

/// The C placeholder and the Rust placeholder with the same fixed clock, as a pair.
fn pair() -> (H, Profile) {
    let secs = FIXED_TIME_DEFAULT;
    let clock = FixedClock(unix_to_datetime(secs).expect("in range"));
    let h = unsafe { cmsCreateProfilePlaceholder(core::ptr::null_mut()) };
    assert!(!h.is_null());
    let p = Profile::placeholder_with_clock(&Context::new(), &clock);
    (h, p)
}

#[test]
fn placeholder_defaults_match_c() {
    let (h, p) = pair();
    assert_eq!(rust_header(&p), c_header(h));
    // Spot-check the documented defaults too, so a bad clock or a bad default cannot hide behind equality.
    let c = c_header(h);
    assert_eq!(c.version, 0x0210_0000);
    assert_eq!(c.cmm, 0x6c63_6d73);
    assert_eq!(c.creator, 0x6c63_6d73);
    assert_eq!(c.device_class, ProfileClassSig::DISPLAY.0);
    assert_eq!(c.date, [2023, 11, 14, 22, 13, 20]);
    unsafe {
        assert_eq!(cmsGetTagCount(h), 0);
        assert_eq!(cmsCloseProfile(h), 1);
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    /// Every setter, applied to the C and the Rust profile with arbitrary values, yields the same getters.
    #[test]
    fn setters_match_c(
        cmm in any::<u32>(),
        intent in any::<u32>(),
        flags in any::<u32>(),
        manufacturer in any::<u32>(),
        model in any::<u32>(),
        attributes in any::<u64>(),
        id in any::<[u8; 16]>(),
        pcs in any::<u32>(),
        color_space in any::<u32>(),
        class in any::<u32>(),
        version in any::<u32>(),
    ) {
        let (h, mut p) = pair();
        unsafe {
            _cmsSetHeaderCMM(h, cmm);
            cmsSetHeaderRenderingIntent(h, intent);
            cmsSetHeaderFlags(h, flags);
            cmsSetHeaderManufacturer(h, manufacturer);
            cmsSetHeaderModel(h, model);
            cmsSetHeaderAttributes(h, attributes);
            cmsSetHeaderProfileID(h, id.as_ptr());
            cmsSetPCS(h, pcs);
            cmsSetColorSpace(h, color_space);
            cmsSetDeviceClass(h, class);
            cmsSetEncodedICCversion(h, version);
        }
        p.set_header_cmm(cmm);
        p.set_header_rendering_intent(intent);
        p.set_header_flags(flags);
        p.set_header_manufacturer(manufacturer);
        p.set_header_model(model);
        p.set_header_attributes(attributes);
        p.set_header_profile_id(ProfileId(id));
        p.set_pcs(ColorSpaceSig(pcs));
        p.set_color_space(ColorSpaceSig(color_space));
        p.set_device_class(ProfileClassSig(class));
        p.set_encoded_icc_version(version);
        prop_assert_eq!(rust_header(&p), c_header(h));
        unsafe { cmsCloseProfile(h); }
    }
}

#[test]
fn creator_has_no_setter_in_either_side() {
    // Both sides keep the default creator. Changing the model does not touch it.
    let (h, mut p) = pair();
    unsafe { cmsSetHeaderModel(h, 0xAABB_CCDD) };
    p.set_header_model(0xAABB_CCDD);
    assert_eq!(c_header(h).creator, p.header_creator());
    unsafe { cmsCloseProfile(h) };
}

/// The off-by-one divergence (D22). For an empty directory the only index with a difference is `n == 0`.
/// `n > 0` is out of range for both sides. C also reports TRUE with a zero offset and size at `n == 0`.
#[test]
fn tag_getters_match_c_except_index_equal_to_count() {
    let (h, p) = pair();
    unsafe {
        assert_eq!(cmsGetTagCount(h) as u32, p.tag_count());
        for n in 0u32..4 {
            let c_sig = cmsGetTagSignature(h, n);
            assert_eq!(c_sig, p.tag_signature(n).map_or(0, |s| s.0), "signature n={n}");
            let (mut off, mut size) = (u32::MAX, u32::MAX);
            let c_ok = cmsGetTagOffsetAndSize(h, n, &mut off, &mut size);
            if n == 0 {
                // C: `n > TagCount` is false, so it reports TRUE with the zeroed slot.
                assert_eq!((c_ok, off, size), (1, 0, 0));
                assert_eq!(p.tag_offset_and_size(n), None, "DIVERGENCE(io0-profile-struct) D22");
            } else {
                assert_eq!(c_ok, 0, "n={n} is past the end");
                assert_eq!(p.tag_offset_and_size(n), None);
            }
        }
        cmsCloseProfile(h);
    }
}

#[test]
fn context_io_and_user_data_match_c() {
    unsafe {
        let c_ctx = cmsCreateContext(core::ptr::null_mut(), 5usize as *mut c_void);
        let h = cmsCreateProfilePlaceholder(c_ctx);
        assert_eq!(cmsGetProfileContextID(h), c_ctx);
        assert_eq!(cmsGetContextUserData(cmsGetProfileContextID(h)) as usize, 5);
        assert!(cmsGetProfileIOhandler(h).is_null());

        let ctx = Context::with_user_data(Arc::new(5usize));
        let mut p =
            Profile::placeholder_with_clock(&ctx, &FixedClock(unix_to_datetime(FIXED_TIME_DEFAULT).unwrap()));
        assert_eq!(*p.context().user_data().unwrap().downcast_ref::<usize>().unwrap(), 5);
        assert!(p.io_handler().is_none());

        // User data: the C side stores the pointer value and never frees it (FreeUsrData is NULL).
        _cmsSetProfileUserData(h, 0x1234usize as *mut c_void, None);
        p.set_user_data(Some(Box::new(0x1234usize)));
        assert_eq!(_cmsGetProfileUserData(h) as usize, 0x1234);
        assert_eq!(*p.user_data().unwrap().downcast_ref::<usize>().unwrap(), 0x1234);

        assert_eq!(cmsCloseProfile(h), 1);
        cmsDeleteContext(c_ctx);
    }
}
