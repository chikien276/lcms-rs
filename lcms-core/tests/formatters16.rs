//! Testbed port, 16-bit formatter round trips (unit `test-formatters16`).
//!
//! C: `testbed/testcms2.c` lines 3905-4160 (`CheckSingleFormatter16`, `CheckFormatters16`).
//! Bit-exact comparison against the C library lives in `lcms-diff/tests/testbed_formatters16.rs`.
//!
//! The `_cmsTRANSFORM` stub of C only carries the input/output format; here it is `TransformInfo`.
//! The "useful for debug" replay at stride 1 is dropped (it has no effect on the result).
mod common;

use common::*;
use lcms_core::format::*;
use lcms_core::pack::registry::get_formatter;
use lcms_core::sig::CMS_PACK_FLAGS_16BITS;
use lcms_core::types::MAX_CHANNELS;

/// C: `CheckSingleFormatter16`. Pack then unpack five value sets (`i + j`, shifted by 8 for 8-bit formats).
fn check_single_formatter16(h: &Harness, ty: PixelFormat, text: &str) -> TestResult {
    let info = TransformInfo { in_fmt: ty, out_fmt: ty, ctx: &h.ctx, flags: 0 };

    let f = get_formatter(&h.ctx, ty, Direction::Input, CMS_PACK_FLAGS_16BITS);
    let b = get_formatter(&h.ctx, ty, Direction::Output, CMS_PACK_FLAGS_16BITS);
    let (unroll, pack) = match (f, b) {
        (Some(f), Some(b)) => (f, b),
        _ => return Err(format!("no formatter for {text}")),
    };

    let n_channels = ty.channels() as usize;
    let bytes = ty.bytes();
    let mut buffer = [0u8; 1024];

    for j in 0..5usize {
        let mut values = [0u16; MAX_CHANNELS];
        for (i, v) in values.iter_mut().enumerate().take(n_channels) {
            *v = (i + j) as u16;
            if bytes == 1 {
                *v <<= 8;
            }
        }
        run_pack(&pack, &info, &values, &mut buffer, 2)
            .ok_or_else(|| format!("{text}: not a 16-bit packer"))?;
        let mut out = [0u16; MAX_CHANNELS];
        run_unroll(&unroll, &info, &mut out, &buffer, 2)
            .ok_or_else(|| format!("{text}: not a 16-bit unroller"))?;

        for i in 0..n_channels {
            if bytes == 1 {
                out[i] >>= 8;
            }
            if out[i] as usize != i + j {
                return Err(format!("{text} failed"));
            }
        }
    }
    Ok(())
}

fn run_pack(
    f: &Formatter,
    info: &TransformInfo,
    w: &[u16; MAX_CHANNELS],
    buf: &mut [u8],
    stride: u32,
) -> Option<usize> {
    match f {
        Formatter::Out16(p) => Some(p(info, w, buf, 0, stride)),
        Formatter::Dyn16Out(p) => Some(p(info, w, buf, 0, stride)),
        _ => None,
    }
}

fn run_unroll(
    f: &Formatter,
    info: &TransformInfo,
    w: &mut [u16; MAX_CHANNELS],
    buf: &[u8],
    stride: u32,
) -> Option<usize> {
    match f {
        Formatter::In16(u) => Some(u(info, w, buf, 0, stride)),
        Formatter::Dyn16In(u) => Some(u(info, w, buf, 0, stride)),
        _ => None,
    }
}

#[path = "formatters16_types.rs"]
mod types;
use types::FORMATS_16;

#[test]
fn formatters16() {
    check("Check formatters (16 bits)", |h| {
        // C stops at the first failure (FormatterFailed); `?` does the same.
        for (ty, name) in FORMATS_16 {
            check_single_formatter16(h, *ty, name)?;
        }
        Ok(())
    });
}
