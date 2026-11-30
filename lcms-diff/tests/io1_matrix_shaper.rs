//! Differential tests for src/cmsio1.c, unit io1-matrix-shaper: the static `BuildGrayInputMatrixPipeline`,
//! `BuildRGBInputMatrixShaper`, `BuildGrayOutputPipeline`, `BuildRGBOutputMatrixShaper` (through c/shim_io1_info.c).
//!
//! Profiles are built on the Rust side (placeholder plus tags), saved to bytes and opened by both libraries. The
//! resulting pipelines are compared by NULL-ness, stage count and types, channels, matrix bits, curve tables and
//! 16 bit / float evaluation, all bit for bit.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::iccio::matsh;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, StageData};
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, ProfileClassSig, TagSig};
use lcms_core::tagtypes::TagValue;
use lcms_core::types::{CieXyz, DateTime};
use lcms_diff as _;
use proptest::prelude::*;

type H = *mut c_void;

#[repr(C)]
struct MatData {
    double: *const f64,
    offset: *const f64,
}

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsPipelineFree(p: H);
    fn cmsPipelineStageCount(p: H) -> u32;
    fn cmsPipelineGetPtrToFirstStage(p: H) -> H;
    fn cmsStageNext(s: H) -> H;
    fn cmsStageType(s: H) -> u32;
    fn cmsStageInputChannels(s: H) -> u32;
    fn cmsStageOutputChannels(s: H) -> u32;
    fn cmsStageData(s: H) -> *const c_void;
    fn _cmsStageGetPtrToCurveSet(s: H) -> *const H;
    fn cmsGetToneCurveEstimatedTable(c: H) -> *const u16;
    fn cmsGetToneCurveEstimatedTableEntries(c: H) -> u32;
    fn cmsPipelineEval16(i: *const u16, o: *mut u16, p: H);
    fn cmsPipelineEvalFloat(i: *const f32, o: *mut f32, p: H);
    fn ref_BuildGrayInputMatrixPipeline(h: H) -> H;
    fn ref_BuildRGBInputMatrixShaper(h: H) -> H;
    fn ref_BuildGrayOutputPipeline(h: H) -> H;
    fn ref_BuildRGBOutputMatrixShaper(h: H) -> H;
}

#[derive(Clone, Debug)]
enum Curve {
    Gamma(f64),
    Table(Vec<u16>),
    Param(i32, Vec<f64>),
}

fn mk_curve(c: &Curve) -> ToneCurve {
    let ctx = Context::new();
    match c {
        Curve::Gamma(g) => ToneCurve::build_gamma(&ctx, *g).unwrap(),
        Curve::Table(t) => ToneCurve::build_tabulated16(&ctx, t).unwrap(),
        Curve::Param(ty, p) => ToneCurve::build_parametric(&ctx, *ty, p).unwrap(),
    }
}

#[derive(Clone, Debug)]
struct Spec {
    lab_pcs: bool,
    gray: bool,
    colorants: [[f64; 3]; 3],
    curves: [Option<Curve>; 3],
    gray_curve: Option<Curve>,
}

fn curve_strat() -> impl Strategy<Value = Curve> {
    prop_oneof![
        (0.2f64..4.0).prop_map(Curve::Gamma),
        proptest::collection::vec(any::<u16>(), 2..40).prop_map(Curve::Table),
        proptest::collection::vec(any::<u16>(), 2..40).prop_map(|mut v| {
            v.sort();
            Curve::Table(v)
        }),
        (0.3f64..3.5, 0.5f64..1.5, 0.0f64..0.2).prop_map(|(g, a, b)| Curve::Param(2, vec![g, a, b])),
        (0.3f64..3.5, 0.5f64..1.5, 0.0f64..0.2, 0.0f64..0.2, 0.01f64..0.1).prop_map(|(g, a, b, c, d)| Curve::Param(4, vec![g, a, b, c, d])),
    ]
}

fn spec_strat() -> impl Strategy<Value = Spec> {
    let xyz = proptest::array::uniform3(0.0f64..1.9);
    (
        any::<bool>(),
        any::<bool>(),
        proptest::array::uniform3(xyz),
        0u8..6,
        proptest::array::uniform3(proptest::option::weighted(0.92, curve_strat())),
        proptest::option::weighted(0.92, curve_strat()),
    )
        .prop_map(|(lab_pcs, gray, mut colorants, sing, curves, gray_curve)| {
            if sing == 0 {
                colorants[1] = colorants[0]; // singular
            }
            Spec { lab_pcs, gray, colorants, curves, gray_curve }
        })
}

fn build_bytes(s: &Spec) -> Vec<u8> {
    let ctx = Context::new();
    let mut p = Profile::placeholder_with_clock(&ctx, &FixedClock(DateTime::default()));
    p.set_version(4.3);
    p.set_device_class(ProfileClassSig::DISPLAY);
    p.set_color_space(if s.gray { ColorSpaceSig::GRAY } else { ColorSpaceSig::RGB });
    p.set_pcs(if s.lab_pcs { ColorSpaceSig::LAB } else { ColorSpaceSig::XYZ });
    if s.gray {
        if let Some(c) = &s.gray_curve {
            p.write_tag(TagSig::GRAY_TRC, Some(TagValue::Curve(mk_curve(c)))).unwrap();
        }
    } else {
        let sigs = [TagSig::RED_COLORANT, TagSig::GREEN_COLORANT, TagSig::BLUE_COLORANT];
        for (i, sg) in sigs.iter().enumerate() {
            let c = s.colorants[i];
            p.write_tag(*sg, Some(TagValue::Xyz(CieXyz { X: c[0], Y: c[1], Z: c[2] }))).unwrap();
        }
        let sigs = [TagSig::RED_TRC, TagSig::GREEN_TRC, TagSig::BLUE_TRC];
        for (i, sg) in sigs.iter().enumerate() {
            if let Some(c) = &s.curves[i] {
                p.write_tag(*sg, Some(TagValue::Curve(mk_curve(c)))).unwrap();
            }
        }
    }
    p.save_to_vec(&FixedClock(DateTime::default())).unwrap()
}

/// Compare a Rust pipeline with a C pipeline (both Option / NULL).
fn compare(name: &str, r: Option<Pipeline>, c: H, seed: u64) -> Result<(), TestCaseError> {
    if c.is_null() {
        prop_assert!(r.is_none(), "{name}: C NULL but Rust built a pipeline");
        return Ok(());
    }
    prop_assert!(r.is_some(), "{name}: Rust None but C built a pipeline");
    let r = r.unwrap();
    unsafe {
        prop_assert_eq!(r.stage_count(), cmsPipelineStageCount(c), "{}: stage count", name);
        let mut s = cmsPipelineGetPtrToFirstStage(c);
        for st in r.stages() {
            prop_assert!(!s.is_null());
            prop_assert_eq!(st.stage_type().0, cmsStageType(s), "{}: stage type", name);
            prop_assert_eq!(st.input_channels(), cmsStageInputChannels(s));
            prop_assert_eq!(st.output_channels(), cmsStageOutputChannels(s));
            match st.data() {
                StageData::Matrix { coeffs, offset } => {
                    let d = &*(cmsStageData(s) as *const MatData);
                    let n = (st.input_channels() * st.output_channels()) as usize;
                    let cc = core::slice::from_raw_parts(d.double, n);
                    lcms_diff::cmp::bits_eq(&coeffs[..], cc).map_err(TestCaseError::fail)?;
                    prop_assert!(offset.is_none() && d.offset.is_null());
                }
                StageData::Curves(cs) => {
                    let set = _cmsStageGetPtrToCurveSet(s);
                    for (i, cv) in cs.iter().enumerate() {
                        let ch = *set.add(i);
                        let n = cmsGetToneCurveEstimatedTableEntries(ch) as usize;
                        let t = core::slice::from_raw_parts(cmsGetToneCurveEstimatedTable(ch), n);
                        lcms_diff::cmp::bits_eq(cv.table16(), t).map_err(TestCaseError::fail)?;
                    }
                }
                _ => {}
            }
            s = cmsStageNext(s);
        }
        prop_assert!(s.is_null());

        // 16 bit evaluation: corners plus pseudo-random points
        let nin = r.input_channels() as usize;
        let nout = r.output_channels() as usize;
        let mut x = seed | 1;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for k in 0..300u32 {
            let mut inp = [0u16; 3];
            for (i, v) in inp.iter_mut().enumerate().take(nin) {
                *v = match k {
                    0 => 0,
                    1 => 0xFFFF,
                    2 => 0x8080,
                    _ if k < 10 => if (k >> i) & 1 == 1 { 0xFFFF } else { 0 },
                    _ => next() as u16,
                };
            }
            let mut ro = [0u16; 3];
            let mut co = [0u16; 3];
            r.eval16(&inp[..nin], &mut ro[..nout]);
            cmsPipelineEval16(inp.as_ptr(), co.as_mut_ptr(), c);
            lcms_diff::cmp::bits_eq(&ro[..nout], &co[..nout]).map_err(|e| TestCaseError::fail(format!("{name} eval16 {inp:?}: {e}")))?;

            let mut fi = [0f32; 3];
            for v in fi.iter_mut().take(nin) {
                *v = (next() % 20000) as f32 / 10000.0 - 0.2;
            }
            let mut rf = [0f32; 3];
            let mut cf = [0f32; 3];
            r.eval_f32(&fi[..nin], &mut rf[..nout]);
            cmsPipelineEvalFloat(fi.as_ptr(), cf.as_mut_ptr(), c);
            lcms_diff::cmp::bits_eq(&rf[..nout], &cf[..nout]).map_err(|e| TestCaseError::fail(format!("{name} evalf {fi:?}: {e}")))?;
        }
        cmsPipelineFree(c);
    }
    Ok(())
}

fn run(s: &Spec, seed: u64) -> Result<(), TestCaseError> {
    let bytes = build_bytes(s);
    let rp = Profile::open_mem(&Context::new(), &bytes).unwrap();
    let h = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), bytes.as_ptr(), bytes.len() as u32) };
    prop_assert!(!h.is_null());
    unsafe {
        if s.gray {
            compare("gray_in", matsh::build_gray_input_matrix_pipeline(&rp), ref_BuildGrayInputMatrixPipeline(h), seed)?;
            compare("gray_out", matsh::build_gray_output_pipeline(&rp), ref_BuildGrayOutputPipeline(h), seed)?;
        } else {
            compare("rgb_in", matsh::build_rgb_input_matrix_shaper(&rp), ref_BuildRGBInputMatrixShaper(h), seed)?;
            compare("rgb_out", matsh::build_rgb_output_matrix_shaper(&rp), ref_BuildRGBOutputMatrixShaper(h), seed)?;
        }
        cmsCloseProfile(h);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(3000))]
    #[test]
    fn builders_match_c(s in spec_strat(), seed in any::<u64>()) {
        run(&s, seed)?;
    }
}

fn srgb_like(lab: bool, gray: bool) -> Spec {
    Spec {
        lab_pcs: lab,
        gray,
        colorants: [[0.4360, 0.2225, 0.0139], [0.3851, 0.7169, 0.0971], [0.1431, 0.0606, 0.7141]],
        curves: [Some(Curve::Gamma(2.2)), Some(Curve::Gamma(2.2)), Some(Curve::Gamma(2.2))],
        gray_curve: Some(Curve::Param(4, vec![2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045])),
    }
}

#[test]
fn typical_profiles() {
    for lab in [false, true] {
        for gray in [false, true] {
            run(&srgb_like(lab, gray), 12345).unwrap();
        }
    }
}

#[test]
fn missing_tags_give_none() {
    let mut s = srgb_like(false, false);
    s.curves[1] = None;
    run(&s, 1).unwrap();
    let mut s = srgb_like(false, true);
    s.gray_curve = None;
    run(&s, 1).unwrap();
}

#[test]
fn singular_matrix_output_is_none() {
    let mut s = srgb_like(false, false);
    s.colorants[2] = s.colorants[0];
    run(&s, 1).unwrap();
    let ctx = Context::new();
    let bytes = build_bytes(&s);
    let p = Profile::open_mem(&ctx, &bytes).unwrap();
    assert!(matsh::build_rgb_output_matrix_shaper(&p).is_none());
    assert!(matsh::build_rgb_input_matrix_shaper(&p).is_some());
}
