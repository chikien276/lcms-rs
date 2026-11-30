//! core-context differential tests: context defaults, alarm codes, adaptation state, dup, user data.
use lcms_core::Context;
use lcms_diff::ffi::*;
use std::sync::Arc;

fn c_alarm(c: cmsContext) -> [u16; 16] {
    let mut a = [0u16; 16];
    unsafe { cmsGetAlarmCodesTHR(c, a.as_mut_ptr()) };
    a
}

#[test]
fn defaults_match_c() {
    unsafe {
        let c = cmsCreateContext(core::ptr::null_mut(), core::ptr::null_mut());
        let r = Context::new();
        assert_eq!(c_alarm(c), r.alarm_codes());
        assert_eq!(cmsSetAdaptationStateTHR(c, -1.0).to_bits(), r.set_adaptation_state(-1.0).to_bits());
        cmsDeleteContext(c);
    }
}

#[test]
fn set_dup_unregister_match_c() {
    unsafe {
        let c = cmsCreateContext(core::ptr::null_mut(), 5usize as *mut _);
        let r = Context::with_user_data(Arc::new(5usize));
        let codes: [u16; 16] = core::array::from_fn(|i| (i as u16).wrapping_mul(4099));
        cmsSetAlarmCodesTHR(c, codes.as_ptr());
        r.set_alarm_codes(&codes);
        for d in [0.0, 0.3, 1.0, -1.0, 2.5, -0.5] {
            let cv = cmsSetAdaptationStateTHR(c, d);
            let rv = r.set_adaptation_state(d);
            assert_eq!(cv.to_bits(), rv.to_bits(), "d={d}");
        }
        // dup: state is copied, then independent
        let cd = cmsDupContext(c, core::ptr::null_mut());
        let rd = r.dup(None);
        assert_eq!(c_alarm(cd), rd.alarm_codes());
        assert_eq!(cmsGetContextUserData(cd) as usize, 5);
        assert_eq!(*rd.user_data().unwrap().downcast_ref::<usize>().unwrap(), 5);
        cmsSetAlarmCodesTHR(c, [0u16; 16].as_ptr());
        r.set_alarm_codes(&[0; 16]);
        assert_eq!(c_alarm(cd), rd.alarm_codes());
        assert_eq!(c_alarm(c), r.alarm_codes());
        // unregister leaves alarm codes alone
        cmsUnregisterPluginsTHR(cd);
        let mut rd = rd;
        rd.unregister_plugins();
        assert_eq!(c_alarm(cd), rd.alarm_codes());
        cmsDeleteContext(cd);
        cmsDeleteContext(c);
    }
}
