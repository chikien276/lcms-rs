//! Differential tests for lcms_core::cgats::cube (unit cgats-cube) against `cmsCreateDeviceLinkFromCubeFile`.
//! The C function takes a file name, so each case is written to a temp file. The two profiles are compared by
//! their header fields, the description, and the AToB0 pipeline evaluated in float on a grid (bit-exact).
use core::ffi::{c_char, c_void};
use std::ffi::CString;
use std::sync::Mutex;

use lcms_core::cgats::cube::create_device_link_from_cube;
use lcms_core::cgats::types::{InputSource, It8};
use lcms_core::context::Context;
use lcms_core::error::ErrorCode;
use lcms_core::lut::{Pipeline, StageLoc};
use lcms_core::named::Mlu;
use lcms_core::sig::TagSig;
use lcms_core::tagtypes::TagValue;
use lcms_diff as _;
use proptest::prelude::*;

type H = *mut c_void;

extern "C" {
    fn cmsCreateDeviceLinkFromCubeFile(name: *const c_char) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsReadTag(h: H, sig: u32) -> *const c_void;
    fn cmsGetProfileVersion(h: H) -> f64;
    fn cmsGetColorSpace(h: H) -> u32;
    fn cmsGetPCS(h: H) -> u32;
    fn cmsGetDeviceClass(h: H) -> u32;
    fn cmsGetHeaderRenderingIntent(h: H) -> u32;
    fn cmsMLUgetASCII(mlu: *const c_void, lang: *const c_char, cty: *const c_char, buf: *mut c_char, n: u32) -> u32;
    fn cmsPipelineEvalFloat(i: *const f32, o: *mut f32, p: *const c_void);
    fn cmsPipelineStageCount(p: *const c_void) -> u32;
}

static LOCK: Mutex<()> = Mutex::new(());

fn grid() -> Vec<[f32; 3]> {
    let v = [0.0f32, 0.1, 0.25, 0.5, 0.77, 0.9, 1.0];
    let mut g = Vec::new();
    for &a in &v {
        for &b in &v {
            for &c in &v {
                g.push([a, b, c]);
            }
        }
    }
    g
}

fn compare(data: &[u8]) {
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let path = std::env::temp_dir().join(format!(
        "lcms_cube_{}_{}.cube",
        std::process::id(),
        N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    std::fs::write(&path, data).unwrap();
    let cpath = CString::new(path.to_str().unwrap()).unwrap();
    // SAFETY: valid C string, handle checked below.
    let c = unsafe { cmsCreateDeviceLinkFromCubeFile(cpath.as_ptr()) };
    let _ = std::fs::remove_file(&path);
    // Parse side, independent of the tag writers.
    let ctx = Context::new();
    let mut it8 = It8::new(&ctx);
    it8.is_cube = true;
    it8.file_stack[0].source = InputSource::Memory { buf: data.split(|&b| b == 0).next().unwrap().to_vec(), pos: 0 };
    let parts = it8.parse_cube();
    assert_eq!(c.is_null(), parts.is_none(), "accept/reject mismatch for {:?}", String::from_utf8_lossy(data));
    if c.is_null() {
        assert!(create_device_link_from_cube(&ctx, data).is_err());
        return;
    }
    let parts = parts.unwrap();
    let mut pipe = Pipeline::new(3, 3).unwrap();
    if let Some(s) = parts.shaper {
        pipe.insert_stage(StageLoc::Begin, s).unwrap();
    }
    if let Some(s) = parts.clut {
        pipe.insert_stage(StageLoc::End, s).unwrap();
    }
    // SAFETY: c is a valid profile; all pointers come from the C library or local buffers.
    unsafe {
        let nolang = [0 as c_char; 3];
        let mlu = cmsReadTag(c, TagSig::PROFILE_DESCRIPTION.0);
        let mut buf = [0 as c_char; 2048];
        let n = cmsMLUgetASCII(mlu, nolang.as_ptr(), nolang.as_ptr(), buf.as_mut_ptr(), 2048);
        let cdesc: Vec<u8> = buf[..n.saturating_sub(1) as usize].iter().map(|&b| b as u8).collect();
        let mut m = Mlu::alloc(1);
        assert!(m.set_utf8(b"", b"", &parts.title));
        let mut b = [0u8; 2048];
        let k = m.get_ascii(b"", b"", Some(&mut b));
        assert_eq!(&b[..(k as usize).saturating_sub(1)], &cdesc[..]);

        let cp = cmsReadTag(c, TagSig::A_TO_B0.0);
        assert!(!cp.is_null());
        assert_eq!(cmsPipelineStageCount(cp) as usize, pipe.stages().len());
        for p in grid() {
            let mut co = [0f32; 3];
            cmsPipelineEvalFloat(p.as_ptr(), co.as_mut_ptr(), cp);
            let mut ro = [0f32; 3];
            pipe.eval_f32(&p, &mut ro);
            for k in 0..3 {
                assert_eq!(co[k].to_bits(), ro[k].to_bits(), "{:?} ch {}: {} vs {}", p, k, co[k], ro[k]);
            }
        }

        // Full profile: needs the mAB tag writer (types-lut-atob-btoa). Until it is registered the write
        // fails with UnknownExtension and only the parse-side comparison above applies.
        match create_device_link_from_cube(&ctx, data) {
            Ok(r) => {
                assert_eq!(cmsGetProfileVersion(c), r.version());
                assert_eq!(cmsGetColorSpace(c), r.color_space().0);
                assert_eq!(cmsGetPCS(c), r.pcs().0);
                assert_eq!(cmsGetDeviceClass(c), r.device_class().0);
                assert_eq!(cmsGetHeaderRenderingIntent(c), r.header_rendering_intent());
                let rp = r.read_tag(TagSig::A_TO_B0).unwrap().unwrap();
                let TagValue::Lut(rl) = &*rp else { panic!("AToB0 is not a pipeline") };
                for p in grid() {
                    let mut co = [0f32; 3];
                    cmsPipelineEvalFloat(p.as_ptr(), co.as_mut_ptr(), cp);
                    let mut ro = [0f32; 3];
                    rl.eval_f32(&p, &mut ro);
                    for k in 0..3 {
                        assert_eq!(co[k].to_bits(), ro[k].to_bits());
                    }
                }
            }
            Err(e) => assert_eq!(e.code, ErrorCode::UnknownExtension, "{e:?}"),
        }
        cmsCloseProfile(c);
    }
}

fn lut3d(size: usize, hdr: &str, f: impl Fn(usize, usize, usize) -> [f64; 3], crlf: bool) -> Vec<u8> {
    let nl = if crlf { "\r\n" } else { "\n" };
    let mut s = format!("{hdr}LUT_3D_SIZE {size}{nl}");
    for b in 0..size {
        for g in 0..size {
            for r in 0..size {
                let v = f(r, g, b);
                s += &format!("{} {} {}{nl}", v[0], v[1], v[2]);
            }
        }
    }
    s.into_bytes()
}

fn ident(n: usize) -> impl Fn(usize, usize, usize) -> [f64; 3] {
    move |r, g, b| {
        let d = (n - 1) as f64;
        [r as f64 / d, g as f64 / d, b as f64 / d]
    }
}

#[test]
fn lut3d_sizes() {
    for n in [2usize, 3, 5, 17, 33] {
        compare(&lut3d(n, "", ident(n), false));
        compare(&lut3d(n, "TITLE \"Hello cube\"\n", |r, g, b| {
            let d = (n - 1) as f64;
            [(r as f64 / d).powf(0.8), (g as f64 / d) * 0.5, 1.0 - b as f64 / d]
        }, true));
    }
}

#[test]
fn lut3d_65() {
    compare(&lut3d(65, "# comment\nTITLE \"big\"\n", ident(65), false));
}

#[test]
fn lut1d_and_both() {
    let mut s = String::from("TITLE \"shaper\"\nLUT_1D_SIZE 4\n");
    s += "0.0 0.0 0.0\n0.2 0.3 0.4\n0.6 0.7 0.8\n1 1 1\n";
    compare(s.as_bytes());
    let mut s = String::from("LUT_1D_SIZE 3\nLUT_3D_SIZE 2\n");
    s += "0 0 0\n0.5 0.6 0.7\n1 1 1\n";
    for b in 0..2 {
        for g in 0..2 {
            for r in 0..2 {
                s += &format!("{} {} {}\n", r, g * 1, b);
            }
        }
    }
    compare(s.as_bytes());
}

#[test]
fn domain_variants() {
    compare(&lut3d(2, "DOMAIN_MIN -1 -1 -1\nDOMAIN_MAX 2 2 2\n", |r, g, b| [r as f64, g as f64, b as f64], false));
    compare(&lut3d(2, "DOMAIN_MIN 0 0.1 0.2\nDOMAIN_MAX 1.5 1.0 3e0\n", |r, g, b| [r as f64, g as f64, b as f64], false));
    // max == min: division by zero gives inf / NaN, narrowed to f32 on both sides
    compare(&lut3d(2, "DOMAIN_MIN 1 0 0\nDOMAIN_MAX 1 1 1\n", |r, g, b| [r as f64, g as f64, b as f64], false));
}

#[test]
fn title_variants() {
    compare(&lut3d(2, "TITLE \"caf\u{e9} \u{4e2d}\u{6587}\"\n", ident(2), false));
    let long = "x".repeat(900);
    compare(&lut3d(2, &format!("TITLE \"{long}\"\n"), ident(2), false));
    compare(&lut3d(2, "TITLE \"\"\n", ident(2), false));
}

#[test]
fn ranges_and_errors() {
    compare(&lut3d(2, "LUT_3D_INPUT_RANGE 0.0 1.0\n", ident(2), false));
    compare(&lut3d(2, "LUT_1D_INPUT_RANGE 0 1\n", ident(2), false));
    compare(&lut3d(2, "LUT_3D_INPUT_RANGE 0.0 2.0\n", ident(2), false));
    compare(&lut3d(2, "LUT_IN_VIDEO_RANGE 0 1\n", ident(2), false));
    compare(&lut3d(2, "LUT_OUT_VIDEO_RANGE 0 1\n", ident(2), false));
    compare(b"LUT_3D_SIZE 1\n0 0 0\n");
    compare(b"LUT_3D_SIZE 66\n0 0 0\n");
    compare(b"LUT_1D_SIZE 1\n0 0 0\n");
    compare(b"LUT_1D_SIZE 65537\n0 0 0\n");
    compare(b"LUT_1D_SIZE 2.5\n");
    compare(b"TITLE 5\n");
    compare(b"DOMAIN_MIN 0 0\n");
    compare(b"BOGUS 1\n");
    compare(b"0 0 0\n");
    compare(b"");
    compare(b"\n\n# only comment\n");
    compare(b"TITLE \"only title\"\n");
    compare(b"LUT_3D_SIZE 2\n0 0 0\n1 1 1\n");
    compare(b"LUT_3D_SIZE 2\n0 0 0 1\n");
    let mut extra = lut3d(2, "", ident(2), false);
    extra.extend_from_slice(b"7 7 7\n");
    compare(&extra);
    let mut nol = lut3d(2, "", ident(2), false);
    nol.pop();
    compare(&nol);
    compare(b"LUT_1D_SIZE 2\n0 0 0\n1 1 1\nTITLE \"x\"\n");
    compare(b"LUT_3D_SIZE 2 3\n");
    compare(b"@ weird \x01 chars\n");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]
    #[test]
    fn random_3d(n in 2usize..6, vals in proptest::collection::vec(-2.0f64..3.0, 375), dmin in -1.0f64..0.5, dmax in 0.6f64..4.0, title in "[ -~]{0,40}") {
        let hdr = format!("TITLE \"{}\"\nDOMAIN_MIN {} {} {}\nDOMAIN_MAX {} {} {}\n",
            title.replace('"', ""), dmin, dmin, dmin, dmax, dmax, dmax);
        let data = lut3d(n, &hdr, |r, g, b| {
            let i = ((b * n + g) * n + r) * 3;
            [vals[i % 375], vals[(i + 1) % 375], vals[(i + 2) % 375]]
        }, false);
        compare(&data);
    }
}
