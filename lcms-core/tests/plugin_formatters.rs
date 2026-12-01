//! Testbed port, formatter plug-ins (unit `test-plugin-formatters-pack`).
//!
//! C: `testbed/testplugin.c` `my_Unroll565`, `my_Pack565`, `my_FormatterFactory(2)`, `CheckFormattersPlugin`
//! and `CheckMethodPackDoublesFromFloat`. Bit-exact comparison against C is in
//! `lcms-diff/tests/testbed_plugin_formatters.rs`.
//!
//! `CheckMethodPackDoublesFromFloat` installs `FullTransformPluginSample` in C. That plug-in only claims
//! GRAY_8 output, so it never touches this Lab -> CMYK transform and is not installed here. `test2.icc`
//! comes from `include_bytes!` (via `common::fixture`).
mod common;

use common::plugin_formatters::*;
use common::{fixture, Harness};
use lcms_core::format::*;
use lcms_core::pcs::lab::lab_encoded_to_float;
use lcms_core::profile::Profile;
use lcms_core::sig::{FLAGS_NULLTRANSFORM, INTENT_PERCEPTUAL};
use lcms_core::virt::simple::create_lab2_profile;
use lcms_core::xform::Transform;

fn words_to_bytes(w: &[u16]) -> Vec<u8> {
    w.iter().flat_map(|v| v.to_ne_bytes()).collect()
}
fn bytes_to_words(b: &[u8]) -> Vec<u16> {
    b.chunks(2).map(|c| u16::from_ne_bytes([c[0], c[1]])).collect()
}

/// Runs the RGB565 null transform of `CheckFormattersPlugin` over `stream`.
pub fn run_565(stream: &[u16]) -> Vec<u16> {
    let ctx = formatters_plugin_context();
    let x = Transform::new(&ctx, &null_profile(), TYPE_RGB_565, None, TYPE_RGB_565, INTENT_PERCEPTUAL, FLAGS_NULLTRANSFORM)
        .expect("null transform");
    let inp = words_to_bytes(stream);
    let mut out = vec![0u8; inp.len()];
    x.apply(&inp, &mut out, stream.len() as u32);
    bytes_to_words(&out)
}

// C passes NULL profiles; the Rust API wants a profile reference that the null transform never reads.
fn null_profile() -> Profile {
    create_lab2_profile(&lcms_core::Context::new(), None).unwrap()
}

/// C: `CheckFormattersPlugin`
#[test]
fn check_formatters_plugin_round_trip() {
    let stream = [0xffffu16, 0x1234, 0x0000, 0x33dd];
    assert_eq!(run_565(&stream), stream);
}

/// Every one of the 2^16 pixels survives unroll then pack.
#[test]
fn rgb565_round_trip_exhaustive() {
    let stream: Vec<u16> = (0..=u16::MAX).collect();
    assert_eq!(run_565(&stream), stream);
}

/// Unroll rounding: channel maxima map to 65535 and zero to zero.
#[test]
fn unroll565_known_values() {
    let ctx = lcms_core::Context::new();
    let info = TransformInfo { in_fmt: TYPE_RGB_565, out_fmt: TYPE_RGB_565, ctx: &ctx, flags: 0 };
    let mut w = [0u16; lcms_core::types::MAX_CHANNELS];
    let px = 0xffffu16.to_ne_bytes();
    assert_eq!(my_unroll565(&info, &mut w, &px, 0, 0), 2);
    assert_eq!(&w[..3], &[65535, 65535, 65535]);
    let px = 0u16.to_ne_bytes();
    my_unroll565(&info, &mut w, &px, 0, 0);
    assert_eq!(&w[..3], &[0, 0, 0]);
    // r = 1 of 31 -> floor(65535/31 + 0.5) = 2114 (stored in w[2])
    let px = 1u16.to_ne_bytes();
    my_unroll565(&info, &mut w, &px, 0, 0);
    assert_eq!(w[2], 2114);
}

/// Factories answer only for their own direction, type and non-float flag.
#[test]
fn factories_selective() {
    use lcms_core::format::FormatterFactory;
    assert!(Factory565In.get(TYPE_RGB_565, Direction::Input, 0).is_some());
    assert!(Factory565In.get(TYPE_RGB_565, Direction::Output, 0).is_none());
    assert!(Factory565In.get(TYPE_RGB_565, Direction::Input, CMS_PACK_FLAGS_FLOAT).is_none());
    assert!(Factory565In.get(TYPE_RGB_8, Direction::Input, 0).is_none());
    assert!(Factory565Out.get(TYPE_RGB_565, Direction::Output, 0).is_some());
    assert!(Factory565Out.get(TYPE_RGB_565, Direction::Input, 0).is_none());
}

/// The output plug-in lives only in the dup, so the root context cannot build the transform's packer.
#[test]
fn plugin_visibility_follows_dup_chain() {
    use lcms_core::pack::registry::get_formatter;
    let ctx = formatters_plugin_context();
    assert!(get_formatter(&ctx, TYPE_RGB_565, Direction::Input, 0).is_some());
    assert!(get_formatter(&ctx, TYPE_RGB_565, Direction::Output, 0).is_some());
    let fresh = lcms_core::Context::new();
    assert!(get_formatter(&fresh, TYPE_RGB_565, Direction::Input, 0).is_none());
}

fn pack_doubles(lab: &[(f64, f64, f64)], planar_n: usize) -> Vec<f64> {
    let ctx = lcms_core::Context::new();
    let lab_p = create_lab2_profile(&ctx, None).unwrap();
    let cmyk = Profile::open_mem(&ctx, fixture("test2.icc")).unwrap();
    let out_fmt = PixelFormat(
        colorspace_sh(PT_CMYK) | planar_sh(1) | channels_sh(4) | bytes_sh(0) | float_sh(1),
    );
    let x = Transform::new(&ctx, &lab_p, TYPE_Lab_DBL, Some(&cmyk), out_fmt, INTENT_PERCEPTUAL, 0).unwrap();
    let mut inp = Vec::new();
    for l in lab {
        for v in [l.0, l.1, l.2] {
            inp.extend_from_slice(&v.to_ne_bytes());
        }
    }
    let n = lab.len();
    assert_eq!(n, planar_n);
    let mut out = vec![0u8; n * 4 * 8];
    x.apply(&inp, &mut out, n as u32);
    out.chunks(8).map(|c| f64::from_ne_bytes(c.try_into().unwrap())).collect()
}

/// C: `CheckMethodPackDoublesFromFloat`. The C test only asserts the ink thresholds. The Black and Blue
/// colors are processed one pixel at a time, like in C.
#[test]
fn check_method_pack_doubles_from_float() {
    let _h = Harness::new();
    let black = lab_encoded_to_float(&[0, 32768, 32768]);
    let blue = lab_encoded_to_float(&[0, 8192, 8192]);
    let ob = pack_doubles(&[(black.L, black.a, black.b)], 1);
    let ou = pack_doubles(&[(blue.L, blue.a, blue.b)], 1);
    assert!(ob[0] >= 85.0, "Ink amount is not right: {}", ob[0]);
    assert!(ou[0] >= 90.0, "Ink amount is not right: {}", ou[0]);
}

/// Planar layout with several pixels: plane k starts at `k * n`; each pixel matches its single-pixel run.
#[test]
fn pack_doubles_planar_multi_pixel_matches_single() {
    let labs = [(0.0, 0.0, 0.0), (0.0, -128.0, -128.0), (50.0, 10.0, -20.0), (100.0, 0.0, 0.0)];
    let all = pack_doubles(&labs, 4);
    for (i, l) in labs.iter().enumerate() {
        let one = pack_doubles(&[*l], 1);
        for ch in 0..4 {
            assert_eq!(all[ch * 4 + i].to_bits(), one[ch].to_bits(), "pixel {i} channel {ch}");
        }
    }
}
