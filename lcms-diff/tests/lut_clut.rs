//! Differential tests for lut-stage-clut against src/cmslut.c: CLUT allocation, evaluation, sampling
//! sweeps (`cmsStageSampleCLut*`, `cmsSliceSpace*`) and the identity CLUT.
extern crate lcms_diff;

use core::ffi::c_void;
use core::ptr::{null, null_mut};
use lcms_core::context::Context;
use lcms_core::lut::clut::{slice_space_16, slice_space_float};
use lcms_core::lut::{ClutData, ClutTable, Stage, StageData};
use lcms_core::sig::{StageSig, SAMPLER_INSPECT};
use proptest::prelude::*;

type CStage = *mut c_void;

#[repr(C)]
struct CClutData {
    tab: *mut c_void,
    params: *mut c_void,
    n_entries: u32,
    has_float: i32,
}

type S16 = unsafe extern "C" fn(*const u16, *mut u16, *mut c_void) -> i32;
type SF = unsafe extern "C" fn(*const f32, *mut f32, *mut c_void) -> i32;

extern "C" {
    fn cmsStageAllocCLut16bitGranular(
        ctx: *mut c_void,
        pts: *const u32,
        i: u32,
        o: u32,
        t: *const u16,
    ) -> CStage;
    fn cmsStageAllocCLut16bit(ctx: *mut c_void, n: u32, i: u32, o: u32, t: *const u16) -> CStage;
    fn cmsStageAllocCLutFloat(ctx: *mut c_void, n: u32, i: u32, o: u32, t: *const f32) -> CStage;
    fn cmsStageAllocCLutFloatGranular(
        ctx: *mut c_void,
        pts: *const u32,
        i: u32,
        o: u32,
        t: *const f32,
    ) -> CStage;
    fn _cmsStageAllocIdentityCLut(ctx: *mut c_void, n: u32) -> CStage;
    fn cmsStageSampleCLut16bit(s: CStage, f: S16, cargo: *mut c_void, flags: u32) -> i32;
    fn cmsStageSampleCLutFloat(s: CStage, f: SF, cargo: *mut c_void, flags: u32) -> i32;
    fn cmsSliceSpace16(n: u32, pts: *const u32, f: S16, cargo: *mut c_void) -> i32;
    fn cmsSliceSpaceFloat(n: u32, pts: *const u32, f: SF, cargo: *mut c_void) -> i32;
    fn cmsStageDup(s: CStage) -> CStage;
    fn cmsStageFree(s: CStage);
    fn cmsStageData(s: CStage) -> *mut c_void;
    fn cmsStageInputChannels(s: CStage) -> u32;
    fn cmsStageOutputChannels(s: CStage) -> u32;
    fn cmsStageType(s: CStage) -> u32;
    fn ref_EvaluateCLUTfloat(i: *const f32, o: *mut f32, s: CStage);
    fn ref_EvaluateCLUTfloatIn16(i: *const f32, o: *mut f32, s: CStage);
}

/// Deterministic hash of the sampler input mixed into the output; `Cargo` records the visit log.
struct Cargo16 {
    log: Vec<u16>,
    calls: u32,
    abort_at: u32,
    n_out: usize,
}
struct CargoF {
    log: Vec<u32>,
    calls: u32,
    abort_at: u32,
    n_out: usize,
}

fn mix16(ins: &[u16], k: usize, calls: u32) -> u16 {
    let mut h: u32 = 0x9E37_79B9u32.wrapping_mul(k as u32 + 1).wrapping_add(calls);
    for &v in ins {
        h = (h ^ v as u32).wrapping_mul(0x0100_0193);
    }
    (h >> 7) as u16
}
fn mixf(ins: &[f32], k: usize, calls: u32) -> f32 {
    let mut h: u32 = 0x9E37_79B9u32.wrapping_mul(k as u32 + 1).wrapping_add(calls);
    for &v in ins {
        h = (h ^ v.to_bits()).wrapping_mul(0x0100_0193);
    }
    (h >> 8) as f32 / 1000.0
}

unsafe extern "C" fn c_s16(i: *const u16, o: *mut u16, cargo: *mut c_void) -> i32 {
    unsafe {
        let c = &mut *(cargo as *mut Cargo16);
        c.calls += 1;
        // Input count is conveyed by the caller through `log.len()` bookkeeping: store a fixed 15 and trim later.
        let ins = core::slice::from_raw_parts(i, c.n_out_in());
        c.log.extend_from_slice(ins);
        if c.abort_at != 0 && c.calls == c.abort_at {
            return 0;
        }
        if !o.is_null() {
            for k in 0..c.n_out {
                *o.add(k) = mix16(ins, k, c.calls);
            }
        }
        1
    }
}
impl Cargo16 {
    fn n_out_in(&self) -> usize {
        IN_COUNT.with(|c| c.get())
    }
}
impl CargoF {
    fn n_in(&self) -> usize {
        IN_COUNT.with(|c| c.get())
    }
}
thread_local! { static IN_COUNT: core::cell::Cell<usize> = core::cell::Cell::new(0); }

unsafe extern "C" fn c_sf(i: *const f32, o: *mut f32, cargo: *mut c_void) -> i32 {
    unsafe {
        let c = &mut *(cargo as *mut CargoF);
        c.calls += 1;
        let ins = core::slice::from_raw_parts(i, c.n_in());
        c.log.extend(ins.iter().map(|v| v.to_bits()));
        if c.abort_at != 0 && c.calls == c.abort_at {
            return 0;
        }
        if !o.is_null() {
            for k in 0..c.n_out {
                *o.add(k) = mixf(ins, k, c.calls);
            }
        }
        1
    }
}

fn c_table16(s: CStage) -> Vec<u16> {
    unsafe {
        let d = cmsStageData(s) as *const CClutData;
        assert_eq!((*d).has_float, 0);
        core::slice::from_raw_parts((*d).tab as *const u16, (*d).n_entries as usize).to_vec()
    }
}
fn c_tablef(s: CStage) -> Vec<u32> {
    unsafe {
        let d = cmsStageData(s) as *const CClutData;
        assert_ne!((*d).has_float, 0);
        core::slice::from_raw_parts((*d).tab as *const f32, (*d).n_entries as usize)
            .iter()
            .map(|v| v.to_bits())
            .collect()
    }
}
fn r_table16(s: &Stage) -> Vec<u16> {
    match s.data() {
        StageData::Clut(ClutData { table: ClutTable::U16(t), .. }) => t.to_vec(),
        _ => panic!("not a 16-bit clut"),
    }
}
fn r_tablef(s: &Stage) -> Vec<u32> {
    match s.data() {
        StageData::Clut(ClutData { table: ClutTable::F32(t), .. }) => t.iter().map(|v| v.to_bits()).collect(),
        _ => panic!("not a float clut"),
    }
}

fn meta_eq(r: &Stage, c: CStage) -> Result<(), TestCaseError> {
    unsafe {
        prop_assert_eq!(r.input_channels(), cmsStageInputChannels(c));
        prop_assert_eq!(r.output_channels(), cmsStageOutputChannels(c));
        prop_assert_eq!(r.stage_type().0, cmsStageType(c));
    }
    Ok(())
}

/// Grid shapes: (inputs, per-axis points, outputs). Kept small so that tables stay below a few 100k entries.
fn shape() -> impl Strategy<Value = (u32, Vec<u32>, u32)> {
    (1u32..=5).prop_flat_map(|ni| {
        let max_pts = match ni {
            1 => 40u32,
            2 => 12,
            3 => 9,
            4 => 6,
            _ => 4,
        };
        (Just(ni), proptest::collection::vec(2u32..=max_pts, ni as usize), 1u32..=5)
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn alloc16_eval_sample_match_c(
        (ni, pts, no) in shape(),
        seed in any::<u64>(),
        ins in proptest::collection::vec(0f32..=1.0, 5 * 8),
        inspect in any::<bool>(),
        abort in 0u32..40,
    ) {
        let ctx = Context::new();
        let n: usize = pts.iter().map(|&p| p as usize).product::<usize>() * no as usize;
        let mut x = seed | 1;
        let table: Vec<u16> = (0..n).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; (x >> 24) as u16 }).collect();
        let r = Stage::alloc_clut_16bit_granular(&ctx, &pts, ni, no, Some(&table)).unwrap();
        let c = unsafe { cmsStageAllocCLut16bitGranular(null_mut(), pts.as_ptr(), ni, no, table.as_ptr()) };
        prop_assert!(!c.is_null());
        meta_eq(&r, c)?;
        prop_assert_eq!(r_table16(&r), c_table16(c));
        // evaluation
        for chunk in ins.chunks(ni as usize).filter(|c| c.len() == ni as usize) {
            let mut ro = vec![0f32; no as usize];
            let mut co = vec![0f32; no as usize];
            lcms_core::lut::clut::evaluate_clut_float_in16(chunk, &mut ro, &r);
            unsafe { ref_EvaluateCLUTfloatIn16(chunk.as_ptr(), co.as_mut_ptr(), c) };
            let rb: Vec<u32> = ro.iter().map(|v| v.to_bits()).collect();
            let cb: Vec<u32> = co.iter().map(|v| v.to_bits()).collect();
            prop_assert_eq!(rb, cb);
        }
        // sampling (visit order, table state, return value, abort midway)
        IN_COUNT.with(|k| k.set(ni as usize));
        let flags = if inspect { SAMPLER_INSPECT } else { 0 };
        let mut rr = r.clone();
        let cc = unsafe { cmsStageDup(c) };
        let mut rc = Cargo16 { log: vec![], calls: 0, abort_at: abort, n_out: no as usize };
        let mut cargo = Cargo16 { log: vec![], calls: 0, abort_at: abort, n_out: no as usize };
        let rret = {
            let mut f = |i: &[u16], o: &mut [u16]| -> bool {
                rc.calls += 1;
                rc.log.extend_from_slice(i);
                if rc.abort_at != 0 && rc.calls == rc.abort_at { return false; }
                for k in 0..rc.n_out { o[k] = mix16(i, k, rc.calls); }
                true
            };
            rr.sample_clut_16bit(&mut f, flags)
        };
        let cret = unsafe { cmsStageSampleCLut16bit(cc, c_s16, &mut cargo as *mut _ as *mut c_void, flags) };
        prop_assert_eq!(rret as i32, cret);
        prop_assert_eq!(rc.log, cargo.log);
        prop_assert_eq!(r_table16(&rr), c_table16(cc));
        // original untouched by sampling the clone
        prop_assert_eq!(r_table16(&r), table);
        unsafe { cmsStageFree(cc); cmsStageFree(c); }
    }

    #[test]
    fn alloc_float_eval_sample_match_c(
        (ni, pts, no) in shape(),
        seed in any::<u64>(),
        ins in proptest::collection::vec(0f32..=1.0, 5 * 8),
        inspect in any::<bool>(),
        abort in 0u32..40,
    ) {
        let ctx = Context::new();
        let n: usize = pts.iter().map(|&p| p as usize).product::<usize>() * no as usize;
        let mut x = seed | 1;
        let table: Vec<f32> = (0..n).map(|_| { x ^= x << 13; x ^= x >> 7; x ^= x << 17; ((x >> 20) as u32 % 4000) as f32 / 1000.0 - 1.0 }).collect();
        let r = Stage::alloc_clut_float_granular(&ctx, &pts, ni, no, Some(&table)).unwrap();
        let c = unsafe { cmsStageAllocCLutFloatGranular(null_mut(), pts.as_ptr(), ni, no, table.as_ptr()) };
        prop_assert!(!c.is_null());
        meta_eq(&r, c)?;
        prop_assert_eq!(r_tablef(&r), c_tablef(c));
        for chunk in ins.chunks(ni as usize).filter(|c| c.len() == ni as usize) {
            let mut ro = vec![0f32; no as usize];
            let mut co = vec![0f32; no as usize];
            lcms_core::lut::clut::evaluate_clut_float(chunk, &mut ro, &r);
            unsafe { ref_EvaluateCLUTfloat(chunk.as_ptr(), co.as_mut_ptr(), c) };
            let rb: Vec<u32> = ro.iter().map(|v| v.to_bits()).collect();
            let cb: Vec<u32> = co.iter().map(|v| v.to_bits()).collect();
            prop_assert_eq!(rb, cb);
        }
        IN_COUNT.with(|k| k.set(ni as usize));
        let flags = if inspect { SAMPLER_INSPECT } else { 0 };
        let mut rr = r.clone();
        let cc = unsafe { cmsStageDup(c) };
        let mut rc = CargoF { log: vec![], calls: 0, abort_at: abort, n_out: no as usize };
        let mut cargo = CargoF { log: vec![], calls: 0, abort_at: abort, n_out: no as usize };
        let rret = {
            let mut f = |i: &[f32], o: &mut [f32]| -> bool {
                rc.calls += 1;
                rc.log.extend(i.iter().map(|v| v.to_bits()));
                if rc.abort_at != 0 && rc.calls == rc.abort_at { return false; }
                for k in 0..rc.n_out { o[k] = mixf(i, k, rc.calls); }
                true
            };
            rr.sample_clut_float(&mut f, flags)
        };
        let cret = unsafe { cmsStageSampleCLutFloat(cc, c_sf, &mut cargo as *mut _ as *mut c_void, flags) };
        prop_assert_eq!(rret as i32, cret);
        prop_assert_eq!(rc.log, cargo.log);
        prop_assert_eq!(r_tablef(&rr), c_tablef(cc));
        prop_assert_eq!(r_tablef(&r), table.iter().map(|v| v.to_bits()).collect::<Vec<_>>());
        unsafe { cmsStageFree(cc); cmsStageFree(c); }
    }

    /// Allocation acceptance (inputs 0..=16, grid 0..=17 incl. overflow shapes, outputs 0..=4) matches C.
    #[test]
    fn alloc_acceptance_matches_c(ni in 0u32..=16, g in 0u32..=17, no in 0u32..=4, float in any::<bool>()) {
        let ctx = Context::new();
        let n = (g as u64).saturating_pow(ni).saturating_mul(no as u64);
        // Avoid allocating gigabyte tables on either side: only compare small and clearly-overflowing shapes.
        prop_assume!(n <= 1 << 22 || (g >= 2 && n > (u32::MAX / 15) as u64 * 4));
        prop_assume!(!(n > 1 << 22 && g < 2));
        let (r, c) = if float {
            (Stage::alloc_clut_float(&ctx, g, ni, no, None),
             unsafe { cmsStageAllocCLutFloat(null_mut(), g, ni, no, null()) })
        } else {
            (Stage::alloc_clut_16bit(&ctx, g, ni, no, None),
             unsafe { cmsStageAllocCLut16bit(null_mut(), g, ni, no, null()) })
        };
        prop_assert_eq!(r.is_ok(), !c.is_null());
        if let Ok(r) = r {
            meta_eq(&r, c)?;
            if float { prop_assert_eq!(r_tablef(&r), c_tablef(c)); } else { prop_assert_eq!(r_table16(&r), c_table16(c)); }
        }
        if !c.is_null() { unsafe { cmsStageFree(c) }; }
    }

    #[test]
    fn slice_space_matches_c(ni in 0u32..=16, pts in proptest::collection::vec(0u32..=7, 16), float in any::<bool>(), abort in 0u32..30) {
        let total: u64 = pts[..ni as usize].iter().map(|&p| p as u64).product();
        prop_assume!(total <= 1 << 20);
        IN_COUNT.with(|k| k.set(ni as usize));
        if float {
            let mut rc = CargoF { log: vec![], calls: 0, abort_at: abort, n_out: 0 };
            let mut cargo = CargoF { log: vec![], calls: 0, abort_at: abort, n_out: 0 };
            let rret = {
                let mut f = |i: &[f32], o: &mut [f32]| -> bool {
                    assert!(o.is_empty());
                    rc.calls += 1;
                    rc.log.extend(i.iter().map(|v| v.to_bits()));
                    !(rc.abort_at != 0 && rc.calls == rc.abort_at)
                };
                slice_space_float(ni, &pts, &mut f)
            };
            let cret = unsafe { cmsSliceSpaceFloat(ni, pts.as_ptr(), c_sf, &mut cargo as *mut _ as *mut c_void) };
            prop_assert_eq!(rret as i32, cret);
            prop_assert_eq!(rc.log, cargo.log);
        } else {
            let mut rc = Cargo16 { log: vec![], calls: 0, abort_at: abort, n_out: 0 };
            let mut cargo = Cargo16 { log: vec![], calls: 0, abort_at: abort, n_out: 0 };
            let rret = {
                let mut f = |i: &[u16], o: &mut [u16]| -> bool {
                    assert!(o.is_empty());
                    rc.calls += 1;
                    rc.log.extend_from_slice(i);
                    !(rc.abort_at != 0 && rc.calls == rc.abort_at)
                };
                slice_space_16(ni, &pts, &mut f)
            };
            let cret = unsafe { cmsSliceSpace16(ni, pts.as_ptr(), c_s16, &mut cargo as *mut _ as *mut c_void) };
            prop_assert_eq!(rret as i32, cret);
            prop_assert_eq!(rc.log, cargo.log);
        }
    }
}

/// Exhaustive over input channel counts 0..=16: identity CLUT acceptance, table and implements match C.
#[test]
fn identity_clut_matches_c() {
    let ctx = Context::new();
    for n in 0..=16u32 {
        let r = Stage::alloc_identity_clut(&ctx, n);
        let c = unsafe { _cmsStageAllocIdentityCLut(null_mut(), n) };
        // 2^15 * 15 = 491520 entries for n=15, fine.
        assert_eq!(r.is_ok(), !c.is_null(), "n={n}");
        if let Ok(r) = r {
            assert_eq!(r.implements(), StageSig::IDENTITY);
            assert_eq!(r_table16(&r), c_table16(c), "n={n}");
            unsafe { cmsStageFree(c) };
        }
    }
}

/// Short-circuit exhaustive check of the evaluators on a 3->3 identity CLUT at all 16-bit levels of channel 0.
#[test]
fn identity_clut_eval_matches_c() {
    let ctx = Context::new();
    let r = Stage::alloc_identity_clut(&ctx, 3).unwrap();
    let c = unsafe { _cmsStageAllocIdentityCLut(null_mut(), 3) };
    for v in 0..=65535u32 {
        let x = [v as f32 / 65535.0, (65535 - v) as f32 / 65535.0, ((v * 7) & 0xffff) as f32 / 65535.0];
        let mut ro = [0f32; 3];
        let mut co = [0f32; 3];
        lcms_core::lut::clut::evaluate_clut_float_in16(&x, &mut ro, &r);
        unsafe { ref_EvaluateCLUTfloatIn16(x.as_ptr(), co.as_mut_ptr(), c) };
        for k in 0..3 {
            assert_eq!(ro[k].to_bits(), co[k].to_bits(), "v={v} k={k}");
        }
    }
    unsafe { cmsStageFree(c) };
}
