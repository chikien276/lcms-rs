//! Differential tests for the testplugin context and user-data checks (unit `test-plugin-context`).
//!
//! C side: `testbed/testplugin.c` `CheckSimpleContext`, `CheckAlarmColorsContext`,
//! `CheckAdaptationStateContext`, `CheckProfileUserData` (its free callback, through `_cmsSetProfileUserData`),
//! and the gray-8 identity linearization of `CheckMutexPlugin`. The C library is linked unmodified from
//! `src/*.c` (`lcms-diff/build.rs`). The C mutex and memory plug-ins are removed on the Rust side
//! (PLAN 6.6), so only the state those checks observe is compared.
//!
//! The extern block is local to this file, as in `io0_profile_struct.rs`. `ffi.rs` is owned by diff-harness.
use core::ffi::c_void;
use lcms_core::format::TYPE_GRAY_8;
use lcms_core::gamma::ToneCurve;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, INTENT_PERCEPTUAL};
use lcms_core::virt::simple::create_linearization_device_link;
use lcms_core::xform::Transform;
use lcms_core::Context;
use lcms_diff::ffi::*;
use proptest::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// C: `cmsSigGrayData` (0x47524159), the color space of the linearization devicelink in `CheckMutexPlugin`.
const SIG_GRAY_DATA: u32 = 0x4752_4159;

extern "C" {
    fn cmsCreateLinearizationDeviceLinkTHR(ctx: cmsContext, sig: u32, curves: *const *mut c_void) -> cmsHPROFILE;
    fn cmsCreateTransformTHR(
        ctx: cmsContext,
        h_in: cmsHPROFILE,
        in_fmt: u32,
        h_out: cmsHPROFILE,
        out_fmt: u32,
        intent: u32,
        flags: u32,
    ) -> *mut c_void;
    fn cmsDoTransform(x: *mut c_void, input: *const c_void, out: *mut c_void, n: u32);
    fn cmsDeleteTransform(x: *mut c_void);
    fn _cmsSetProfileUserData(
        h: cmsHPROFILE,
        data: *mut c_void,
        free: Option<unsafe extern "C" fn(cmsContext, *mut c_void)>,
    );
    fn _cmsGetProfileUserData(h: cmsHPROFILE) -> *mut c_void;
}

/// C: `cmsContext` user-data pointer as a number. `NULL` (inherit on dup) is 0.
fn c_user(c: cmsContext) -> usize {
    unsafe { cmsGetContextUserData(c) as usize }
}

fn c_alarm(c: cmsContext) -> [u16; 16] {
    let mut a = [0u16; 16];
    unsafe { cmsGetAlarmCodesTHR(c, a.as_mut_ptr()) };
    a
}

/// C: `cmsSetAdaptationStateTHR(c, -1)`, the query form. It does not change the state.
fn c_adapt(c: cmsContext) -> f64 {
    unsafe { cmsSetAdaptationStateTHR(c, -1.0) }
}

/// Rust user data as a number, `0` when absent (same meaning as the C NULL pointer).
fn r_user(c: &Context) -> usize {
    c.user_data().and_then(|d| d.downcast_ref::<usize>()).copied().unwrap_or(0)
}

/// Rust-side dup with a user pointer value. `0` means "inherit", as C's NULL does.
fn r_dup(c: &Context, user: usize) -> Context {
    if user == 0 {
        c.dup(None)
    } else {
        c.dup(Some(Arc::new(user)))
    }
}

/// C: `DupContext(ctx, Data)`. Returns the C handle and the Rust twin with the same user value.
fn dup_pair(src_c: cmsContext, src_r: &Context, user: usize) -> (cmsContext, Context) {
    let c = unsafe { cmsDupContext(src_c, user as *mut c_void) };
    (c, r_dup(src_r, user))
}

// ---------------------------------------------------------------------------------------------
// CheckSimpleContext

/// C: `CheckSimpleContext`. Root with user data, dup chain of three, then a user override at the third level.
#[test]
fn simple_context_user_data_matches_c() {
    unsafe {
        let a = 1usize;
        let c1 = cmsCreateContext(core::ptr::null_mut(), a as *mut c_void);
        let r1 = Context::with_user_data(Arc::new(a));
        let (c2, r2) = dup_pair(c1, &r1, 0);
        let (c3, r3) = dup_pair(c2, &r2, 0);
        assert_eq!(c_user(c3), r_user(&r3));
        assert_eq!(c_user(c3), 1);
        cmsDeleteContext(c1);
        cmsDeleteContext(c2);
        cmsDeleteContext(c3);

        // "Modification of user data": c1 without user data, dup, then dup with 32.
        let c1 = cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut());
        let r1 = Context::new();
        let (c2, r2) = dup_pair(c1, &r1, 0);
        let (c3, r3) = dup_pair(c2, &r2, 32);
        assert_eq!(c_user(c3), 32);
        assert_eq!(r_user(&r3), 32);
        assert_eq!(c_user(c2), r_user(&r2));
        assert_eq!(c_user(c1), r_user(&r1));
        cmsDeleteContext(c1);
        cmsDeleteContext(c2);
        cmsDeleteContext(c3);
    }
}

// ---------------------------------------------------------------------------------------------
// CheckAlarmColorsContext

/// C: `CheckAlarmColorsContext`. Codes set on c1 are visible through a dup chain, and both sides agree.
#[test]
fn alarm_colors_chain_matches_c() {
    let codes: [u16; 16] = [
        0x0000, 0x1111, 0x2222, 0x3333, 0x4444, 0x5555, 0x6666, 0x7777, 0x8888, 0x9999, 0xaaaa, 0xbbbb, 0xcccc,
        0xdddd, 0xeeee, 0xffff,
    ];
    unsafe {
        let c1 = cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut());
        let r1 = Context::new();
        cmsSetAlarmCodesTHR(c1, codes.as_ptr());
        r1.set_alarm_codes(&codes);
        let (c2, r2) = dup_pair(c1, &r1, 0);
        let (c3, r3) = dup_pair(c2, &r2, 0);
        assert_eq!(c_alarm(c3), codes);
        assert_eq!(r3.alarm_codes(), codes);
        assert_eq!(c_alarm(c3), r3.alarm_codes());
        cmsDeleteContext(c1);
        cmsDeleteContext(c2);
        cmsDeleteContext(c3);
    }
}

// ---------------------------------------------------------------------------------------------
// CheckAdaptationStateContext

/// C: `CheckAdaptationStateContext`. A state of 0.7 on c1 is visible in the dup chain, and the global
/// default is unchanged by the test. Both sides agree bit for bit.
#[test]
fn adaptation_state_chain_matches_c() {
    unsafe {
        let old1 = c_adapt(core::ptr::null_mut());
        let old1_r = Context::new().set_adaptation_state(-1.0);
        assert_eq!(old1.to_bits(), old1_r.to_bits(), "C global default differs from Rust default");

        let c1 = cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut());
        let r1 = Context::new();
        cmsSetAdaptationStateTHR(c1, 0.7);
        r1.set_adaptation_state(0.7);
        let (c2, r2) = dup_pair(c1, &r1, 0);
        let (c3, r3) = dup_pair(c2, &r2, 0);
        assert_eq!(c_adapt(c3).to_bits(), r3.set_adaptation_state(-1.0).to_bits());
        assert!((c_adapt(c3) - 0.7).abs() < 0.001);

        cmsDeleteContext(c1);
        cmsDeleteContext(c2);
        cmsDeleteContext(c3);

        let old2 = c_adapt(core::ptr::null_mut());
        assert_eq!(old1.to_bits(), old2.to_bits(), "Adaptation state has changed");
    }
}

// ---------------------------------------------------------------------------------------------
// Random operation sequences (PLAN 7.1)

#[derive(Debug, Clone)]
enum Op {
    Dup { src: usize, user: usize },
    Alarm { idx: usize, codes: [u16; 16] },
    Adapt { idx: usize, d: f64 },
}

fn op_strategy() -> impl Strategy<Value = Op> {
    prop_oneof![
        (any::<usize>(), prop_oneof![Just(0usize), 1usize..=1000])
            .prop_map(|(src, user)| Op::Dup { src, user }),
        (any::<usize>(), prop::array::uniform16(any::<u16>())).prop_map(|(idx, codes)| Op::Alarm { idx, codes }),
        (any::<usize>(), prop::sample::select(vec![0.0f64, 0.3, 0.7, 1.0, 2.5, -1.0, -0.5]))
            .prop_map(|(idx, d)| Op::Adapt { idx, d }),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Random sequences of dup (with or without user data), alarm-code set and adaptation-state set.
    /// After every step, every context on both sides reports the same alarm codes, adaptation state
    /// (query form) and user pointer. The C global default stays untouched.
    #[test]
    fn random_context_ops_match_c(ops in prop::collection::vec(op_strategy(), 1..24)) {
        unsafe {
            let mut cs: Vec<cmsContext> = vec![cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut())];
            let mut rs: Vec<Context> = vec![Context::new()];
            for op in &ops {
                match *op {
                    Op::Dup { src, user } => {
                        let i = src % cs.len();
                        let (c, r) = dup_pair(cs[i], &rs[i], user);
                        cs.push(c);
                        rs.push(r);
                    }
                    Op::Alarm { idx, codes } => {
                        let i = idx % cs.len();
                        cmsSetAlarmCodesTHR(cs[i], codes.as_ptr());
                        rs[i].set_alarm_codes(&codes);
                    }
                    Op::Adapt { idx, d } => {
                        let i = idx % cs.len();
                        let cv = cmsSetAdaptationStateTHR(cs[i], d);
                        let rv = rs[i].set_adaptation_state(d);
                        prop_assert_eq!(cv.to_bits(), rv.to_bits());
                    }
                }
                for i in 0..cs.len() {
                    prop_assert_eq!(c_alarm(cs[i]), rs[i].alarm_codes(), "alarm codes of context {}", i);
                    prop_assert_eq!(
                        c_adapt(cs[i]).to_bits(),
                        rs[i].set_adaptation_state(-1.0).to_bits(),
                        "adaptation state of context {}", i
                    );
                    prop_assert_eq!(c_user(cs[i]), r_user(&rs[i]), "user data of context {}", i);
                }
            }
            // The C global default is never touched by these operations.
            prop_assert_eq!(
                c_adapt(core::ptr::null_mut()).to_bits(),
                Context::new().set_adaptation_state(-1.0).to_bits()
            );
            for c in cs {
                cmsDeleteContext(c);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// CheckProfileUserData

static C_FREE_COUNT: AtomicU32 = AtomicU32::new(0);

/// C: `FreeProfileUserData`. Counts the call. The data pointer is a sentinel and is not dereferenced.
unsafe extern "C" fn c_free_profile_user_data(_ctx: cmsContext, _data: *mut c_void) {
    C_FREE_COUNT.fetch_add(1, Ordering::SeqCst);
}

/// Drop-counting user value for the Rust side (the stand-in for the C free callback).
struct Counted(Arc<AtomicU32>);
impl Drop for Counted {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

/// C: `CheckProfileUserData`, step by step. The free count is recorded after each step, on both sides,
/// and the sequences must match. The "no free callback" case has no Rust counterpart (ownership moves
/// into the profile), so it is not part of this sequence.
#[test]
fn profile_user_data_free_sequence_matches_c() {
    // C side
    let c_seq: Vec<u32> = unsafe {
        C_FREE_COUNT.store(0, Ordering::SeqCst);
        let mut seq = Vec::new();
        let p1 = cmsCreateProfilePlaceholder(core::ptr::null_mut());
        let p2 = cmsCreateProfilePlaceholder(core::ptr::null_mut());
        seq.push(_cmsGetProfileUserData(p1).is_null() as u32); // initially NULL
        _cmsSetProfileUserData(p1, 0x1000 as *mut c_void, Some(c_free_profile_user_data));
        seq.push(C_FREE_COUNT.load(Ordering::SeqCst));
        _cmsSetProfileUserData(p1, 0x2000 as *mut c_void, Some(c_free_profile_user_data)); // frees 0x1000
        seq.push(C_FREE_COUNT.load(Ordering::SeqCst));
        _cmsSetProfileUserData(p2, 0x3000 as *mut c_void, Some(c_free_profile_user_data));
        seq.push(C_FREE_COUNT.load(Ordering::SeqCst));
        _cmsSetProfileUserData(p1, core::ptr::null_mut(), None); // frees 0x2000
        seq.push(C_FREE_COUNT.load(Ordering::SeqCst));
        seq.push(_cmsGetProfileUserData(p1).is_null() as u32);
        cmsCloseProfile(p1);
        seq.push(C_FREE_COUNT.load(Ordering::SeqCst));
        cmsCloseProfile(p2); // frees 0x3000
        seq.push(C_FREE_COUNT.load(Ordering::SeqCst));
        seq
    };

    // Rust side, same steps.
    let ctx = Context::new();
    let n = Arc::new(AtomicU32::new(0));
    let mut r_seq: Vec<u32> = Vec::new();
    let mut p1 = Profile::placeholder(&ctx);
    let mut p2 = Profile::placeholder(&ctx);
    r_seq.push(p1.user_data().is_none() as u32);
    p1.set_user_data(Some(Box::new(Counted(n.clone()))));
    r_seq.push(n.load(Ordering::SeqCst));
    p1.set_user_data(Some(Box::new(Counted(n.clone())))); // drops the old one
    r_seq.push(n.load(Ordering::SeqCst));
    p2.set_user_data(Some(Box::new(Counted(n.clone()))));
    r_seq.push(n.load(Ordering::SeqCst));
    p1.set_user_data(None); // drops
    r_seq.push(n.load(Ordering::SeqCst));
    r_seq.push(p1.user_data().is_none() as u32);
    drop(p1);
    r_seq.push(n.load(Ordering::SeqCst));
    drop(p2); // drops
    r_seq.push(n.load(Ordering::SeqCst));

    assert_eq!(c_seq, r_seq);
    assert_eq!(c_seq, vec![1, 0, 1, 1, 2, 1, 2, 3]);
}

// ---------------------------------------------------------------------------------------------
// CheckMutexPlugin replacement: gray-8 identity linearization

/// C: `CheckMutexPlugin`. The gray-8 identity linearization devicelink (gamma 1.0) through a dup chain.
/// The Rust output must equal the C output for every 8-bit input, and the four inputs of the C check
/// must come back unchanged.
#[test]
fn gray8_linearization_transform_matches_c() {
    let all: Vec<u8> = (0..=255u8).collect();
    let mut c_out = vec![0u8; 256];
    unsafe {
        let gamma = cmsBuildGamma(core::ptr::null_mut(), 1.0);
        let curves = [gamma];
        let h = cmsCreateLinearizationDeviceLinkTHR(core::ptr::null_mut(), SIG_GRAY_DATA, curves.as_ptr());
        cmsFreeToneCurve(gamma);
        let x = cmsCreateTransformTHR(core::ptr::null_mut(), h, TYPE_GRAY_8.0, h, TYPE_GRAY_8.0, INTENT_PERCEPTUAL, 0);
        assert!(!x.is_null());
        cmsDoTransform(x, all.as_ptr() as *const c_void, c_out.as_mut_ptr() as *mut c_void, 256);
        cmsDeleteTransform(x);
        cmsCloseProfile(h);
    }

    let ctx = Context::new();
    let cpy = ctx.dup(None);
    let cpy2 = cpy.dup(None);
    let linear = ToneCurve::build_gamma(&cpy2, 1.0).expect("gamma");
    let h = create_linearization_device_link(&cpy2, ColorSpaceSig::GRAY, &[linear]).expect("link");
    let x = Transform::new(&cpy2, &h, TYPE_GRAY_8, Some(&h), TYPE_GRAY_8, INTENT_PERCEPTUAL, 0).expect("xform");
    let mut r_out = vec![0u8; 256];
    x.apply(&all, &mut r_out, 256);

    assert_eq!(r_out, c_out, "gray-8 linearization differs from C");
    let input = [10u8, 20, 30, 40];
    let mut out = [0u8; 4];
    x.apply(&input, &mut out, 4);
    assert_eq!(out, input);
}
