//! Differential tests for the RGB565 formatter plug-ins (unit `test-plugin-formatters-pack`).
//!
//! C side: `c/shim_plugin_formatters.c` holds `my_Unroll565`, `my_Pack565` and the `CheckFormattersPlugin`
//! body verbatim. The Rust plug-ins live in `lcms-core/tests/common/plugin_formatters.rs` and are included
//! here by path. Unroll and pack are compared exhaustively over all 2^16 pixels, then the whole null
//! transform is compared end to end.
#![allow(dead_code)]
#[path = "../../lcms-core/tests/common/plugin_formatters.rs"]
mod plugin_formatters;

use lcms_core::format::TransformInfo;
use lcms_core::sig::{FLAGS_NULLTRANSFORM, INTENT_PERCEPTUAL};
use lcms_core::types::MAX_CHANNELS;
use lcms_core::virt::simple::create_lab2_profile;
use lcms_core::xform::Transform;
use lcms_core::Context;
use plugin_formatters::*;

extern "C" {
    fn pf_check_formatters_plugin(stream: *const u16, result: *mut u16, n: u32) -> i32;
    fn pf_unroll_all(w3_out: *mut u16);
    fn pf_pack_all(w3_in: *const u16, out: *mut u16, n: u32);
}

fn info(ctx: &Context) -> TransformInfo<'_> {
    TransformInfo { in_fmt: TYPE_RGB_565, out_fmt: TYPE_RGB_565, ctx, flags: 0 }
}

#[test]
fn unroll565_exhaustive_matches_c() {
    let mut c = vec![0u16; 65536 * 3];
    unsafe { pf_unroll_all(c.as_mut_ptr()) };
    let ctx = Context::new();
    let nfo = info(&ctx);
    for i in 0..65536usize {
        let mut w = [0u16; MAX_CHANNELS];
        let px = (i as u16).to_ne_bytes();
        assert_eq!(my_unroll565(&nfo, &mut w, &px, 0, 0), 2);
        assert_eq!(&w[..3], &c[3 * i..3 * i + 3], "pixel {i:#06x}");
    }
}

#[test]
fn pack565_exhaustive_matches_c() {
    // All 65536 values of each channel (in all three slots, rotated) cover every reachable input.
    let n = 65536usize;
    let mut w3 = vec![0u16; n * 3];
    for i in 0..n {
        let v = i as u16;
        w3[3 * i] = v;
        w3[3 * i + 1] = v.rotate_left(5);
        w3[3 * i + 2] = v.wrapping_mul(40503);
    }
    let mut c = vec![0u16; n];
    unsafe { pf_pack_all(w3.as_ptr(), c.as_mut_ptr(), n as u32) };
    let ctx = Context::new();
    let nfo = info(&ctx);
    for i in 0..n {
        let mut w = [0u16; MAX_CHANNELS];
        w[..3].copy_from_slice(&w3[3 * i..3 * i + 3]);
        let mut out = [0u8; 2];
        assert_eq!(my_pack565(&nfo, &w, &mut out, 0, 0), 2);
        assert_eq!(u16::from_ne_bytes(out), c[i], "input {:?}", &w3[3 * i..3 * i + 3]);
    }
}

fn rust_run(stream: &[u16]) -> Vec<u16> {
    let ctx = formatters_plugin_context();
    let prof = create_lab2_profile(&Context::new(), None).unwrap();
    let x = Transform::new(&ctx, &prof, TYPE_RGB_565, None, TYPE_RGB_565, INTENT_PERCEPTUAL, FLAGS_NULLTRANSFORM)
        .expect("null transform");
    let inp: Vec<u8> = stream.iter().flat_map(|v| v.to_ne_bytes()).collect();
    let mut out = vec![0u8; inp.len()];
    x.apply(&inp, &mut out, stream.len() as u32);
    out.chunks(2).map(|c| u16::from_ne_bytes([c[0], c[1]])).collect()
}

#[test]
fn check_formatters_plugin_matches_c() {
    let stream = [0xffffu16, 0x1234, 0x0000, 0x33dd];
    let mut c = [0u16; 4];
    assert_eq!(unsafe { pf_check_formatters_plugin(stream.as_ptr(), c.as_mut_ptr(), 4) }, 1);
    assert_eq!(c, stream);
    assert_eq!(rust_run(&stream), c);
}

#[test]
fn null_transform_exhaustive_matches_c() {
    let stream: Vec<u16> = (0..=u16::MAX).collect();
    let mut c = vec![0u16; stream.len()];
    assert_eq!(unsafe { pf_check_formatters_plugin(stream.as_ptr(), c.as_mut_ptr(), stream.len() as u32) }, 1);
    assert_eq!(rust_run(&stream), c);
}

// Forces the lcms-diff crate (and with it the C reference library) to be linked.
#[test]
fn c_reference_linked() {
    let _ = lcms_diff::ffi::cmsCreateContext as unsafe extern "C" fn(*mut core::ffi::c_void, *mut core::ffi::c_void) -> _;
}
