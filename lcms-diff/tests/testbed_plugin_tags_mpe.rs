//! Differential tests for the tag-type and MPE plug-in checks (unit `test-plugin-tags-mpe`).
//!
//! C side: `c/shim_plugin_tags_mpe.c` holds `Type_int_*`, the plug-in descriptors, `Type_negate_*` and the
//! halves of `CheckTagTypePlugin` / `CheckMPEPlugin` verbatim. The Rust plug-ins live in
//! `lcms-core/tests/common/plugin_tags_mpe.rs`, included here by path. Serialized profiles are compared
//! byte for byte, except the header creation date (bytes 24..36), which comes from the wall clock in C.
#![allow(dead_code)]
#[path = "../../lcms-core/tests/common/plugin_tags_mpe.rs"]
mod plugin_tags_mpe;

use lcms_core::Context;
use plugin_tags_mpe::*;
use proptest::prelude::*;

extern "C" {
    fn ptm_tag_type_save(my: u32, my32: u32, out: *mut u8, len: *mut u32) -> i32;
    fn ptm_tag_type_read(data: *const u8, len: u32, with_plugin: i32, found: *mut i32, val: *mut u32) -> i32;
    fn ptm_negate_eval(input: *const f32, out: *mut f32);
    fn ptm_mpe_save(out: *mut u8, len: *mut u32) -> i32;
    fn ptm_mpe_read(data: *const u8, len: u32, with_plugin: i32, input: *const f32, out: *mut f32) -> i32;
}

fn c_tag_bytes(a: u32, b: u32) -> Vec<u8> {
    let mut n = 0u32;
    assert_eq!(unsafe { ptm_tag_type_save(a, b, std::ptr::null_mut(), &mut n) }, 1);
    let mut v = vec![0u8; n as usize];
    assert_eq!(unsafe { ptm_tag_type_save(a, b, v.as_mut_ptr(), &mut n) }, 1);
    v
}

fn c_mpe_bytes() -> Vec<u8> {
    let mut n = 0u32;
    assert_eq!(unsafe { ptm_mpe_save(std::ptr::null_mut(), &mut n) }, 1);
    let mut v = vec![0u8; n as usize];
    assert_eq!(unsafe { ptm_mpe_save(v.as_mut_ptr(), &mut n) }, 1);
    v
}

/// Zeroes the header creation date (offset 24, 12 bytes).
fn mask_date(mut v: Vec<u8>) -> Vec<u8> {
    v[24..36].fill(0);
    v
}

fn c_read_int(data: &[u8], with: bool) -> (Option<u32>, Option<u32>) {
    let mut found = [0i32; 2];
    let mut val = [0u32; 2];
    assert_eq!(unsafe { ptm_tag_type_read(data.as_ptr(), data.len() as u32, with as i32, found.as_mut_ptr(), val.as_mut_ptr()) }, 1);
    ((found[0] != 0).then_some(val[0]), (found[1] != 0).then_some(val[1]))
}

fn c_read_mpe(data: &[u8], with: bool, input: [f32; 3]) -> Option<[f32; 3]> {
    let mut out = [0f32; 3];
    let r = unsafe { ptm_mpe_read(data.as_ptr(), data.len() as u32, with as i32, input.as_ptr(), out.as_mut_ptr()) };
    assert!(r >= 0, "C open failed");
    (r == 1).then_some(out)
}

#[test]
fn tag_type_profile_bytes_match_c() {
    let ctx = plugin_context(tag_type_plugins());
    let r = tag_type_profile_bytes(&ctx, 1234, 5678);
    let c = c_tag_bytes(1234, 5678);
    assert_eq!(mask_date(r), mask_date(c));
}

#[test]
fn tag_type_read_matches_c() {
    let ctx = plugin_context(tag_type_plugins());
    let c_bytes = c_tag_bytes(1234, 5678);
    // Cross reads: each library reads the other's bytes, with and without the plug-in.
    assert_eq!(c_read_int(&c_bytes, true), (Some(1234), Some(5678)));
    assert_eq!(read_int_tags(&ctx, &c_bytes), (Some(1234), Some(5678)));
    assert_eq!(c_read_int(&c_bytes, false), (None, None));
    assert_eq!(read_int_tags(&Context::new(), &c_bytes), (None, None));
    let r_bytes = tag_type_profile_bytes(&ctx, 1234, 5678);
    assert_eq!(c_read_int(&r_bytes, true), (Some(1234), Some(5678)));
    assert_eq!(c_read_int(&r_bytes, false), (None, None));
}

#[test]
fn mpe_profile_bytes_match_c() {
    let ctx = plugin_context(vec![mpe_plugin()]);
    assert_eq!(mask_date(mpe_profile_bytes(&ctx)), mask_date(c_mpe_bytes()));
}

#[test]
fn mpe_read_matches_c() {
    let ctx = plugin_context(vec![mpe_plugin()]);
    let cb = c_mpe_bytes();
    let rb = mpe_profile_bytes(&ctx);
    let i = [0.3f32, 0.2, 0.9];
    for bytes in [&cb, &rb] {
        assert_eq!(c_read_mpe(bytes, false, i), None);
        assert_eq!(read_mpe_eval(&Context::new(), bytes, i), None);
        let c = c_read_mpe(bytes, true, i).expect("C read");
        let r = read_mpe_eval(&ctx, bytes, i).expect("Rust read");
        assert_eq!(c.map(f32::to_bits), r.map(f32::to_bits));
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(2000))]

    #[test]
    fn negate_eval_bit_exact(a in -2.0f32..3.0, b in -2.0f32..3.0, c in -2.0f32..3.0) {
        let i = [a, b, c];
        let mut co = [0f32; 3];
        unsafe { ptm_negate_eval(i.as_ptr(), co.as_mut_ptr()) };
        let p = negate_pipeline(&Context::new());
        let mut ro = [0f32; 3];
        p.eval_f32(&i, &mut ro);
        prop_assert_eq!(co.map(f32::to_bits), ro.map(f32::to_bits));
    }

    #[test]
    fn tag_values_round_trip_match_c(a in any::<u32>(), b in any::<u32>()) {
        let ctx = plugin_context(tag_type_plugins());
        let r = tag_type_profile_bytes(&ctx, a, b);
        let c = c_tag_bytes(a, b);
        prop_assert_eq!(mask_date(r.clone()), mask_date(c));
        prop_assert_eq!(c_read_int(&r, true), (Some(a), Some(b)));
        prop_assert_eq!(read_int_tags(&ctx, &r), (Some(a), Some(b)));
    }
}

// Forces the lcms-diff crate (and with it the C reference library) to be linked.
#[test]
fn c_reference_linked() {
    let _ = lcms_diff::ffi::cmsCreateContext as unsafe extern "C" fn(*mut core::ffi::c_void, *mut core::ffi::c_void) -> _;
}
