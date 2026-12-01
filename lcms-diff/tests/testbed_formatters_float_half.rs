//! Differential tests for the testbed float/double/half formatter checks and `CheckChangeBufferFormat`
//! (unit `test-formatters-float-half`).
//!
//! - Float pack/unpack pairs of every `CheckFormattersFloat` type: packed bytes, unpacked floats and positions
//!   bit-exact vs C `_cmsGetFormatter` (shim c/shim_formatters_float.c), including formatter presence.
//! - `_cmsHalf2Float` / `_cmsFloat2Half` over all 65536 halves (the testbed loop, exhaustive).
//! - The `CheckChangeBufferFormat` sequence on sRGB->sRGB, C vs Rust, bit-exact outputs.
extern crate lcms_diff; // links the C reference
use core::ffi::c_void;
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::half::{float_to_half, half_to_float};
use lcms_core::pack::registry::get_formatter;
use lcms_core::sig::CMS_PACK_FLAGS_FLOAT;
use lcms_core::types::MAX_CHANNELS;
use lcms_core::virt::rgb::create_srgb_profile;
use lcms_core::xform::Transform;

#[path = "../../lcms-core/tests/formatters_float_formats.rs"]
mod types;

type H = *mut c_void;

extern "C" {
    fn ref_fmtflt_roundtrip(ty: u32, input: *const f32, buf: *mut u8, out: *mut f32, stride: u32, pos: *mut i64) -> i32;
    fn _cmsHalf2Float(h: u16) -> f32;
    fn _cmsFloat2Half(f: f32) -> u16;
    fn cmsCreate_sRGBProfile() -> H;
    fn cmsCloseProfile(h: H) -> i32;
    fn cmsCreateTransform(i: H, inf: u32, o: H, outf: u32, intent: u32, flags: u32) -> H;
    fn cmsChangeBuffersFormat(t: H, inf: u32, outf: u32) -> i32;
    fn cmsDoTransform(t: H, i: *const u8, o: *mut u8, n: u32);
    fn cmsDeleteTransform(t: H);
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

type Run = (Vec<u8>, [u32; 16], [i64; 2]);

fn c_run(ty: PixelFormat, vals: &[f32; 16], stride: u32) -> Option<Run> {
    let mut buf = vec![0u8; 1024];
    let mut out = [0f32; 16];
    let mut pos = [0i64; 2];
    let rc = unsafe { ref_fmtflt_roundtrip(ty.0, vals.as_ptr(), buf.as_mut_ptr(), out.as_mut_ptr(), stride, pos.as_mut_ptr()) };
    if rc != 0 {
        return None;
    }
    Some((buf, out.map(f32::to_bits), pos))
}

fn rust_run(ctx: &Context, ty: PixelFormat, vals: &[f32; 16], stride: u32) -> Option<Run> {
    let f = get_formatter(ctx, ty, Direction::Input, CMS_PACK_FLAGS_FLOAT)?;
    let b = get_formatter(ctx, ty, Direction::Output, CMS_PACK_FLAGS_FLOAT)?;
    let info = TransformInfo { in_fmt: ty, out_fmt: ty, ctx, flags: 0 };
    let mut buf = vec![0u8; 1024];
    let mut out = [0f32; MAX_CHANNELS];
    let p0 = match &b {
        Formatter::OutFloat(p) => p(&info, vals, &mut buf, 0, stride),
        Formatter::DynFloatOut(p) => p(&info, vals, &mut buf, 0, stride),
        _ => panic!("not a float packer"),
    };
    let p1 = match &f {
        Formatter::InFloat(u) => u(&info, &mut out, &buf, 0, stride),
        Formatter::DynFloatIn(u) => u(&info, &mut out, &buf, 0, stride),
        _ => panic!("not a float unroller"),
    };
    Some((buf, out.map(f32::to_bits), [p0 as i64, p1 as i64]))
}

fn compare(ctx: &Context, ty: PixelFormat, name: &str, vals: &[f32; 16], stride: u32) {
    let c = c_run(ty, vals, stride);
    let r = rust_run(ctx, ty, vals, stride);
    match (c, r) {
        (None, None) => {}
        (Some(c), Some(r)) => {
            assert_eq!(c.0, r.0, "{name} stride {stride}: packed bytes, vals {vals:?}");
            assert_eq!(c.1, r.1, "{name} stride {stride}: unpacked floats, vals {vals:?}");
            assert_eq!(c.2, r.2, "{name} stride {stride}: positions");
        }
        (c, r) => panic!("{name}: formatter presence differs, C {} Rust {}", c.is_some(), r.is_some()),
    }
}

#[test]
fn testbed_value_sets_bit_exact() {
    let ctx = Context::new();
    for (ty, name) in types::FORMATS_FLOAT {
        for stride in [1u32, 2] {
            for j in 0..5 {
                let mut v = [0f32; 16];
                for (i, x) in v.iter_mut().enumerate() {
                    *x = (i + j) as f32;
                }
                compare(&ctx, *ty, name, &v, stride);
            }
        }
    }
}

#[test]
fn boundary_and_random_values_bit_exact() {
    let ctx = Context::new();
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    let special = [
        0.0f32, -0.0, 1.0, -1.0, 0.5, 100.0, 65504.0, 65520.0, 1e-8, 6.0e-8, 1e30, -1e30, f32::INFINITY,
        f32::NEG_INFINITY, f32::NAN, f32::MIN_POSITIVE, 255.0, 0.2,
    ];
    for (ty, name) in types::FORMATS_FLOAT {
        for stride in [1u32, 2, 3, 16] {
            for k in 0..120usize {
                let mut v = [0f32; 16];
                for x in v.iter_mut() {
                    *x = if k < special.len() * 2 {
                        special[(rng.next() as usize) % special.len()]
                    } else {
                        f32::from_bits(rng.next() as u32)
                    };
                }
                // NaN payloads are produced by half->float of NaN halves; compare through bits.
                compare(&ctx, *ty, name, &v, stride);
            }
        }
    }
}

#[test]
fn half_all_65536_vs_c_and_testbed_loop() {
    for i in 0..=0xffffu32 {
        let h = i as u16;
        let (r, c) = (half_to_float(h), unsafe { _cmsHalf2Float(h) });
        assert_eq!(r.to_bits(), c.to_bits(), "half2float {h:#06x}");
        assert_eq!(float_to_half(r), unsafe { _cmsFloat2Half(c) }, "float2half {h:#06x}");
        // The testbed's loop (i < 0xffff, non-NaN) must be the identity on the C side as well.
        if i < 0xffff && c == c {
            assert_eq!(unsafe { _cmsFloat2Half(c) } as u32, i, "C round trip {h:#06x}");
        }
    }
}

fn u16b(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}
fn f64b(v: &[f64]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_ne_bytes()).collect()
}

#[test]
fn change_buffer_format_sequence_matches_c() {
    let ctx = Context::new();
    let srgb = create_srgb_profile(&ctx).unwrap();
    let mut rx = Transform::new(&ctx, &srgb, TYPE_RGB_16, Some(&srgb), TYPE_RGB_16, 0, 0).unwrap();
    let (cx, cp) = unsafe {
        let p = cmsCreate_sRGBProfile();
        let x = cmsCreateTransform(p, TYPE_RGB_16.0, p, TYPE_RGB_16.0, 0, 0);
        (x, p)
    };
    assert!(!cx.is_null());
    unsafe { cmsCloseProfile(cp) };

    let mut rng = Rng(0xDEAD_BEEF_1234_5678);
    let words = |rng: &mut Rng| -> [u16; 3] {
        let mut w = [rng.next() as u16, rng.next() as u16, rng.next() as u16];
        if rng.next() % 4 == 0 {
            w[0] = 0;
        }
        w
    };
    let mut run16 = |rx: &Transform, w: [u16; 3]| {
        let mut ro = [0u8; 6];
        let mut co = [0u8; 6];
        rx.apply(&u16b(&w), &mut ro, 1);
        unsafe { cmsDoTransform(cx, u16b(&w).as_ptr(), co.as_mut_ptr(), 1) };
        assert_eq!(ro, co, "16-bit {w:?}");
    };
    let fixed = [[0, 0, 0], [120, 0, 0], [0, 222, 255], [0, 0, 123], [154, 234, 0], [65535, 65535, 65535]];
    for w in fixed {
        run16(&rx, w);
    }
    for _ in 0..500 {
        let w = words(&mut rng);
        run16(&rx, w);
    }

    rx.change_buffers_format(TYPE_BGR_16, TYPE_RGB_16).unwrap();
    assert_eq!(unsafe { cmsChangeBuffersFormat(cx, TYPE_BGR_16.0, TYPE_RGB_16.0) }, 1);
    for w in fixed {
        run16(&rx, w);
    }
    for _ in 0..500 {
        let w = words(&mut rng);
        run16(&rx, w);
    }

    rx.change_buffers_format(TYPE_RGB_DBL, TYPE_RGB_DBL).unwrap();
    assert_eq!(unsafe { cmsChangeBuffersFormat(cx, TYPE_RGB_DBL.0, TYPE_RGB_DBL.0) }, 1);
    let mut dbls = vec![[0.20, 0.0, 0.0], [0.0, 0.9, 1.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0]];
    for _ in 0..500 {
        let f = |r: &mut Rng| (r.next() % 1_000_001) as f64 / 1_000_000.0;
        dbls.push([f(&mut rng), f(&mut rng), f(&mut rng)]);
    }
    for d in dbls {
        let mut ro = [0u8; 24];
        let mut co = [0u8; 24];
        rx.apply(&f64b(&d), &mut ro, 1);
        unsafe { cmsDoTransform(cx, f64b(&d).as_ptr(), co.as_mut_ptr(), 1) };
        assert_eq!(ro, co, "double {d:?}");
    }
    unsafe { cmsDeleteTransform(cx) };
}
