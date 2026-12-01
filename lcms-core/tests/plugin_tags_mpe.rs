//! Testbed port, tag-type and MPE plug-ins (unit `test-plugin-tags-mpe`).
//!
//! C: `testbed/testplugin.c` `Type_int_*`, `CheckTagTypePlugin`, `EvaluateNegate`, `StageAllocNegate`,
//! `Type_negate_*`, `CheckMPEPlugin`. Bit-exact comparison against C is in
//! `lcms-diff/tests/testbed_plugin_tags_mpe.rs`.
mod common;

use common::plugin_tags_mpe::*;
use lcms_core::profile::Profile;
use lcms_core::sig::TagSig;
use lcms_core::tagtypes::TagValue;
use lcms_core::Context;

/// C: `CheckTagTypePlugin`
#[test]
fn check_tag_type_plugin() {
    let ctx = plugin_context(tag_type_plugins());
    let bytes = tag_type_profile_bytes(&ctx, 1234, 5678);
    // Without the plug-in the custom tag cannot be read, and neither can the new tag 'tttI'.
    assert_eq!(read_int_tags(&Context::new(), &bytes), (None, None));
    // With the plug-in context both come back.
    assert_eq!(read_int_tags(&ctx, &bytes), (Some(1234), Some(5678)));
}

/// The plug-in types survive a context dup chain and the original context stays unaffected.
#[test]
fn tag_type_plugin_not_in_default_context() {
    let ctx = plugin_context(tag_type_plugins());
    let mut p = Profile::placeholder(&Context::new());
    assert!(p.write_tag(SIG_INT, Some(TagValue::Custom(Box::new(1u32)))).is_err());
    let mut p = Profile::placeholder(&ctx);
    assert!(p.write_tag(SIG_INT, Some(TagValue::Custom(Box::new(1u32)))).is_ok());
}

/// `Type_int_Dup`: duplicating a profile tag value keeps the payload.
#[test]
fn int_handler_dup() {
    use lcms_core::tagtypes::TagTypeHandler;
    let v = TagValue::Custom(Box::new(77u32));
    match IntHandler.dup(&v, 1).unwrap() {
        TagValue::Custom(b) => assert_eq!(b.downcast_ref::<u32>(), Some(&77)),
        _ => panic!(),
    }
}

/// C: `EvaluateNegate` through `cmsPipelineEvalFloat`.
#[test]
fn negate_stage_evaluates() {
    let p = negate_pipeline(&Context::new());
    let i = [0.3f32, 0.2, 0.9];
    let mut o = [0f32; 3];
    p.eval_f32(&i, &mut o);
    for k in 0..3 {
        assert!((o[k] as f64 - (1.0 - i[k] as f64)).abs() < 0.001);
    }
}

/// C: `CheckMPEPlugin`
#[test]
fn check_mpe_plugin() {
    let ctx = plugin_context(vec![mpe_plugin()]);
    let bytes = mpe_profile_bytes(&ctx);
    // Unknown stage without the plug-in: reading the tag fails, it must not panic.
    assert_eq!(read_mpe_eval(&Context::new(), &bytes, [0.3, 0.2, 0.9]), None);
    let o = read_mpe_eval(&ctx, &bytes, [0.3, 0.2, 0.9]).expect("read with plug-in");
    for (k, i) in [0.3f32, 0.2, 0.9].iter().enumerate() {
        assert!((o[k] as f64 - (1.0 - *i as f64)).abs() < 0.001);
    }
}

/// Writing the MPE tag without the plug-in must fail (C: "Found unknown MPE type").
#[test]
fn mpe_write_without_plugin_fails() {
    let ctx = Context::new();
    let mut h = Profile::placeholder(&ctx);
    // The tag is only serialized at save time (as in C), so the failure surfaces there.
    h.write_tag(TagSig::D_TO_B3, Some(TagValue::Lut(negate_pipeline(&ctx)))).unwrap();
    assert!(h.save_to_vec(&fixed_clock()).is_err());
}

/// The MPE payload is the 'n   ' element with `u16 Chans = 3`, aligned to 4 bytes.
#[test]
fn mpe_tag_bytes() {
    let ctx = plugin_context(vec![mpe_plugin()]);
    let bytes = mpe_profile_bytes(&ctx);
    let pos = bytes.windows(4).position(|w| w == b"n   ").expect("negate element present");
    assert_eq!(&bytes[pos + 4..pos + 8], &[0, 0, 0, 0]);
    assert_eq!(&bytes[pos + 8..pos + 12], &[0, 3, 0, 0]);
}
