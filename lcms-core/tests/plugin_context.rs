//! Testbed port, context and profile user-data checks (unit `test-plugin-context`).
//!
//! C: `testbed/testplugin.c` `DupContext`, `CheckSimpleContext`, `CheckAlarmColorsContext`,
//! `CheckAdaptationStateContext`, `FreeProfileUserData`, `CheckProfileUserData`, and the drop-only
//! replacement for `CheckAllocContext` (PLAN 6.4 and `port/analysis/testplugin.md` section 1).
//!
//! The memory plug-in and the mutex plug-in are gone, so their checks are not ported. The Send+Sync
//! threaded transform test lives in `lcms-std/tests/plugin_context_threads.rs`.
//!
//! The C global default context (`cmsCreateContext(NULL, NULL)` state) has no Rust counterpart. A fresh
//! `Context::new()` plays that role, so "the default did not change" is checked against a new context.
//! Bit-exact comparison against the C library lives in `lcms-diff/tests/testbed_plugin_context.rs`.

use lcms_core::io::IoHandler;
use lcms_core::profile::{HeaderHandler, Profile};
use lcms_core::types::MAX_CHANNELS;
use lcms_core::{Context, Plugin};
use std::any::Any;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// C: `codes[]` of `CheckAlarmColorsContext`.
const ALARM_CODES: [u16; 16] = [
    0x0000, 0x1111, 0x2222, 0x3333, 0x4444, 0x5555, 0x6666, 0x7777, 0x8888, 0x9999, 0xaaaa, 0xbbbb, 0xcccc, 0xdddd,
    0xeeee, 0xffff,
];

/// Counts drops of the value it owns. The Rust stand-in for the C free callback counter.
struct DropCounter {
    drops: Arc<AtomicUsize>,
}

impl Drop for DropCounter {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::SeqCst);
    }
}

fn counter() -> (Arc<AtomicUsize>, DropCounter) {
    let n = Arc::new(AtomicUsize::new(0));
    (n.clone(), DropCounter { drops: n })
}

fn user_int(c: &Context) -> Option<i32> {
    c.user_data().and_then(|d| d.downcast_ref::<i32>()).copied()
}

// ---------------------------------------------------------------------------------------------
// DupContext and CheckSimpleContext

/// C: `CheckSimpleContext`. Three-level dup chain. Dup with no new user data inherits it, dup with
/// new user data overrides it.
#[test]
fn simple_context_user_data_inherits_and_overrides() {
    let a: Arc<dyn Any + Send + Sync> = Arc::new(1i32);
    let c1 = Context::with_user_data(a.clone());
    let c2 = c1.dup(None);
    let c3 = c2.dup(None);
    // "User data should have been propagated"
    assert_eq!(user_int(&c3), Some(1));
    // Each level keeps the same pointer as the root.
    assert!(Arc::ptr_eq(&c3.user_data_arc().unwrap(), &a));

    // "Modification of user data": the new value wins at the dup that receives it, and its children
    // inherit it.
    let c1 = Context::new();
    let c2 = c1.dup(Some(Arc::new(0i32)));
    let c3 = c2.dup(Some(Arc::new(32i32)));
    assert_eq!(user_int(&c3), Some(32));
    assert_eq!(user_int(&c2), Some(0));
    assert_eq!(user_int(&c1), None);
    let c4 = c3.dup(None);
    assert_eq!(user_int(&c4), Some(32));
}

/// Dup with a new user value does not change the parent.
#[test]
fn dup_user_data_override_leaves_parent() {
    let c1 = Context::with_user_data(Arc::new(1i32));
    let _c2 = c1.dup(Some(Arc::new(2i32)));
    assert_eq!(user_int(&c1), Some(1));
}

/// Context with no user data reports none, and dup keeps that.
#[test]
fn absent_user_data_stays_absent() {
    let c1 = Context::new();
    let c2 = c1.dup(None);
    assert!(c2.user_data().is_none());
    assert!(c2.user_data_arc().is_none());
}

// ---------------------------------------------------------------------------------------------
// CheckAlarmColorsContext

/// C: `CheckAlarmColorsContext`. Codes set on c1 are visible through a dup chain.
#[test]
fn alarm_codes_visible_through_dup_chain() {
    let c1 = Context::new();
    c1.set_alarm_codes(&ALARM_CODES);
    let c2 = c1.dup(None);
    let c3 = c2.dup(None);
    assert_eq!(c3.alarm_codes(), ALARM_CODES);
}

/// Dup copies the codes, after which the two contexts are independent (C: separate chunks).
#[test]
fn alarm_codes_after_dup_are_independent() {
    let c1 = Context::new();
    c1.set_alarm_codes(&ALARM_CODES);
    let c2 = c1.dup(None);
    c2.set_alarm_codes(&[0x1234; MAX_CHANNELS]);
    assert_eq!(c1.alarm_codes(), ALARM_CODES);
    assert_eq!(c2.alarm_codes()[0], 0x1234);
    c1.set_alarm_codes(&[0x4321; MAX_CHANNELS]);
    assert_eq!(c2.alarm_codes()[0], 0x1234);
}

/// Default alarm codes, as C (`0x7F00` on the first three channels, zero after).
#[test]
fn alarm_codes_default() {
    let c = Context::new();
    let a = c.alarm_codes();
    assert_eq!(&a[..3], &[0x7F00; 3]);
    assert!(a[3..].iter().all(|&v| v == 0));
}

// ---------------------------------------------------------------------------------------------
// CheckAdaptationStateContext

/// C: `CheckAdaptationStateContext`. The value set on c1 is visible in the dup chain and does not alter
/// the default. `set(-1)` only queries.
#[test]
fn adaptation_state_visible_through_chain_and_default_unchanged() {
    let old1 = Context::new().set_adaptation_state(-1.0);

    let c1 = Context::new();
    c1.set_adaptation_state(0.7);
    let c2 = c1.dup(None);
    let c3 = c2.dup(None);

    assert!((c3.set_adaptation_state(-1.0) - 0.7).abs() < 0.001);
    // Querying does not change the value.
    assert_eq!(c3.set_adaptation_state(-1.0), 0.7);

    let old2 = Context::new().set_adaptation_state(-1.0);
    assert_eq!(old1, old2, "adaptation state of a fresh context has changed");
}

/// Writes after dup stay in their own context (C: each context owns its adaptation state).
#[test]
fn adaptation_state_after_dup_is_independent() {
    let c1 = Context::new();
    c1.set_adaptation_state(0.7);
    let c2 = c1.dup(None);
    c2.set_adaptation_state(0.2);
    assert_eq!(c1.set_adaptation_state(-1.0), 0.7);
    assert_eq!(c2.set_adaptation_state(-1.0), 0.2);
}

/// `set` returns the previous value, and a negative argument leaves the state unchanged.
#[test]
fn adaptation_state_set_returns_previous_and_negative_queries() {
    let c = Context::new();
    assert_eq!(c.set_adaptation_state(-1.0), 1.0);
    assert_eq!(c.set_adaptation_state(0.5), 1.0);
    assert_eq!(c.set_adaptation_state(-2.0), 0.5);
    assert_eq!(c.set_adaptation_state(-1.0), 0.5);
}

// ---------------------------------------------------------------------------------------------
// Context drop smoke test (replaces CheckAllocContext)

/// Replaces `CheckAllocContext`. Creating, duplicating and dropping contexts frees everything they own.
/// User data and plug-ins are shared by `Arc`, so a `Weak` handle dies only when the last context that
/// reaches it is dropped.
#[test]
fn contexts_free_user_data_and_plugins_when_last_clone_drops() {
    struct Hdr(#[allow(dead_code)] Arc<()>);
    impl HeaderHandler for Hdr {
        fn read(&self, _: &mut Profile, _: &mut dyn IoHandler) -> bool {
            true
        }
        fn write(&self, _: &Profile, _: &mut dyn IoHandler) -> bool {
            true
        }
    }

    let (user_n, user_counter) = counter();
    let user_arc = Arc::new(user_counter);
    let user_weak = Arc::downgrade(&user_arc);

    let plugin_token = Arc::new(());
    let plugin_weak = Arc::downgrade(&plugin_token);

    let mut c1 = Context::with_user_data(user_arc.clone());
    drop(user_arc);
    c1.register(Plugin::Header { icc_version: 0x0400_0000, handler: Arc::new(Hdr(plugin_token)) }).unwrap();
    let c2 = c1.dup(None);
    let c3 = c2.dup(None);

    assert!(user_weak.upgrade().is_some());
    assert!(plugin_weak.upgrade().is_some());
    drop(c1);
    drop(c2);
    assert!(user_weak.upgrade().is_some(), "child still holds the user data");
    assert!(plugin_weak.upgrade().is_some(), "child still holds the plug-in");
    drop(c3);
    assert!(user_weak.upgrade().is_none(), "user data leaked after every context was dropped");
    assert!(plugin_weak.upgrade().is_none(), "plug-in leaked after every context was dropped");
    assert_eq!(user_n.load(Ordering::SeqCst), 1, "user data dropped more or less than once");
}

/// Layered dup chain whose parents are dropped before the child is used (C: `CheckTagTypePlugin` and
/// `CheckMPEPlugin` do this). The child keeps working and still has the alarm codes.
#[test]
fn child_survives_dropping_parents() {
    let c1 = Context::new();
    c1.set_alarm_codes(&ALARM_CODES);
    c1.set_adaptation_state(0.7);
    let c2 = c1.dup(Some(Arc::new(9i32)));
    let c3 = c2.dup(None);
    drop(c1);
    drop(c2);
    assert_eq!(c3.alarm_codes(), ALARM_CODES);
    assert!((c3.set_adaptation_state(-1.0) - 0.7).abs() < 0.001);
    assert_eq!(user_int(&c3), Some(9));
}

// ---------------------------------------------------------------------------------------------
// FreeProfileUserData and CheckProfileUserData

/// C: `CheckProfileUserData`. Initially none. Replace drops the old value once. Clear drops the value.
/// Each profile has its own value. Closing a profile drops its value.
#[test]
fn profile_user_data_ownership() {
    let ctx = Context::new();
    let (n1, d1) = counter();
    let (n2, d2) = counter();
    let (n3, d3) = counter();

    let mut p1 = Profile::placeholder(&ctx);
    let mut p2 = Profile::placeholder(&ctx);
    assert!(p1.user_data().is_none(), "profile user data is not initially None");

    p1.set_user_data(Some(Box::new(d1)));
    assert!(p1.user_data().unwrap().downcast_ref::<DropCounter>().is_some());
    assert_eq!(n1.load(Ordering::SeqCst), 0);

    // Replacing the value frees the old one exactly once.
    p1.set_user_data(Some(Box::new(d2)));
    assert_eq!(n1.load(Ordering::SeqCst), 1, "replacing did not free old data");
    assert_eq!(n2.load(Ordering::SeqCst), 0);

    p2.set_user_data(Some(Box::new(d3)));
    assert_eq!(n3.load(Ordering::SeqCst), 0);

    // Clearing frees the value.
    p1.set_user_data(None);
    assert_eq!(n2.load(Ordering::SeqCst), 1, "clearing did not free data");
    assert!(p1.user_data().is_none());

    // Closing the empty profile frees nothing more.
    drop(p1);
    assert_eq!(n2.load(Ordering::SeqCst), 1);
    assert_eq!(n3.load(Ordering::SeqCst), 0);

    // Closing the profile that still owns data frees it.
    drop(p2);
    assert_eq!(n3.load(Ordering::SeqCst), 1, "custom profile user data was not freed on close");
}

/// Ownership moves into the profile on set. The caller keeps no handle, so the value is freed exactly
/// once, on close, with no double free.
#[test]
fn profile_user_data_owned_until_close() {
    let ctx = Context::new();
    let (n, d) = counter();
    let mut p = Profile::placeholder(&ctx);
    p.set_user_data(Some(Box::new(d)));
    assert_eq!(n.load(Ordering::SeqCst), 0);
    drop(p);
    assert_eq!(n.load(Ordering::SeqCst), 1);
}

/// `set` with the same kind of value replaces it, and `user_data` downcasts it.
#[test]
fn profile_user_data_round_trip() {
    let ctx = Context::new();
    let mut p = Profile::placeholder(&ctx);
    p.set_user_data(Some(Box::new(7u32)));
    assert_eq!(p.user_data().and_then(|d| d.downcast_ref::<u32>()), Some(&7));
    p.set_user_data(Some(Box::new(8u32)));
    assert_eq!(p.user_data().and_then(|d| d.downcast_ref::<u32>()), Some(&8));
}
