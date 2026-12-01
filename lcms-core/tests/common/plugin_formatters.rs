//! RGB565 formatter plug-ins of `testbed/testplugin.c` (unit `test-plugin-formatters-pack`).
//!
//! C: `TYPE_RGB_565`, `my_Unroll565`, `my_Pack565`, `my_FormatterFactory`, `my_FormatterFactory2`.
//! The C functions walk a `cmsUInt8Number*` and return the advanced pointer. Here the position is an index
//! into the buffer and the new index is returned. The unaligned `*(cmsUInt16Number*)` access becomes
//! `u16::from_ne_bytes` / `to_ne_bytes` (native endianness, as in C).
#![allow(dead_code)]

use lcms_core::format::{
    bytes_sh, channels_sh, colorspace_sh, Direction, Formatter, FormatterFactory, PixelFormat, TransformInfo, PT_RGB,
};
use lcms_core::types::MAX_CHANNELS;

/// C: `CMS_PACK_FLAGS_FLOAT`
pub const CMS_PACK_FLAGS_FLOAT: u32 = 0x0001;

/// C: `TYPE_RGB_565`. Zero bytes per sample and the upper bit set (not a float format).
pub const TYPE_RGB_565: PixelFormat = PixelFormat(colorspace_sh(PT_RGB) | channels_sh(3) | bytes_sh(0) | (1 << 23));

/// C: `my_Unroll565`
pub fn my_unroll565(_info: &TransformInfo, w_in: &mut [u16; MAX_CHANNELS], accum: &[u8], pos: usize, _stride: u32) -> usize {
    let pixel = u16::from_ne_bytes([accum[pos], accum[pos + 1]]) as u32;
    let r = ((pixel & 31) as f64 * 65535.0 / 31.0 + 0.5).floor();
    let g = (((pixel >> 5) & 63) as f64 * 65535.0 / 63.0 + 0.5).floor();
    let b = (((pixel >> 11) & 31) as f64 * 65535.0 / 31.0 + 0.5).floor();
    w_in[2] = r as u16;
    w_in[1] = g as u16;
    w_in[0] = b as u16;
    pos + 2
}

/// C: `my_Pack565`
pub fn my_pack565(_info: &TransformInfo, w_out: &[u16; MAX_CHANNELS], output: &mut [u8], pos: usize, _stride: u32) -> usize {
    let r = ((w_out[2] as f64 * 31.0) / 65535.0 + 0.5).floor() as i32;
    let g = ((w_out[1] as f64 * 63.0) / 65535.0 + 0.5).floor() as i32;
    let b = ((w_out[0] as f64 * 31.0) / 65535.0 + 0.5).floor() as i32;
    let pixel = ((r & 31) | ((g & 63) << 5) | ((b & 31) << 11)) as u16;
    output[pos..pos + 2].copy_from_slice(&pixel.to_ne_bytes());
    pos + 2
}

/// C: `my_FormatterFactory` (input side)
pub struct Factory565In;

impl FormatterFactory for Factory565In {
    fn get(&self, ty: PixelFormat, dir: Direction, flags: u32) -> Option<Formatter> {
        if ty == TYPE_RGB_565 && flags & CMS_PACK_FLAGS_FLOAT == 0 && dir == Direction::Input {
            Some(Formatter::In16(my_unroll565))
        } else {
            None
        }
    }
}

/// C: `my_FormatterFactory2` (output side)
pub struct Factory565Out;

impl FormatterFactory for Factory565Out {
    fn get(&self, ty: PixelFormat, dir: Direction, flags: u32) -> Option<Formatter> {
        if ty == TYPE_RGB_565 && flags & CMS_PACK_FLAGS_FLOAT == 0 && dir == Direction::Output {
            Some(Formatter::Out16(my_pack565))
        } else {
            None
        }
    }
}

/// C: the plug-in chain of `CheckFormattersPlugin`: input factory in `ctx`, output factory in a dup of it,
/// and a dup of that. Returns the innermost context.
pub fn formatters_plugin_context() -> lcms_core::Context {
    use lcms_core::{Context, Plugin};
    use std::sync::Arc;
    let mut ctx = Context::new();
    ctx.register(Plugin::Formatters(Arc::new(Factory565In))).unwrap();
    let mut cpy = ctx.dup(None);
    cpy.register(Plugin::Formatters(Arc::new(Factory565Out))).unwrap();
    cpy.dup(None)
}
