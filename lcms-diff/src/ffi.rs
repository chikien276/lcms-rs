//! Hand-written extern decls of the C reference (no bindgen). Add what each unit's tests need.
#![allow(non_camel_case_types, non_snake_case)]
use core::ffi::{c_char, c_double, c_float, c_void};

pub type cmsHPROFILE = *mut c_void;
pub type cmsContext = *mut c_void;
pub type cmsToneCurve = c_void;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Tm {
    pub tm_sec: i32,
    pub tm_min: i32,
    pub tm_hour: i32,
    pub tm_mday: i32,
    pub tm_mon: i32,
    pub tm_year: i32,
    pub tm_wday: i32,
    pub tm_yday: i32,
    pub tm_isdst: i32,
    pub tm_gmtoff: i64,
    pub tm_zone: usize,
}

/// `_cmsTRANSFORM` / `cmsInterpParams` are opaque here; shims take pointers only.
pub type RawPtr = *mut c_void;

extern "C" {
    // core-context
    pub fn cmsCreateContext(plugin: *mut c_void, user: *mut c_void) -> cmsContext;
    pub fn cmsDupContext(c: cmsContext, user: *mut c_void) -> cmsContext;
    pub fn cmsDeleteContext(c: cmsContext);
    pub fn cmsGetContextUserData(c: cmsContext) -> *mut c_void;
    pub fn cmsSetAlarmCodesTHR(c: cmsContext, codes: *const u16);
    pub fn cmsGetAlarmCodesTHR(c: cmsContext, codes: *mut u16);
    pub fn cmsSetAdaptationStateTHR(c: cmsContext, d: c_double) -> c_double;
    pub fn cmsUnregisterPluginsTHR(c: cmsContext);
    pub fn cmsCreate_sRGBProfile() -> cmsHPROFILE;
    pub fn cmsCloseProfile(h: cmsHPROFILE) -> i32;
    pub fn cmsGetProfileVersion(h: cmsHPROFILE) -> c_double;
    pub fn cmsGetColorSpace(h: cmsHPROFILE) -> u32;
    pub fn cmsGetPCS(h: cmsHPROFILE) -> u32;
    pub fn cmsGetHeaderCreationDateTime(h: cmsHPROFILE, dest: *mut Tm) -> i32;
    pub fn cmsSaveProfileToMem(h: cmsHPROFILE, mem: *mut c_void, needed: *mut u32) -> i32;
    pub fn cmsOpenProfileFromMem(p: *const c_void, n: u32) -> cmsHPROFILE;
    pub fn cmsMD5computeID(h: cmsHPROFILE) -> i32;
    pub fn cmsGetHeaderProfileID(h: cmsHPROFILE, id: *mut u8);

    pub fn cmsBuildParametricToneCurve(
        ctx: cmsContext,
        ty: i32,
        params: *const c_double,
    ) -> *mut cmsToneCurve;
    pub fn cmsBuildGamma(ctx: cmsContext, gamma: c_double) -> *mut cmsToneCurve;
    pub fn cmsEvalToneCurveFloat(c: *const cmsToneCurve, v: c_float) -> c_float;
    pub fn cmsEvalToneCurve16(c: *const cmsToneCurve, v: u16) -> u16;
    pub fn cmsFreeToneCurve(c: *mut cmsToneCurve);

    // test-registry-fixtures (testbed main() preamble, src/cmscnvrt.c intents list)
    pub fn cmsGetEncodedCMMversion() -> i32;
    pub fn cmsGetSupportedIntents(n_max: u32, codes: *mut u32, descs: *mut *mut c_char) -> u32;

    // intents-registry: public API used with contexts that carry plug-in intents, plus profile construction
    // for the cmyk-devicelink check.
    pub fn cmsGetSupportedIntentsTHR(
        ctx: cmsContext,
        n_max: u32,
        codes: *mut u32,
        descs: *mut *mut c_char,
    ) -> u32;
    pub fn cmsCreateProfilePlaceholder(ctx: cmsContext) -> cmsHPROFILE;
    pub fn cmsSetDeviceClass(h: cmsHPROFILE, sig: u32);
    pub fn cmsSetColorSpace(h: cmsHPROFILE, sig: u32);

    // lcms-diff/c/shim_*.c exports of static C functions.
    pub fn ref_UnrollChunkyBytes(info: RawPtr, w_in: *mut u16, accum: *mut u8, stride: u32) -> *mut u8;
    pub fn ref_LinLerp1D(value: *const u16, output: *mut u16, p: *const c_void);
    pub fn ref_Eval1Input(input: *const u16, output: *mut u16, p: *const c_void);
    // xform-ctx-state: PixelSize is exported by lcms-diff/c/shim_pack.c (single definition, shared with pack-helpers)
    pub fn ref_PixelSize(fmt: u32) -> u32;
    // intents-registry: lcms-diff/c/shim_cnvrt.c
    pub fn ref_search_intent(ctx: cmsContext, intent: u32, desc: *mut c_char, cap: u32) -> i32;
    pub fn ref_translate_non_icc_intents(intent: u32) -> u32;
    pub fn ref_color_space_is_compatible(a: u32, b: u32) -> i32;
    pub fn ref_is_cmyk_devicelink(h: cmsHPROFILE) -> i32;
}

/// Safe helper: save a C profile to a byte vector.
#[allow(clippy::not_unsafe_ptr_arg_deref)] // handle validity is the caller's contract (dev-only harness)
pub fn save_profile_to_vec(h: cmsHPROFILE) -> Vec<u8> {
    // SAFETY: standard two-call size/query protocol of cmsSaveProfileToMem.
    unsafe {
        let mut n: u32 = 0;
        assert!(cmsSaveProfileToMem(h, core::ptr::null_mut(), &mut n) != 0);
        let mut v = vec![0u8; n as usize];
        assert!(cmsSaveProfileToMem(h, v.as_mut_ptr().cast(), &mut n) != 0);
        v
    }
}
