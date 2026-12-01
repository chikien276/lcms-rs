//! Replacement for `CheckMutexPlugin` (unit `test-plugin-context`, `testbed/testplugin.c`).
//!
//! The C mutex plug-in is removed (PLAN 6.6). Rust gets the same guarantee from `Send + Sync` bounds on
//! `Context` and `Transform`. This test builds the C check's gray-8 identity linearization devicelink
//! through a dup chain (cpy2 of cpy of ctx), then shares one transform across threads. Each thread
//! also dups the context and builds its own transform. Every thread must get In == Out on
//! {10, 20, 30, 40}.
use lcms_core::format::TYPE_GRAY_8;
use lcms_core::gamma::ToneCurve;
use lcms_core::profile::Profile;
use lcms_core::sig::{ColorSpaceSig, INTENT_PERCEPTUAL};
use lcms_core::virt::simple::create_linearization_device_link;
use lcms_core::xform::Transform;
use lcms_core::Context;

const IN: [u8; 4] = [10, 20, 30, 40];

fn assert_send_sync<T: Send + Sync>() {}

/// C: `CheckMutexPlugin`. Builds the gray linearization devicelink for `ctx` and a transform from it.
fn gray_identity_transform(ctx: &Context) -> Transform {
    let linear = ToneCurve::build_gamma(ctx, 1.0).expect("gamma 1.0");
    let h: Profile = create_linearization_device_link(ctx, ColorSpaceSig::GRAY, &[linear]).expect("link");
    Transform::new(ctx, &h, TYPE_GRAY_8, Some(&h), TYPE_GRAY_8, INTENT_PERCEPTUAL, 0).expect("xform")
}

#[test]
fn context_transform_and_profile_are_send_sync() {
    assert_send_sync::<Context>();
    assert_send_sync::<Transform>();
    assert_send_sync::<lcms_core::gamma::ToneCurve>();
}

/// C: `CheckMutexPlugin`, single-thread body. Dup chain, then identity round trip on gray 8.
#[test]
fn gray8_identity_through_dup_chain() {
    let ctx = Context::new();
    let cpy = ctx.dup(None);
    let cpy2 = cpy.dup(None);
    drop(ctx);
    drop(cpy);

    let x = gray_identity_transform(&cpy2);
    let mut out = [0u8; 4];
    x.apply(&IN, &mut out, 4);
    assert_eq!(out, IN);
}

/// Shares one transform (built in a dup'd context) across threads, and builds transforms in each thread
/// from a clone of the context. All outputs must equal the input.
#[test]
fn transform_shared_across_threads_is_identity() {
    let ctx = Context::new();
    let cpy2 = ctx.dup(None).dup(None);
    let shared = gray_identity_transform(&cpy2);

    std::thread::scope(|s| {
        let handles: Vec<_> = (0..4)
            .map(|i| {
                let shared = &shared;
                let thread_ctx = cpy2.clone();
                s.spawn(move || {
                    // Shared transform, many calls.
                    for _ in 0..1000 {
                        let mut out = [0u8; 4];
                        shared.apply(&IN, &mut out, 4);
                        assert_eq!(out, IN, "thread {i} shared transform");
                    }
                    // Per-thread transform from a cloned context.
                    let own = gray_identity_transform(&thread_ctx.dup(None));
                    let mut out = [0u8; 4];
                    own.apply(&IN, &mut out, 4);
                    assert_eq!(out, IN, "thread {i} own transform");
                })
            })
            .collect();
        for h in handles {
            h.join().expect("thread panicked");
        }
    });
}
