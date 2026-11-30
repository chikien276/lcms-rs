//! Differential tests for src/cmsio1.c, unit io1-lut-readers: `_cmsReadInputLUT`, `_cmsReadOutputLUT`,
//! `_cmsReadDevicelinkLUT`, the static float readers and `ChangeInterpolationToTrilinear` (c/shim_io1_info.c).
//!
//! Profiles are built on the Rust side (placeholder plus random LUT tags), saved and opened by both libraries.
//! Pipelines are compared by NULL-ness, stage types/channels, matrix/curve bits and 16 bit / float evaluation.
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::gamma::ToneCurve;
use lcms_core::iccio::luts;
use lcms_core::io::FixedClock;
use lcms_core::lut::{Pipeline, Stage, StageData, StageLoc};
use lcms_core::named::NamedColorList;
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
    fn cmsPipelineInputChannels(p: H) -> u32;
    fn cmsPipelineOutputChannels(p: H) -> u32;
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
    fn _cmsReadInputLUT(h: H, intent: u32) -> H;
    fn _cmsReadOutputLUT(h: H, intent: u32) -> H;
    fn _cmsReadDevicelinkLUT(h: H, intent: u32) -> H;
    fn ref_ReadFloatInputTag(h: H, t: u32) -> H;
    fn ref_ReadFloatOutputTag(h: H, t: u32) -> H;
    fn ref_ReadFloatDevicelinkTag(h: H, t: u32) -> H;
    fn ref_ChangeInterpolationToTrilinear(p: H);
    fn cmsPipelineDup(p: H) -> H;
}

#[derive(Clone, Debug)]
struct Spec {
    version: f64,
    class: u8, // 0 display, 1 output, 2 link, 3 abstract, 4 named color
    cs: u8,    // 0 rgb 1 cmyk 2 lab 3 xyz 4 gray
    lab_pcs: bool,
    /// (tag signature, seed) for every present LUT tag
    tags: Vec<(TagSig, u64)>,
    matrix_shaper: bool,
    n_named: u8,
}

fn cs_sig(c: u8) -> ColorSpaceSig {
    [ColorSpaceSig::RGB, ColorSpaceSig::CMYK, ColorSpaceSig::LAB, ColorSpaceSig::XYZ, ColorSpaceSig::GRAY][c as usize]
}
fn cs_n(c: u8) -> u32 {
    [3, 4, 3, 3, 1][c as usize]
}

const ALL_TAGS: [TagSig; 14] = [
    TagSig::A_TO_B0,
    TagSig::A_TO_B1,
    TagSig::A_TO_B2,
    TagSig::B_TO_A0,
    TagSig::B_TO_A1,
    TagSig::B_TO_A2,
    TagSig::D_TO_B0,
    TagSig::D_TO_B1,
    TagSig::D_TO_B2,
    TagSig::D_TO_B3,
    TagSig::B_TO_D0,
    TagSig::B_TO_D1,
    TagSig::B_TO_D2,
    TagSig::B_TO_D3,
];

fn is_input_dir(t: TagSig) -> bool {
    [TagSig::A_TO_B0, TagSig::A_TO_B1, TagSig::A_TO_B2, TagSig::D_TO_B0, TagSig::D_TO_B1, TagSig::D_TO_B2, TagSig::D_TO_B3]
        .contains(&t)
}

fn spec_strat() -> impl Strategy<Value = Spec> {
    (
        prop_oneof![Just(2.1f64), Just(4.3f64)],
        0u8..5,
        0u8..5,
        any::<bool>(),
        proptest::collection::vec((0usize..14, any::<u64>()), 0..6),
        any::<bool>(),
        1u8..6,
    )
        .prop_map(|(version, class, cs, lab_pcs, tags, matrix_shaper, n_named)| {
            let mut t: Vec<(TagSig, u64)> = Vec::new();
            for (i, s) in tags {
                if !t.iter().any(|(x, _)| *x == ALL_TAGS[i]) {
                    t.push((ALL_TAGS[i], s));
                }
            }
            Spec { version, class, cs, lab_pcs, tags: t, matrix_shaper, n_named }
        })
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn make_lut(ctx: &Context, n_in: u32, n_out: u32, seed: u64, float: bool) -> Pipeline {
    let mut r = Rng(seed | 1);
    let mut lut = Pipeline::new(n_in, n_out).unwrap();
    let grid = if n_in >= 4 { 3 } else { 5 };
    let size = (grid as usize).pow(n_in) * n_out as usize;
    if float {
        let tab: Vec<f32> = (0..size).map(|_| (r.next() % 10001) as f32 / 10000.0).collect();
        lut.insert_stage(StageLoc::End, Stage::alloc_clut_float(ctx, grid, n_in, n_out, Some(&tab)).unwrap()).unwrap();
    } else {
        let tab: Vec<u16> = (0..size).map(|_| r.next() as u16).collect();
        lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_in).unwrap()).unwrap();
        lut.insert_stage(StageLoc::End, Stage::alloc_clut_16bit(ctx, grid, n_in, n_out, Some(&tab)).unwrap()).unwrap();
        lut.insert_stage(StageLoc::End, Stage::alloc_identity_curves(ctx, n_out).unwrap()).unwrap();
    }
    lut
}

fn build_bytes(s: &Spec) -> Vec<u8> {
    let ctx = Context::new();
    let mut p = Profile::placeholder_with_clock(&ctx, &FixedClock(DateTime::default()));
    p.set_version(s.version);
    p.set_device_class(
        [ProfileClassSig::DISPLAY, ProfileClassSig::OUTPUT, ProfileClassSig::LINK, ProfileClassSig::ABSTRACT, ProfileClassSig::NAMED_COLOR]
            [s.class as usize],
    );
    p.set_color_space(cs_sig(s.cs));
    p.set_pcs(if s.lab_pcs { ColorSpaceSig::LAB } else { ColorSpaceSig::XYZ });
    let n = cs_n(s.cs);
    for (t, seed) in &s.tags {
        let fl = !matches!(*t, TagSig::A_TO_B0 | TagSig::A_TO_B1 | TagSig::A_TO_B2 | TagSig::B_TO_A0 | TagSig::B_TO_A1 | TagSig::B_TO_A2);
        let lut = if is_input_dir(*t) { make_lut(&ctx, n, 3, *seed, fl) } else { make_lut(&ctx, 3, n, *seed, fl) };
        p.write_tag(*t, Some(TagValue::Lut(lut))).unwrap();
    }
    if s.matrix_shaper && s.cs == 0 {
        let cols = [[0.4360, 0.2225, 0.0139], [0.3851, 0.7169, 0.0971], [0.1431, 0.0606, 0.7141]];
        for (sg, c) in [TagSig::RED_COLORANT, TagSig::GREEN_COLORANT, TagSig::BLUE_COLORANT].iter().zip(cols.iter()) {
            p.write_tag(*sg, Some(TagValue::Xyz(CieXyz { X: c[0], Y: c[1], Z: c[2] }))).unwrap();
        }
        for sg in [TagSig::RED_TRC, TagSig::GREEN_TRC, TagSig::BLUE_TRC] {
            p.write_tag(sg, Some(TagValue::Curve(ToneCurve::build_gamma(&ctx, 2.2).unwrap()))).unwrap();
        }
    }
    if s.matrix_shaper && s.cs == 4 {
        p.write_tag(TagSig::GRAY_TRC, Some(TagValue::Curve(ToneCurve::build_gamma(&ctx, 1.8).unwrap()))).unwrap();
    }
    if s.class == 4 {
        let mut nc = NamedColorList::alloc(s.n_named as u32, n.min(16), b"pre", b"suf").unwrap();
        for i in 0..s.n_named {
            let name = [b'c', b'0' + i, 0];
            nc.append(Some(&name), Some(&[i as u16 * 1000, 2000, 3000]), Some(&[i as u16 * 7, 1, 2, 3][..n as usize]));
        }
        let _ = p.write_tag(TagSig::NAMED_COLOR2, Some(TagValue::NamedColors(nc)));
    }
    p.save_to_vec(&FixedClock(DateTime::default())).unwrap()
}

fn compare(name: &str, r: Option<Pipeline>, c: H, seed: u64, named: Option<u32>) -> Result<(), TestCaseError> {
    if c.is_null() {
        prop_assert!(r.is_none(), "{name}: C NULL but Rust built a pipeline");
        return Ok(());
    }
    prop_assert!(r.is_some(), "{name}: Rust None but C built a pipeline");
    let r = r.unwrap();
    unsafe {
        prop_assert_eq!(r.stage_count(), cmsPipelineStageCount(c), "{}: stage count", name);
        prop_assert_eq!(r.input_channels(), cmsPipelineInputChannels(c));
        prop_assert_eq!(r.output_channels(), cmsPipelineOutputChannels(c));
        let mut s = cmsPipelineGetPtrToFirstStage(c);
        for st in r.stages() {
            prop_assert!(!s.is_null());
            prop_assert_eq!(st.stage_type().0, cmsStageType(s), "{}: stage type", name);
            prop_assert_eq!(st.input_channels(), cmsStageInputChannels(s));
            prop_assert_eq!(st.output_channels(), cmsStageOutputChannels(s));
            match st.data() {
                StageData::Matrix { coeffs, .. } => {
                    let d = &*(cmsStageData(s) as *const MatData);
                    let n = (st.input_channels() * st.output_channels()) as usize;
                    let cc = core::slice::from_raw_parts(d.double, n);
                    lcms_diff::cmp::bits_eq(&coeffs[..], cc).map_err(TestCaseError::fail)?;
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

        let nin = r.input_channels() as usize;
        let nout = r.output_channels() as usize;
        let mut rng = Rng(seed | 1);
        for k in 0..200u32 {
            let mut inp = [0u16; 16];
            let mut fi = [0f32; 16];
            for i in 0..nin {
                if let Some(cnt) = named {
                    inp[i] = (rng.next() % cnt as u64) as u16;
                    fi[i] = inp[i] as f32 / 65535.0;
                } else {
                    inp[i] = match k {
                        0 => 0,
                        1 => 0xFFFF,
                        2 => 0x8080,
                        _ if k < 10 => {
                            if (k >> i) & 1 == 1 {
                                0xFFFF
                            } else {
                                0
                            }
                        }
                        _ => rng.next() as u16,
                    };
                    fi[i] = (rng.next() % 20000) as f32 / 10000.0 - 0.2;
                }
            }
            let mut ro = [0u16; 16];
            let mut co = [0u16; 16];
            r.eval16(&inp[..nin], &mut ro[..nout]);
            cmsPipelineEval16(inp.as_ptr(), co.as_mut_ptr(), c);
            lcms_diff::cmp::bits_eq(&ro[..nout], &co[..nout])
                .map_err(|e| TestCaseError::fail(format!("{name} eval16 {:?}: {e}", &inp[..nin])))?;

            let mut rf = [0f32; 16];
            let mut cf = [0f32; 16];
            r.eval_f32(&fi[..nin], &mut rf[..nout]);
            cmsPipelineEvalFloat(fi.as_ptr(), cf.as_mut_ptr(), c);
            lcms_diff::cmp::bits_eq(&rf[..nout], &cf[..nout])
                .map_err(|e| TestCaseError::fail(format!("{name} evalf {:?}: {e}", &fi[..nin])))?;
        }
        cmsPipelineFree(c);
    }
    Ok(())
}

const INTENTS: [u32; 6] = [0, 1, 2, 3, 4, 0xffff_ffff];

fn run(s: &Spec, seed: u64) -> Result<(), TestCaseError> {
    let bytes = build_bytes(s);
    let rp = Profile::open_mem(&Context::new(), &bytes).unwrap();
    let h = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), bytes.as_ptr(), bytes.len() as u32) };
    prop_assert!(!h.is_null());
    let named = if s.class == 4 { Some(s.n_named as u32) } else { None };
    unsafe {
        for &i in &INTENTS {
            compare(&format!("in/{i:#x}"), luts::read_input_lut(&rp, i), _cmsReadInputLUT(h, i), seed, named)?;
            compare(&format!("out/{i:#x}"), luts::read_output_lut(&rp, i), _cmsReadOutputLUT(h, i), seed, None)?;
            compare(&format!("link/{i:#x}"), luts::read_devicelink_lut(&rp, i), _cmsReadDevicelinkLUT(h, i), seed, named)?;
        }
        // The static float readers, on every tag that exists (they read whatever tag they are given).
        for t in ALL_TAGS {
            if s.tags.iter().any(|(x, _)| *x == t) {
                compare("fin", luts::read_float_input_tag(&rp, t), ref_ReadFloatInputTag(h, t.0), seed, None)?;
                compare("fout", luts::read_float_output_tag(&rp, t), ref_ReadFloatOutputTag(h, t.0), seed, None)?;
                compare("fdl", luts::read_float_devicelink_tag(&rp, t), ref_ReadFloatDevicelinkTag(h, t.0), seed, None)?;
            }
        }
        cmsCloseProfile(h);
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2500))]
    #[test]
    fn readers_match_c(s in spec_strat(), seed in any::<u64>()) {
        run(&s, seed)?;
    }
}

fn base(cs: u8, lab: bool, version: f64, class: u8, tags: &[TagSig]) -> Spec {
    Spec { version, class, cs, lab_pcs: lab, tags: tags.iter().map(|t| (*t, 12345)).collect(), matrix_shaper: false, n_named: 3 }
}

#[test]
fn lut16_lab_adjustments() {
    for cs in [0u8, 1, 2] {
        run(&base(cs, true, 2.1, 0, &[TagSig::A_TO_B0, TagSig::B_TO_A0]), 7).unwrap();
        run(&base(cs, true, 2.1, 2, &[TagSig::A_TO_B0]), 7).unwrap();
        run(&base(cs, true, 4.3, 1, &[TagSig::A_TO_B1, TagSig::B_TO_A1]), 7).unwrap();
    }
}

#[test]
fn float_tags_and_devicelink_fallback() {
    for cs in [0u8, 2, 3] {
        for lab in [false, true] {
            run(&base(cs, lab, 4.3, 0, &[TagSig::D_TO_B1, TagSig::B_TO_D1]), 9).unwrap();
            // devicelink falls back to DToB0 with no normalisation
            run(&base(cs, lab, 4.3, 2, &[TagSig::D_TO_B0]), 9).unwrap();
            run(&base(cs, lab, 4.3, 2, &[TagSig::D_TO_B2, TagSig::D_TO_B0]), 9).unwrap();
        }
    }
}

#[test]
fn matrix_shaper_fallback_and_named() {
    let mut s = base(0, false, 4.3, 0, &[]);
    s.matrix_shaper = true;
    run(&s, 3).unwrap();
    let mut s = base(4, true, 4.3, 0, &[]);
    s.matrix_shaper = true;
    run(&s, 3).unwrap();
    for cs in [0u8, 2] {
        run(&base(cs, true, 4.3, 4, &[]), 3).unwrap();
    }
}

#[test]
fn trilinear_matches_c() {
    // Build a CLUT pipeline directly, switch to trilinear on both sides and compare evaluation.
    let ctx = Context::new();
    let mut lut = make_lut(&ctx, 3, 3, 99, false);
    luts::change_interpolation_to_trilinear(&ctx, &mut lut);
    unsafe {
        // C copy from a profile pipeline: reuse the Lab-PCS BToA path through a saved profile instead.
        let mut p = Profile::placeholder_with_clock(&ctx, &FixedClock(DateTime::default()));
        p.set_version(4.3);
        p.set_device_class(ProfileClassSig::OUTPUT);
        p.set_color_space(ColorSpaceSig::RGB);
        p.set_pcs(ColorSpaceSig::LAB);
        let src = make_lut(&ctx, 3, 3, 99, false);
        p.write_tag(TagSig::B_TO_A0, Some(TagValue::Lut(src))).unwrap();
        let bytes = p.save_to_vec(&FixedClock(DateTime::default())).unwrap();
        let h = cmsOpenProfileFromMemTHR(core::ptr::null_mut(), bytes.as_ptr(), bytes.len() as u32);
        let rp = Profile::open_mem(&ctx, &bytes).unwrap();
        // _cmsReadOutputLUT applies trilinear on Lab PCS; compare to the Rust reader and to a manual switch.
        compare("tri", luts::read_output_lut(&rp, 0), _cmsReadOutputLUT(h, 0), 5, None).unwrap();
        let cp = _cmsReadOutputLUT(h, 0);
        let dup = cmsPipelineDup(cp);
        ref_ChangeInterpolationToTrilinear(dup);
        compare("tri2", Some(luts::read_output_lut(&rp, 0).unwrap()), dup, 5, None).unwrap();
        cmsPipelineFree(cp);
        cmsCloseProfile(h);
    }
}
