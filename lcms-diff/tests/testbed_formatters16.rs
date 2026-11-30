//! Differential tests for the testbed 16-bit formatter round trips (unit `test-formatters16`).
//!
//! For every type of `CheckFormatters16` (the table is shared with `lcms-core/tests/formatters16.rs`), the C
//! `_cmsGetFormatter` pack/unpack pair and the Rust pair are driven with the testbed value sets, boundary
//! values and random values, at strides 1 and 2 (and a few others). The packed bytes, the unpacked words and
//! the returned positions must match bit for bit. Also, formatters must be absent or present on both sides.
extern crate lcms_diff; // links the C reference
use lcms_core::context::Context;
use lcms_core::format::*;
use lcms_core::pack::registry::get_formatter;
use lcms_core::sig::CMS_PACK_FLAGS_16BITS;
use lcms_core::types::MAX_CHANNELS;

#[path = "../../lcms-core/tests/formatters16_types.rs"]
mod types;

extern "C" {
    fn ref_fmt16_roundtrip(
        ty: u32,
        input: *const u16,
        buf: *mut u8,
        out: *mut u16,
        stride: u32,
        pos: *mut i64,
    ) -> i32;
}

const BUF: usize = 1024;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

fn c_run(ty: PixelFormat, vals: &[u16; 16], stride: u32) -> Option<(Vec<u8>, [u16; 16], [i64; 2])> {
    let mut buf = vec![0u8; BUF];
    let mut out = [0u16; 16];
    let mut pos = [0i64; 2];
    let rc = unsafe {
        ref_fmt16_roundtrip(ty.0, vals.as_ptr(), buf.as_mut_ptr(), out.as_mut_ptr(), stride, pos.as_mut_ptr())
    };
    if rc != 0 {
        return None;
    }
    Some((buf, out, pos))
}

fn rust_run(
    ctx: &Context,
    ty: PixelFormat,
    vals: &[u16; 16],
    stride: u32,
) -> Option<(Vec<u8>, [u16; 16], [i64; 2])> {
    let f = get_formatter(ctx, ty, Direction::Input, CMS_PACK_FLAGS_16BITS)?;
    let b = get_formatter(ctx, ty, Direction::Output, CMS_PACK_FLAGS_16BITS)?;
    let info = TransformInfo { in_fmt: ty, out_fmt: ty, ctx, flags: 0 };
    let mut buf = vec![0u8; BUF];
    let mut out = [0u16; MAX_CHANNELS];
    let p0 = match &b {
        Formatter::Out16(p) => p(&info, vals, &mut buf, 0, stride),
        Formatter::Dyn16Out(p) => p(&info, vals, &mut buf, 0, stride),
        _ => panic!("not a 16-bit packer"),
    };
    let p1 = match &f {
        Formatter::In16(u) => u(&info, &mut out, &buf, 0, stride),
        Formatter::Dyn16In(u) => u(&info, &mut out, &buf, 0, stride),
        _ => panic!("not a 16-bit unroller"),
    };
    Some((buf, out, [p0 as i64, p1 as i64]))
}

fn compare(ctx: &Context, ty: PixelFormat, name: &str, vals: &[u16; 16], stride: u32) {
    let c = c_run(ty, vals, stride);
    let r = rust_run(ctx, ty, vals, stride);
    match (c, r) {
        (None, None) => {}
        (Some(c), Some(r)) => {
            assert_eq!(c.2, r.2, "{name}: positions, stride {stride}, vals {vals:?}");
            assert_eq!(c.0, r.0, "{name}: packed bytes, stride {stride}, vals {vals:?}");
            assert_eq!(c.1, r.1, "{name}: unpacked words, stride {stride}, vals {vals:?}");
        }
        (c, r) => panic!("{name}: formatter presence differs, C {} Rust {}", c.is_some(), r.is_some()),
    }
}

#[test]
fn testbed_value_sets_bit_exact() {
    let ctx = Context::new();
    for (ty, name) in types::FORMATS_16 {
        let bytes = ty.bytes();
        for stride in [1u32, 2] {
            for j in 0..5usize {
                let mut v = [0u16; 16];
                for (i, x) in v.iter_mut().enumerate().take(ty.channels() as usize) {
                    *x = (i + j) as u16;
                    if bytes == 1 {
                        *x <<= 8;
                    }
                }
                compare(&ctx, *ty, name, &v, stride);
            }
        }
    }
}

#[test]
fn boundary_and_random_values_bit_exact() {
    let ctx = Context::new();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    const SPECIAL: [u16; 9] = [0, 1, 0xFF, 0x100, 0x7FFF, 0x8000, 0xFF00, 0xFFFE, 0xFFFF];
    for (ty, name) in types::FORMATS_16 {
        for stride in [1u32, 2, 3, 7, 16] {
            for k in 0..(SPECIAL.len() as u64 + 60) {
                let mut v = [0u16; 16];
                for x in v.iter_mut() {
                    *x = if (k as usize) < SPECIAL.len() {
                        SPECIAL[(k as usize + (rng.next() % 3) as usize) % SPECIAL.len()]
                    } else {
                        rng.next() as u16
                    };
                }
                if k == 0 {
                    v = [0; 16];
                } else if k == 1 {
                    v = [0xFFFF; 16];
                }
                compare(&ctx, *ty, name, &v, stride);
            }
        }
    }
}
