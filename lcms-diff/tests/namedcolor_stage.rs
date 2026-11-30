//! Differential tests for the namedcolor-stage unit: `Stage::alloc_named_color` and the named color eval
//! functions against C `_cmsStageAllocNamedColor`, evaluated through a one-stage C pipeline
//! (`cmsPipelineEvalFloat`). `cmsGetNamedColorList` needs a whole transform and is covered by unit tests only.
#![allow(non_snake_case)]
use core::ffi::{c_char, c_void};
use core::ptr::null_mut;

use lcms_core::lut::Stage;
use lcms_core::named::stage::{eval_named_color, eval_named_color_pcs};
use lcms_core::named::NamedColorList;
use proptest::prelude::*;

#[link(name = "lcms2ref", kind = "static", modifiers = "+whole-archive")]
extern "C" {
    fn cmsAllocNamedColorList(
        ctx: *mut c_void,
        n: u32,
        cc: u32,
        prefix: *const c_char,
        suffix: *const c_char,
    ) -> *mut c_void;
    fn cmsAppendNamedColor(v: *mut c_void, name: *const c_char, pcs: *const u16, colorant: *const u16)
        -> i32;
    fn cmsFreeNamedColorList(v: *mut c_void);
    fn _cmsStageAllocNamedColor(list: *mut c_void, use_pcs: i32) -> *mut c_void;
    fn cmsStageInputChannels(s: *const c_void) -> u32;
    fn cmsStageOutputChannels(s: *const c_void) -> u32;
    fn cmsStageType(s: *const c_void) -> u32;
    fn cmsPipelineAlloc(ctx: *mut c_void, i: u32, o: u32) -> *mut c_void;
    fn cmsPipelineInsertStage(p: *mut c_void, loc: i32, s: *mut c_void) -> i32;
    fn cmsPipelineEvalFloat(i: *const f32, o: *mut f32, p: *const c_void);
    fn cmsPipelineFree(p: *mut c_void);
}

type Colors = Vec<([u16; 3], [u16; 16])>;

fn build(cc: u32, colors: &Colors) -> (NamedColorList, *mut c_void) {
    let mut r = NamedColorList::alloc(0, cc, b"", b"").unwrap();
    let c = unsafe { cmsAllocNamedColorList(null_mut(), 0, cc, c"".as_ptr(), c"".as_ptr()) };
    assert!(!c.is_null());
    for (pcs, col) in colors {
        assert!(r.append(Some(b"x"), Some(pcs), Some(col)));
        assert_ne!(unsafe { cmsAppendNamedColor(c, c"x".as_ptr(), pcs.as_ptr(), col.as_ptr()) }, 0);
    }
    (r, c)
}

/// Returns (C output, Rust output, rust_is_err) for one input, both sized `n_out`.
fn run(cc: u32, use_pcs: bool, colors: &Colors, inputs: &[f32]) -> Result<(), TestCaseError> {
    let (rl, cl) = build(cc, colors);
    let n_out = if use_pcs { 3 } else { cc };
    let rs = Stage::alloc_named_color(&rl, use_pcs);
    let cs = unsafe { _cmsStageAllocNamedColor(cl, use_pcs as i32) };
    prop_assert!(!cs.is_null());
    unsafe {
        prop_assert_eq!(cmsStageInputChannels(cs), rs.input_channels());
        prop_assert_eq!(cmsStageOutputChannels(cs), rs.output_channels());
        prop_assert_eq!(cmsStageType(cs), rs.stage_type().0);
    }
    let pipe = unsafe { cmsPipelineAlloc(null_mut(), 1, n_out) };
    prop_assert!(!pipe.is_null());
    prop_assert_ne!(unsafe { cmsPipelineInsertStage(pipe, 1, cs) }, 0);
    for &x in inputs {
        let mut co = [7.0f32; 16];
        unsafe { cmsPipelineEvalFloat(&x, co.as_mut_ptr(), pipe) };
        let mut ro = [7.0f32; 16];
        let res = if use_pcs {
            eval_named_color_pcs(&rl, &[x], &mut ro)
        } else {
            eval_named_color(&rl, &[x], &mut ro)
        };
        let idx = lcms_core::fixed::quick_saturate_word(x as f64 * 65535.0) as usize;
        prop_assert_eq!(res.is_err(), idx >= colors.len(), "x={}", x);
        for j in 0..n_out as usize {
            prop_assert_eq!(co[j].to_bits(), ro[j].to_bits(), "x={} j={}", x, j);
        }
        // The stage method agrees with the free functions.
        let mut so = [7.0f32; 16];
        let r2 = rs.eval_named_color(&[x], &mut so).unwrap();
        prop_assert_eq!(r2.is_err(), res.is_err());
        prop_assert_eq!(&so[..], &ro[..]);
    }
    unsafe {
        cmsPipelineFree(pipe);
        cmsFreeNamedColorList(cl);
    }
    Ok(())
}

fn colors_strat() -> impl Strategy<Value = Colors> {
    proptest::collection::vec((any::<[u16; 3]>(), any::<[u16; 16]>()), 0..40)
}

/// Every one of the 65536 indices (plus the in-between and saturating inputs) for both stage flavours.
#[test]
fn exhaustive_indices() {
    let colors: Colors = (0..50u32)
        .map(|i| {
            (
                [(i * 1311) as u16, (i * 7 + 3) as u16, 65535 - i as u16],
                core::array::from_fn(|k| (i * 97 + k as u32 * 4001) as u16),
            )
        })
        .collect();
    let mut inputs: Vec<f32> = (0..=65535u32).map(|i| (i as f64 / 65535.0) as f32).collect();
    inputs.extend([-1.0, -1e-9, 0.0, 1.0, 1.5, 100.0, 1e30, -1e30, f32::INFINITY, f32::NEG_INFINITY]);
    inputs.extend((0..2000).map(|i| i as f32 * 0.000_031_7));
    for use_pcs in [true, false] {
        for cc in [1u32, 3, 4, 15] {
            run(cc, use_pcs, &colors, &inputs).unwrap();
        }
    }
}

#[test]
fn empty_list() {
    run(3, true, &vec![], &[0.0, 0.5, 1.0]).unwrap();
    run(3, false, &vec![], &[0.0, 0.5, 1.0]).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]
    #[test]
    fn random(cc in 1u32..=15, use_pcs in any::<bool>(), colors in colors_strat(),
              inputs in proptest::collection::vec(proptest::num::f32::NORMAL | proptest::num::f32::ZERO | proptest::num::f32::SUBNORMAL, 1..60)) {
        run(cc, use_pcs, &colors, &inputs)?;
    }
}
