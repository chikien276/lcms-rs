//! Native tests of the Rust logic behind the JS glue. Error paths build JS objects, so only success paths and
//! pure helpers are exercised here; the JS glue itself is covered by `tests/js_smoke.mjs`.
use super::*;
use lcms_core::format::{TYPE_Lab_16, TYPE_RGB_16, TYPE_RGB_8, TYPE_RGB_FLT, TYPE_RGBA_8};
use lcms_core::sig::INTENT_PERCEPTUAL;

// Embedded fixtures (Q7): the testbed ICC files.
const TEST1: &[u8] = include_bytes!("../../littlecms/testbed/test1.icc");
const TEST5: &[u8] = include_bytes!("../../littlecms/testbed/test5.icc");
const BAD: &[u8] = include_bytes!("../../littlecms/testbed/bad.icc");

#[test]
fn builtin_profiles() {
    let s = Profile::srgb().unwrap();
    assert_eq!(s.color_space(), "RGB ");
    assert_eq!(s.pcs(), "XYZ ");
    assert_eq!(s.device_class(), "mntr");
    assert!(s.is_matrix_shaper());
    assert!(s.is_intent_supported(INTENT_PERCEPTUAL, 0));
    assert!(s.tags().contains(&"rTRC".to_string()));
    assert_eq!(Profile::lab4(None).unwrap().color_space(), "Lab ");
    assert_eq!(Profile::lab2(None).unwrap().pcs(), "Lab ");
    assert_eq!(Profile::xyz().unwrap().color_space(), "XYZ ");
    assert_eq!(Profile::ok_lab().unwrap().color_space(), "3CLR");
    let g = Profile::gray(vec![0.3457, 0.3585, 1.0], 2.2).unwrap();
    assert_eq!(g.color_space(), "GRAY");
    let rgb = Profile::rgb(
        vec![0.3127, 0.3290, 1.0],
        vec![0.64, 0.33, 0.30, 0.60, 0.15, 0.06],
        vec![2.2, 2.2, 2.2],
    )
    .unwrap();
    assert_eq!(rgb.color_space(), "RGB ");
}

#[test]
fn profile_roundtrip_and_info() {
    let s = Profile::srgb().unwrap();
    let bytes = s.to_bytes().unwrap();
    let back = Profile::from_bytes(&bytes).unwrap();
    assert_eq!(back.to_bytes().unwrap(), bytes);
    assert_eq!(back.info(0, None, None).unwrap(), "sRGB built-in");
    assert!(back.has_tag("wtpt").unwrap());
    assert!(back.version() >= 4.0);
}

#[test]
fn fixtures_load() {
    for f in [TEST1, TEST5] {
        let p = Profile::from_bytes(f).unwrap();
        assert!(!p.tags().is_empty());
    }
    assert!(CoreProfile::open_mem(&ctx(), BAD).is_err());
}

#[test]
fn transform_u8_u16_f32() {
    let s = Profile::srgb().unwrap();
    let lab = Profile::lab4(None).unwrap();
    let x = Transform::create(&s, TYPE_RGB_8.0, &lab, TYPE_Lab_16.0, 1, 0).unwrap_or_else(|_| panic!("create"));
    let mut out = vec![0u16; 6];
    x.run_u16(&[0u16; 6], &mut out, 2).unwrap_err_or_skip();
    // 8-bit to 16-bit Lab through bytes
    let mut ob = vec![0u8; 12];
    x.run_bytes(&[255, 255, 255, 0, 0, 0], &mut ob, 2).unwrap();
    let l0 = u16::from_ne_bytes([ob[0], ob[1]]);
    assert!(l0 > 0xFF00, "white L = {l0}");

    // 16-bit RGB identity-ish round trip
    let rt = Transform::create(&s, TYPE_RGB_16.0, &s, TYPE_RGB_16.0, 1, 0).unwrap_or_else(|_| panic!("create"));
    let input = [0u16, 32768, 65535];
    let mut o = [0u16; 3];
    rt.run_u16(&input, &mut o, 1).unwrap();
    for (a, b) in input.iter().zip(o) {
        assert!((*a as i32 - b as i32).abs() <= 2);
    }
    let mut inp = input;
    let copy = inp;
    let mut buf: Vec<u8> = copy.iter().flat_map(|v| v.to_ne_bytes()).collect();
    rt.run_in_place_bytes(&mut buf, 1).unwrap();
    let _ = &mut inp;

    // float
    let f = Transform::create(&s, TYPE_RGB_FLT.0, &s, TYPE_RGB_FLT.0, 1, 0).unwrap_or_else(|_| panic!("create"));
    let mut fo = [0f32; 3];
    f.run_f32(&[0.25, 0.5, 0.75], &mut fo, 1).unwrap();
    for (a, b) in [0.25f32, 0.5, 0.75].iter().zip(fo) {
        assert!((a - b).abs() < 1e-4);
    }
}

trait SkipErr {
    fn unwrap_err_or_skip(self);
}
impl<T> SkipErr for CoreResult<T> {
    /// A wrong-format call must be rejected, not panic.
    fn unwrap_err_or_skip(self) {
        assert!(self.is_err());
    }
}

#[test]
fn buffer_validation() {
    let s = Profile::srgb().unwrap();
    let x = Transform::create(&s, TYPE_RGB_8.0, &s, TYPE_RGBA_8.0, 1, 0).unwrap_or_else(|_| panic!("create"));
    assert_eq!(pixel_bytes(TYPE_RGBA_8), 4);
    assert!(x.run_u8(&[0; 5], &mut [0; 8], 2).is_err());
    assert!(x.run_u8(&[0; 6], &mut [0; 7], 2).is_err());
    assert!(x.run_u8(&[0; 6], &mut [0; 8], 2).is_ok());
    assert!(x.run_u16(&[0; 6], &mut [0; 8], 2).is_err(), "format is 8-bit");
    assert!(x.run_in_place_bytes(&mut [0; 8], 2).is_err(), "pixel sizes differ");
}

#[test]
fn device_link_and_multi() {
    let s = Profile::srgb().unwrap();
    let lab = Profile::lab4(None).unwrap();
    let mut x = Transform::create(&s, TYPE_RGB_16.0, &lab, TYPE_Lab_16.0, 1, 0).unwrap_or_else(|_| panic!("create"));
    let dl = x.to_device_link(4.4, 0).unwrap_or_else(|_| panic!("devicelink"));
    assert_eq!(dl.device_class(), "link");
    let m = Transform::multi(vec![s.clone(), lab.clone(), s.clone()], TYPE_RGB_8.0, TYPE_RGB_8.0, 1, 0).unwrap_or_else(|_| panic!("multi"));
    let mut o = [0u8; 3];
    m.run_u8(&[10, 128, 250], &mut o, 1).unwrap();
    assert!((o[1] as i32 - 128).abs() <= 1);
}

#[test]
fn postscript_and_detect() {
    let s = Profile::srgb().unwrap();
    let csa = ps_text(&s.inner, false, 0, 0).unwrap();
    assert!(csa.contains("/CIEBasedABC") || csa.contains("CIEBased"));
    let crd = ps_text(&s.inner, true, 0, 0).unwrap();
    assert!(crd.contains("/ColorRenderingType") || crd.contains("CRD"));
    assert!(s.detect_black_point(1, 0).is_some());
    let g = s.detect_rgb_gamma(0.1);
    assert!(g > 1.5 && g < 2.6, "gamma {g}");
}

#[test]
fn it8_roundtrip() {
    let mut t = It8::new();
    t.set_property("ORIGINATOR", "lcms-wasm").unwrap_or_else(|_| panic!("prop"));
    t.set_property_number("NUMBER_OF_FIELDS", 2.0).unwrap_or_else(|_| panic!());
    t.set_property_number("NUMBER_OF_SETS", 1.0).unwrap_or_else(|_| panic!());
    t.set_data_format(0, "SAMPLE_ID").unwrap_or_else(|_| panic!());
    t.set_data_format(1, "RGB_R").unwrap_or_else(|_| panic!());
    t.set_data(0, 0, "P1").unwrap_or_else(|_| panic!());
    t.set_number(0, 1, 12.5).unwrap_or_else(|_| panic!());
    let bytes = t.to_bytes().unwrap_or_else(|_| panic!("save"));
    let p = It8::parse(&bytes).unwrap_or_else(|_| panic!("parse"));
    assert_eq!(p.property("ORIGINATOR").as_deref(), Some("lcms-wasm"));
    assert_eq!(p.get_data(0, 0).as_deref(), Some("P1"));
    assert_eq!(p.get_number(0, 1), 12.5);
    assert_eq!(p.data_formats(), vec!["SAMPLE_ID", "RGB_R"]);
    assert_eq!(p.sheet_type(), "CGATS.17");
}

#[test]
fn cam02_and_delta() {
    let c = Cam02::new(vec![0.9505, 1.0, 1.089], 20.0, 4.0, 1, -1.0).unwrap_or_else(|_| panic!());
    let jch = c.forward(vec![0.2, 0.3, 0.1]).unwrap_or_else(|_| panic!());
    let xyz = c.reverse(jch).unwrap_or_else(|_| panic!());
    assert!((xyz[0] - 0.2).abs() < 1e-6 && (xyz[2] - 0.1).abs() < 1e-6);
    let d = delta_e(vec![50.0, 0.0, 0.0], vec![50.0, 3.0, 4.0]).unwrap_or_else(|_| panic!());
    assert_eq!(d, 5.0);
    assert!(delta_e2000(vec![50.0, 2.6, -79.8], vec![50.0, 0.0, -82.7], 1.0, 1.0, 1.0).unwrap_or_else(|_| panic!()) > 1.0);
}

#[test]
fn helpers() {
    assert_eq!(fourcc(0x52474220), "RGB ");
    assert_eq!(parse_fourcc("RGB ").unwrap(), 0x52474220);
    assert!(parse_fourcc("RGB").is_err());
    assert!(xyy(&[0.3, 0.3]).is_err());
    assert!(consts::pixel_format_consts().iter().any(|(k, v)| *k == "TYPE_RGB_8" && *v == TYPE_RGB_8.0));
    let now = JsDateClock.now_utc();
    assert_eq!(now.year, 0);
}
