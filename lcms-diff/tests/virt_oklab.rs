//! Differential test: cmsCreate_OkLabProfile vs the Rust port. Unit: virt-oklab.
//! Both BToA0 / AToB0 pipelines are evaluated in float and 16-bit and compared bit for bit.
//! (Transform::new is owned by xform-create; the pipelines are what a transform would run.)
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::sig::TagSig;
use lcms_core::tagtypes::TagValue;
use lcms_core::virt::oklab::create_oklab_profile;
use lcms_diff::ffi::*;

type H = *mut c_void;

extern "C" {
    fn cmsCreate_OkLabProfile(ctx: *mut c_void) -> H;
    fn cmsReadTag(h: H, sig: u32) -> *const c_void;
    fn cmsPipelineEval16(i: *const u16, o: *mut u16, p: *const c_void);
    fn cmsPipelineEvalFloat(i: *const f32, o: *mut f32, p: *const c_void);
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
fn header_matches() {
    let c = unsafe { cmsCreate_OkLabProfile(std::ptr::null_mut()) };
    assert!(!c.is_null());
    let ctx = Context::default();
    let p = create_oklab_profile(&ctx).unwrap();
    unsafe {
        assert_eq!(cmsGetProfileVersion(c), p.version());
        assert_eq!(cmsGetColorSpace(c), p.color_space().0);
        assert_eq!(cmsGetPCS(c), p.pcs().0);
        cmsCloseProfile(c);
    }
}

#[test]
fn pipelines_bit_exact() {
    let c = unsafe { cmsCreate_OkLabProfile(std::ptr::null_mut()) };
    let ctx = Context::default();
    let p = create_oklab_profile(&ctx).unwrap();
    let mut rng = Rng(0x9E3779B97F4A7C15);
    for sig in [TagSig::A_TO_B0, TagSig::B_TO_A0] {
        let cp = unsafe { cmsReadTag(c, sig.0) };
        assert!(!cp.is_null());
        let v = p.read_tag(sig).unwrap().unwrap();
        let TagValue::Lut(rp) = &*v else { panic!("not a pipeline") };
        for k in 0..20000 {
            let i16: [u16; 3] = std::array::from_fn(|_| match (k, rng.next() % 8) {
                (_, 0) => 0,
                (_, 1) => 65535,
                _ => rng.next() as u16,
            });
            let (mut a, mut b) = ([0u16; 3], [0u16; 3]);
            rp.eval16(&i16, &mut a);
            unsafe { cmsPipelineEval16(i16.as_ptr(), b.as_mut_ptr(), cp) };
            assert_eq!(a, b, "eval16 {:?}", i16);

            let f: [f32; 3] = std::array::from_fn(|_| (rng.unit() * 1.4 - 0.2) as f32);
            let (mut a, mut b) = ([0f32; 3], [0f32; 3]);
            rp.eval_f32(&f, &mut a);
            unsafe { cmsPipelineEvalFloat(f.as_ptr(), b.as_mut_ptr(), cp) };
            let ab: Vec<u32> = a.iter().map(|x| x.to_bits()).collect();
            let bb: Vec<u32> = b.iter().map(|x| x.to_bits()).collect();
            assert_eq!(ab, bb, "evalf {:?}", f);
        }
    }
    unsafe { cmsCloseProfile(c) };
}
