//! wasm32 tests of the JS API, run under node by `wasm-bindgen-test-runner`:
//!
//! ```text
//! CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUNNER=wasm-bindgen-test-runner \
//!     cargo test -p lcms-wasm --target wasm32-unknown-unknown --release
//! ```
//!
//! `golden_cases_match_c` ties the wasm output to the C library through the hashes in `support/golden.rs`
//! (which `lcms-diff/tests/wasm_golden.rs` checks natively against C). The other tests cover the JS glue,
//! including the error paths that only exist as JS objects.
#![cfg(target_arch = "wasm32")]

use js_sys::Reflect;
use wasm_bindgen::JsCast;
use lcms_core::format::{TYPE_Lab_16, TYPE_RGB_16, TYPE_RGB_FLT};
use lcms_wasm::{It8, Profile, Transform};
use wasm_bindgen::JsValue;
use wasm_bindgen_test::wasm_bindgen_test;

include!("support/golden.rs");

/// C: `cmsInfoDescription`.
const INFO_DESCRIPTION: u32 = 0;
const INTENT_RELATIVE_COLORIMETRIC: u32 = 1;

fn prop(v: &JsValue, key: &str) -> JsValue {
    Reflect::get(v, &JsValue::from_str(key)).expect("property read")
}

/// The thrown value is a JS `Error` named `LcmsError` with a numeric `code`.
fn assert_lcms_error(e: &JsValue) {
    assert!(e.is_instance_of::<js_sys::Error>(), "not an Error: {e:?}");
    assert_eq!(prop(e, "name").as_string().as_deref(), Some("LcmsError"));
    assert!(prop(e, "code").as_f64().is_some(), "code is not a number");
}

#[wasm_bindgen_test]
fn golden_cases_match_c() {
    assert_eq!(GOLDEN_CASES.len(), GOLDEN.len());
    for (case, (name, expected)) in GOLDEN_CASES.iter().zip(GOLDEN) {
        assert_eq!(case.name, *name);
        let got = golden_fnv64(&golden_rust_output(case));
        assert_eq!(got, *expected, "{name}: wasm output hash {got:#018x} differs from the C-checked golden value");
    }
}

#[wasm_bindgen_test]
fn constants_are_frozen() {
    let c = lcms_wasm::constants();
    assert!(js_sys::Object::is_frozen(&c.into()));
}

#[wasm_bindgen_test]
fn srgb_round_trips_through_bytes() {
    let srgb = Profile::srgb().ok().unwrap();
    assert_eq!(srgb.color_space(), "RGB ");
    let bytes = srgb.to_bytes().ok().unwrap();
    let back = Profile::from_bytes(&bytes).ok().unwrap();
    assert_eq!(back.info(INFO_DESCRIPTION, None, None).ok().unwrap(), "sRGB built-in");
}

#[wasm_bindgen_test]
fn rgb16_to_lab16_white_and_black() {
    let (srgb, lab) = (Profile::srgb().ok().unwrap(), Profile::lab4(None).ok().unwrap());
    let x = Transform::create(&srgb, TYPE_RGB_16.0, &lab, TYPE_Lab_16.0, INTENT_RELATIVE_COLORIMETRIC, 0).ok().unwrap();
    let input = [65535u16, 65535, 65535, 0, 0, 0];
    let mut out = [0u16; 6];
    x.apply_u16(&input, &mut out, 2).ok().unwrap();
    assert!(out[0] > 65000 && out[3] < 100, "L* white/black: {out:?}");
}

#[wasm_bindgen_test]
fn float_identity_in_place() {
    let srgb = Profile::srgb().ok().unwrap();
    let x = Transform::create(&srgb, TYPE_RGB_FLT.0, &srgb, TYPE_RGB_FLT.0, INTENT_RELATIVE_COLORIMETRIC, 0).ok().unwrap();
    let buf = js_sys::Float32Array::from(&[0.2f32, 0.4, 0.6][..]);
    x.apply_in_place(&buf, 1).ok().unwrap();
    assert!((buf.get_index(1) - 0.4).abs() < 1e-3);
}

#[wasm_bindgen_test]
fn bad_profile_throws_lcms_error() {
    let e = Profile::from_bytes(&[0u8; 10]).err().expect("10 bytes is not a profile");
    assert_lcms_error(&e);
}

#[wasm_bindgen_test]
fn short_input_buffer_throws_lcms_error() {
    let (srgb, lab) = (Profile::srgb().ok().unwrap(), Profile::lab4(None).ok().unwrap());
    let x = Transform::create(&srgb, TYPE_RGB_16.0, &lab, TYPE_Lab_16.0, INTENT_RELATIVE_COLORIMETRIC, 0).ok().unwrap();
    let mut out = [0u16; 6];
    let e = x.apply_u16(&[0u16; 3], &mut out, 2).err().expect("3 samples cannot hold 2 RGB pixels");
    assert_lcms_error(&e);
}

#[wasm_bindgen_test]
fn it8_properties() {
    let mut it8 = It8::new();
    it8.set_property("ORIGINATOR", "wasm").ok().unwrap();
    assert_eq!(it8.property("ORIGINATOR").as_deref(), Some("wasm"));
}

#[wasm_bindgen_test]
fn delta_e_and_postscript() {
    assert_eq!(lcms_wasm::delta_e(vec![50.0, 0.0, 0.0], vec![50.0, 3.0, 4.0]).ok().unwrap(), 5.0);
    let srgb = Profile::srgb().ok().unwrap();
    assert!(srgb.postscript_csa(0, 0).ok().unwrap().len() > 100);
}
