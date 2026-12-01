//! Differential tests for unit `test-cmyk-black-preserving` (`CheckCMYK*`, `CheckKOnlyBlackPreserving`,
//! `CheckKPlaneBlackPreserving`). The shared sweep loops run on the C library and on the Rust port; every
//! transformed CMYK, every Lab and the final maximum must agree bit for bit.
use core::ffi::c_void;

#[path = "../../lcms-core/tests/common/mod.rs"]
mod common;

use common::cmyk_black_preserving::*;
use common::*;
use lcms_core::format::{TYPE_CMYK_FLT, TYPE_Lab_DBL};
use lcms_core::types::CieLab;

use lcms_diff as _;

type H = *mut c_void;

extern "C" {
    fn cmsOpenProfileFromMemTHR(ctx: *mut c_void, p: *const u8, n: u32) -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsCreateLab4ProfileTHR(ctx: *mut c_void, wp: *const c_void) -> H;
    fn cmsCreateTransformTHR(ctx: *mut c_void, i: H, ifmt: u32, o: H, ofmt: u32, intent: u32, flags: u32) -> H;
    fn cmsDeleteTransform(x: H);
    fn cmsDoTransform(x: H, input: *const c_void, out: *mut c_void, n: u32);
}

struct CSweep {
    fwd: H,
    rev: H,
    lab_a: H,
    lab_b: H,
    profiles: Vec<H>,
}

impl CSweep {
    fn new(spec: &Spec) -> Self {
        let open = |n: &str| {
            let b = fixture(n);
            let h = unsafe { cmsOpenProfileFromMemTHR(core::ptr::null_mut(), b.as_ptr(), b.len() as u32) };
            assert!(!h.is_null());
            h
        };
        let a = open(spec.profile_a);
        let b = open(spec.profile_b);
        let lab = unsafe { cmsCreateLab4ProfileTHR(core::ptr::null_mut(), core::ptr::null()) };
        let mk = |i, ifmt: u32, o, ofmt: u32, intent| {
            let x = unsafe { cmsCreateTransformTHR(core::ptr::null_mut(), i, ifmt, o, ofmt, intent, 0) };
            assert!(!x.is_null(), "{}", spec.name);
            x
        };
        let (cf, lf) = (TYPE_CMYK_FLT.0, TYPE_Lab_DBL.0);
        CSweep {
            fwd: mk(a, cf, b, cf, spec.fwd_intent),
            rev: mk(b, cf, a, cf, spec.rev_intent),
            lab_a: mk(a, cf, lab, lf, spec.lab_intent),
            lab_b: mk(b, cf, lab, lf, spec.lab_intent),
            profiles: vec![a, b, lab],
        }
    }
}

impl Drop for CSweep {
    fn drop(&mut self) {
        unsafe {
            for x in [self.fwd, self.rev, self.lab_a, self.lab_b] {
                cmsDeleteTransform(x);
            }
            for p in &self.profiles {
                cmsCloseProfile(*p);
            }
        }
    }
}

impl Sweep for CSweep {
    fn xform(&mut self, forward: bool, cmyk: [f32; 4]) -> [f32; 4] {
        let mut out = [0f32; 4];
        unsafe { cmsDoTransform(if forward { self.fwd } else { self.rev }, cmyk.as_ptr().cast(), out.as_mut_ptr().cast(), 1) };
        out
    }
    fn lab(&mut self, a: bool, cmyk: [f32; 4]) -> CieLab {
        let mut out = [0f64; 3];
        unsafe { cmsDoTransform(if a { self.lab_a } else { self.lab_b }, cmyk.as_ptr().cast(), out.as_mut_ptr().cast(), 1) };
        CieLab { L: out[0], a: out[1], b: out[2] }
    }
}

fn bits32(t: &Trace) -> Vec<[u32; 4]> {
    t.cmyk.iter().map(|c| c.map(f32::to_bits)).collect()
}
fn bits64(t: &Trace) -> Vec<[u64; 3]> {
    t.lab.iter().map(|c| c.map(f64::to_bits)).collect()
}

#[test]
fn sweeps_match_c() {
    let h = Harness::new();
    for spec in ALL_SPECS {
        let mut r = RustSweep::new(&h, spec).unwrap();
        let rt = run_sweep(&mut r, spec);
        let mut c = CSweep::new(spec);
        let ct = run_sweep(&mut c, spec);
        assert_eq!(bits32(&rt), bits32(&ct), "{}: CMYK outputs", spec.name);
        assert_eq!(bits64(&rt), bits64(&ct), "{}: Lab values", spec.name);
        assert_eq!(rt.max.to_bits(), ct.max.to_bits(), "{}: max", spec.name);
        assert!(ct.max < spec.limit, "{}: C max {} over limit", spec.name, ct.max);
    }
}
