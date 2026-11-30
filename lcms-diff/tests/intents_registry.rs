//! Differential tests for the intents-registry unit (`lcms_core::intents::registry`) against the C reference
//! (src/cmscnvrt.c, built through `c/shim_cnvrt.c` for the static helpers).
//!
//! Covered: the built-in table and `cmsGetSupportedIntents` order with and without plug-in intents (including
//! overrides, duplicates and a 300-byte description), `SearchIntent` results for a range of codes,
//! `TranslateNonICCIntents` over all 16-bit codes, `ColorSpaceIsCompatible` over known signatures plus random
//! pairs, and the cmyk-devicelink test on real C profile objects.
#![allow(non_snake_case)]
use core::ffi::{c_char, c_void};
use core::ptr::null_mut;
use std::ffi::CStr;
use std::sync::Arc;

use lcms_core::intents::registry::{
    color_space_is_compatible, is_cmyk_devicelink, search_intent, supported_intents,
    translate_non_icc_intents, IntentRef, DEFAULT_INTENTS,
};
use lcms_core::intents::IntentLinker;
use lcms_core::lut::Pipeline;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig};
use lcms_core::{Context, Plugin, Result};
use lcms_diff::ffi::*;
use proptest::prelude::*;

/// C plug-in header, `cmsPluginBase` (include/lcms2_plugin.h).
#[repr(C)]
struct PluginBase {
    magic: u32,
    expected_version: u32,
    ty: u32,
    next: *mut PluginBase,
}

type CIntentFn = Option<
    unsafe extern "C" fn(
        *mut c_void,
        u32,
        *mut u32,
        *mut *mut c_void,
        *mut i32,
        *mut f64,
        u32,
    ) -> *mut c_void,
>;

/// C `cmsPluginRenderingIntent` (include/lcms2_plugin.h).
#[repr(C)]
struct PluginIntent {
    base: PluginBase,
    intent: u32,
    link: CIntentFn,
    description: [c_char; 256],
}

unsafe extern "C" fn no_link(
    _: *mut c_void,
    _: u32,
    _: *mut u32,
    _: *mut *mut c_void,
    _: *mut i32,
    _: *mut f64,
    _: u32,
) -> *mut c_void {
    null_mut()
}

/// Rust side of a plug-in intent. The link is never called by these tests.
struct NoLink;
impl IntentLinker for NoLink {
    fn link(
        &self,
        _: &Context,
        _: &[u32],
        _: &[&Profile],
        _: &[bool],
        _: &[f64],
        _: u32,
    ) -> Result<Pipeline> {
        unimplemented!("plug-in links are not called by the registry tests")
    }
}

/// A C context created with a chain of rendering-intent plug-ins, registered in the given order.
struct CCtx(cmsContext);
impl Drop for CCtx {
    fn drop(&mut self) {
        // SAFETY: the handle came from cmsCreateContext and is freed exactly once.
        unsafe { cmsDeleteContext(self.0) }
    }
}

fn c_context(plugins: &[(u32, String)]) -> CCtx {
    let mut boxes: Vec<Box<PluginIntent>> = plugins
        .iter()
        .map(|(intent, desc)| {
            let mut b = Box::new(PluginIntent {
                base: PluginBase {
                    magic: 0x6163_7070,
                    expected_version: 2200,
                    ty: 0x696E_7448,
                    next: null_mut(),
                },
                intent: *intent,
                link: Some(no_link),
                description: [0; 256],
            });
            for (d, s) in b.description.iter_mut().zip(desc.bytes().take(255)) {
                *d = s as c_char;
            }
            b
        })
        .collect();
    let ptrs: Vec<*mut PluginIntent> = boxes.iter_mut().map(|b| &mut **b as *mut PluginIntent).collect();
    for i in 0..ptrs.len().saturating_sub(1) {
        // SAFETY: every pointer targets a live boxed plug-in; `base` is the first field (repr(C)).
        let (cur, next) = (ptrs[i], ptrs[i + 1]);
        unsafe { (*cur).base.next = next.cast() };
    }
    let head: *mut c_void = ptrs.first().map_or(null_mut(), |p| p.cast());
    // SAFETY: the chain is valid for the duration of the call; the C side copies every entry.
    let ctx = unsafe { cmsCreateContext(head, null_mut()) };
    assert!(!ctx.is_null(), "cmsCreateContext refused the plug-in chain");
    CCtx(ctx)
}

fn rust_context(plugins: &[(u32, String)]) -> Context {
    let mut c = Context::new();
    for (intent, desc) in plugins {
        c.register(Plugin::RenderingIntent {
            intent: *intent,
            description: desc.clone(),
            link: Arc::new(NoLink),
        })
        .unwrap();
    }
    c
}

/// C: `cmsGetSupportedIntentsTHR` with the two-call protocol.
fn c_supported(ctx: &CCtx) -> Vec<(u32, String)> {
    // SAFETY: the first call only counts; the second writes exactly `n` entries into the arrays.
    unsafe {
        let n = cmsGetSupportedIntentsTHR(ctx.0, 0, null_mut(), null_mut());
        let mut codes = vec![0u32; n as usize];
        let mut descs: Vec<*mut c_char> = vec![null_mut(); n as usize];
        let m = cmsGetSupportedIntentsTHR(ctx.0, n, codes.as_mut_ptr(), descs.as_mut_ptr());
        assert_eq!(m, n);
        codes
            .into_iter()
            .zip(descs)
            .map(|(c, d)| {
                assert!(!d.is_null());
                (c, CStr::from_ptr(d).to_string_lossy().into_owned())
            })
            .collect()
    }
}

/// Compares `SearchIntent` (C, through the shim) with `search_intent` for one code.
fn check_search(c: &CCtx, r: &Context, intent: u32) {
    let mut buf = [0 as c_char; 256];
    // SAFETY: buf has 256 bytes and the shim writes at most cap-1 plus a NUL.
    let code = unsafe { ref_search_intent(c.0, intent, buf.as_mut_ptr(), 256) };
    // SAFETY: the shim NUL-terminates the copy.
    let c_desc = unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned();
    match search_intent(r, intent) {
        None => assert_eq!(code, -2, "intent {intent}: C found something"),
        Some(IntentRef::Plugin(e)) => {
            assert_eq!(code, -1, "intent {intent}: C picked a default");
            assert_eq!(c_desc, e.description, "intent {intent}: description");
        }
        Some(IntentRef::Default(d)) => {
            let k = DEFAULT_INTENTS.iter().position(|x| x.intent == d.intent).unwrap() as i32;
            assert_eq!(code, k, "intent {intent}: default index");
            assert_eq!(c_desc, d.description, "intent {intent}: description");
        }
    }
}

fn check_context(plugins: &[(u32, String)], extra_codes: &[u32]) {
    let c = c_context(plugins);
    let r = rust_context(plugins);
    assert_eq!(supported_intents(&r), c_supported(&c), "supported list");
    for intent in (0..=20u32).chain(extra_codes.iter().copied()).chain([u32::MAX]) {
        check_search(&c, &r, intent);
    }
}

#[test]
fn default_context_matches_c() {
    check_context(&[], &[]);
}

#[test]
fn plugin_overrides_duplicates_and_long_descriptions_match_c() {
    let long: String = "L".repeat(300);
    let plugins = vec![
        (0, "Custom perceptual".to_string()),
        (99, "first".to_string()),
        (99, "second".to_string()),
        (42, long),
        (13, "Overrides K-plane perceptual".to_string()),
    ];
    check_context(&plugins, &[42, 99, 100]);
}

#[test]
fn chain_order_is_reversed_by_prepend_as_in_c() {
    // The C chain is walked head first, and each plug-in is prepended. The newest in the chain wins.
    let plugins = vec![(7, "a".to_string()), (7, "b".to_string()), (7, "c".to_string())];
    let c = c_context(&plugins);
    let names: Vec<String> = c_supported(&c).into_iter().filter(|(k, _)| *k == 7).map(|(_, d)| d).collect();
    assert_eq!(names, ["c", "b", "a"]);
    check_context(&plugins, &[7]);
}

#[test]
fn translate_non_icc_matches_c_for_all_16_bit_codes() {
    for intent in (0..=u16::MAX as u32).chain([u32::MAX]) {
        // SAFETY: plain function of one integer.
        let c = unsafe { ref_translate_non_icc_intents(intent) };
        assert_eq!(translate_non_icc_intents(intent), c, "intent {intent}");
    }
}

const KNOWN_SPACES: [ColorSpaceSig; 24] = [
    ColorSpaceSig::XYZ,
    ColorSpaceSig::LAB,
    ColorSpaceSig::LUV,
    ColorSpaceSig::YCBCR,
    ColorSpaceSig::YXY,
    ColorSpaceSig::RGB,
    ColorSpaceSig::GRAY,
    ColorSpaceSig::HSV,
    ColorSpaceSig::HLS,
    ColorSpaceSig::CMYK,
    ColorSpaceSig::CMY,
    ColorSpaceSig::MCH1,
    ColorSpaceSig::MCH2,
    ColorSpaceSig::MCH3,
    ColorSpaceSig::MCH4,
    ColorSpaceSig::MCH5,
    ColorSpaceSig::COLOR_3,
    ColorSpaceSig::COLOR_4,
    ColorSpaceSig::COLOR_5,
    ColorSpaceSig::COLOR_6,
    ColorSpaceSig::COLOR_7,
    ColorSpaceSig(0),
    ColorSpaceSig(0xFFFF_FFFF),
    ColorSpaceSig(0x2020_2020),
];

#[test]
fn colorspace_compatibility_matches_c_for_all_known_pairs() {
    for a in KNOWN_SPACES {
        for b in KNOWN_SPACES {
            // SAFETY: plain function of two integers.
            let c = unsafe { ref_color_space_is_compatible(a.0, b.0) } != 0;
            assert_eq!(color_space_is_compatible(a, b), c, "{:08x} vs {:08x}", a.0, b.0);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 2000, ..ProptestConfig::default() })]

    #[test]
    fn colorspace_compatibility_matches_c_random(a in any::<u32>(), b in any::<u32>()) {
        // SAFETY: plain function of two integers.
        let c = unsafe { ref_color_space_is_compatible(a, b) } != 0;
        prop_assert_eq!(color_space_is_compatible(ColorSpaceSig(a), ColorSpaceSig(b)), c);
    }

    #[test]
    fn translate_non_icc_matches_c_random(intent in any::<u32>()) {
        // SAFETY: plain function of one integer.
        let c = unsafe { ref_translate_non_icc_intents(intent) };
        prop_assert_eq!(translate_non_icc_intents(intent), c);
    }
}

#[test]
fn cmyk_devicelink_matches_c_on_profile_objects() {
    let classes = [
        ProfileClassSig::INPUT,
        ProfileClassSig::DISPLAY,
        ProfileClassSig::OUTPUT,
        ProfileClassSig::LINK,
        ProfileClassSig::ABSTRACT,
        ProfileClassSig::COLOR_SPACE,
        ProfileClassSig(0),
    ];
    let spaces = [
        ColorSpaceSig::CMYK,
        ColorSpaceSig::RGB,
        ColorSpaceSig::COLOR_4,
        ColorSpaceSig::LAB,
        ColorSpaceSig(0),
    ];
    for class in classes {
        for space in spaces {
            // SAFETY: a placeholder profile owned by this test; closed before the next iteration.
            unsafe {
                let h = cmsCreateProfilePlaceholder(null_mut());
                assert!(!h.is_null());
                cmsSetDeviceClass(h, class.0);
                cmsSetColorSpace(h, space.0);
                let c = ref_is_cmyk_devicelink(h) != 0;
                cmsCloseProfile(h);
                assert_eq!(
                    is_cmyk_devicelink(class, space),
                    c,
                    "class {:08x} space {:08x}",
                    class.0,
                    space.0
                );
            }
        }
    }
}
