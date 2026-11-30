//! Formatter registry and profile format helpers (unit pack-registry).
//!
//! C: `cmsFormattersFactoryList`, `DupFormatterFactoryList`, `_cmsAllocFormattersPluginChunk`,
//! `_cmsRegisterFormattersPlugin`, `_cmsGetFormatter`, `_cmsFormatterIsFloat`, `_cmsFormatterIs8bit`,
//! `cmsFormatterForColorspaceOfProfile`, `cmsFormatterForPCSOfProfile` (src/cmspack.c, lines 3910-4068).
//!
//! Plug-in factories are kept in `Context::formatter_plugins()`, newest first. That `Vec` replaces the C
//! linked list. `Context` clone replaces `DupFormatterFactoryList` (the order is preserved), and the context
//! constructor replaces `_cmsAllocFormattersPluginChunk`. `_cmsGetFormatter` consults the factories first and
//! falls back to the stock tables of `pack::tables`.

use crate::context::{Context, Plugin};
use crate::format::{
    bytes_sh, channels_sh, colorspace_sh, float_sh, Direction, Formatter, FormatterFactory, PixelFormat,
};
use crate::pack::tables::{get_stock_input_formatter, get_stock_output_formatter};
use crate::pcs::spaces::{channels_of_color_space, lcms_color_space};
use crate::profile::Profile;
use crate::sig::ColorSpaceSig;
use crate::Result;
use alloc::sync::Arc;

/// C: `_cmsRegisterFormattersPlugin` for a factory (src/cmspack.c line 3973). The factory is pushed at the head
/// of the list, so it is consulted before the factories registered earlier.
pub fn register_formatters_plugin(ctx: &mut Context, factory: Arc<dyn FormatterFactory>) -> Result<()> {
    ctx.register(Plugin::Formatters(factory))
}

/// C: `_cmsRegisterFormattersPlugin(ContextID, NULL)`, which resets the factory list to the built-in defaults.
/// Only the formatter factories are dropped. The stock tables are not part of the context.
pub fn reset_formatters_plugins(ctx: &mut Context) {
    Arc::make_mut(&mut ctx.0).formatters.clear();
}

/// C: `_cmsGetFormatter` (src/cmspack.c line 3997).
///
/// Rules, in order, as in C:
/// 1. A format with zero channels has no formatter, and no factory is consulted.
/// 2. Each factory is asked in list order (newest first). The first formatter returned wins. C tests
///    `Fmt16 != NULL`, which for the union is the same as "the factory returned a formatter".
/// 3. Otherwise the stock input or output table is used.
///
/// `None` is the C null formatter.
pub fn get_formatter(ctx: &Context, ty: PixelFormat, dir: Direction, flags: u32) -> Option<Formatter> {
    if ty.channels() == 0 {
        return None;
    }
    for factory in ctx.formatter_plugins() {
        if let Some(f) = factory.get(ty, dir, flags) {
            return Some(f);
        }
    }
    match dir {
        Direction::Input => get_stock_input_formatter(ty, flags),
        Direction::Output => get_stock_output_formatter(ty, flags),
    }
}

/// C: `_cmsFormatterIsFloat` (src/cmspack.c line 4025). `T_FLOAT(Type)`.
pub fn formatter_is_float(ty: PixelFormat) -> bool {
    ty.is_float()
}

/// C: `_cmsFormatterIs8bit` (src/cmspack.c line 4031). `T_BYTES(Type) == 1`.
pub fn formatter_is_8bit(ty: PixelFormat) -> bool {
    ty.bytes() == 1
}

/// C: `cmsFormatterForColorspaceOfProfile` (src/cmspack.c line 4039). Format word for the colour space of
/// `profile` (`cmsGetColorSpace`). `PixelFormat(0)` is the C result 0 for an unsupported colour space.
pub fn formatter_for_colorspace_of_profile(profile: &Profile, n_bytes: u32, is_float: bool) -> PixelFormat {
    format_for_space(profile.color_space(), n_bytes, is_float)
}

/// C: `cmsFormatterForPCSOfProfile` (src/cmspack.c line 4058). Same as the colour-space builder, with the PCS
/// (`cmsGetPCS`). `PixelFormat(0)` for an unsupported PCS.
pub fn formatter_for_pcs_of_profile(profile: &Profile, n_bytes: u32, is_float: bool) -> PixelFormat {
    format_for_space(profile.pcs(), n_bytes, is_float)
}

/// Shared body of both profile builders. C: `FLOAT_SH(Float) | COLORSPACE_SH(bits) | BYTES_SH(nBytes) |
/// CHANNELS_SH(nChans)`, with `nBytes &= 7`.
fn format_for_space(space: ColorSpaceSig, n_bytes: u32, is_float: bool) -> PixelFormat {
    let n_chans = channels_of_color_space(space);
    if n_chans < 0 {
        return PixelFormat(0);
    }
    let bits = lcms_color_space(space) as u32;
    let float = if is_float { 1 } else { 0 };
    let n_bytes = n_bytes & 7;
    PixelFormat(float_sh(float) | colorspace_sh(bits) | bytes_sh(n_bytes) | channels_sh(n_chans as u32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::{
        PixelFormat, TransformInfo, PT_RGB, TYPE_CMYK_8, TYPE_GRAY_FLT, TYPE_RGB_16, TYPE_RGB_8, TYPE_RGB_FLT,
    };
    use crate::sig::{CMS_PACK_FLAGS_16BITS, CMS_PACK_FLAGS_FLOAT};
    use crate::types::MAX_CHANNELS;

    fn probe_in(_: &TransformInfo, w: &mut [u16; MAX_CHANNELS], _: &[u8], pos: usize, _: u32) -> usize {
        w[0] = 0x1111;
        pos + 1
    }
    fn probe_in2(_: &TransformInfo, w: &mut [u16; MAX_CHANNELS], _: &[u8], pos: usize, _: u32) -> usize {
        w[0] = 0x2222;
        pos + 2
    }
    fn probe_in3(_: &TransformInfo, w: &mut [u16; MAX_CHANNELS], _: &[u8], pos: usize, _: u32) -> usize {
        w[0] = 0x3333;
        pos + 3
    }

    /// Answers every format with `probe_in`.
    struct Everything;
    impl FormatterFactory for Everything {
        fn get(&self, _: PixelFormat, _: Direction, _: u32) -> Option<Formatter> {
            Some(Formatter::In16(probe_in))
        }
    }
    /// Answers only 3-channel formats.
    struct ThreeChannels;
    impl FormatterFactory for ThreeChannels {
        fn get(&self, ty: PixelFormat, _: Direction, _: u32) -> Option<Formatter> {
            (ty.channels() == 3).then_some(Formatter::In16(probe_in2))
        }
    }
    /// Answers every format with `probe_in3`.
    struct Third;
    impl FormatterFactory for Third {
        fn get(&self, _: PixelFormat, _: Direction, _: u32) -> Option<Formatter> {
            Some(Formatter::In16(probe_in3))
        }
    }

    fn run_in16(f: &Formatter, fmt: PixelFormat, ctx: &Context) -> u16 {
        let Formatter::In16(func) = f else { panic!("expected a 16-bit unroller") };
        let info = TransformInfo { in_fmt: fmt, out_fmt: fmt, ctx, flags: 0 };
        let mut w = [0u16; MAX_CHANNELS];
        func(&info, &mut w, &[0u8; 64], 0, 0);
        w[0]
    }

    #[test]
    fn zero_channel_format_has_no_formatter_even_with_plugins() {
        let mut ctx = Context::new();
        register_formatters_plugin(&mut ctx, Arc::new(Everything)).unwrap();
        assert!(get_formatter(&ctx, PixelFormat(0), Direction::Input, CMS_PACK_FLAGS_16BITS).is_none());
    }

    #[test]
    fn newest_factory_is_consulted_first() {
        let mut ctx = Context::new();
        register_formatters_plugin(&mut ctx, Arc::new(Everything)).unwrap();
        register_formatters_plugin(&mut ctx, Arc::new(ThreeChannels)).unwrap();
        // ThreeChannels was registered last, so it answers RGB first.
        let f = get_formatter(&ctx, TYPE_RGB_8, Direction::Input, CMS_PACK_FLAGS_16BITS).unwrap();
        assert_eq!(run_in16(&f, TYPE_RGB_8, &ctx), 0x2222);
        // Four-channel formats fall through to Everything.
        let f = get_formatter(&ctx, TYPE_CMYK_8, Direction::Input, CMS_PACK_FLAGS_16BITS).unwrap();
        assert_eq!(run_in16(&f, TYPE_CMYK_8, &ctx), 0x1111);
    }

    #[test]
    fn declining_factories_fall_through_to_stock() {
        let mut ctx = Context::new();
        register_formatters_plugin(&mut ctx, Arc::new(ThreeChannels)).unwrap();
        let f = get_formatter(&ctx, TYPE_RGB_8, Direction::Input, CMS_PACK_FLAGS_16BITS).unwrap();
        assert_eq!(run_in16(&f, TYPE_RGB_8, &ctx), 0x2222);
        // Stock path: a 4-channel 8-bit format is a stock 16-bit unroller, not the probe.
        let f = get_formatter(&ctx, TYPE_CMYK_8, Direction::Input, CMS_PACK_FLAGS_16BITS).unwrap();
        assert!(matches!(f, Formatter::In16(g) if g as usize != probe_in as *const () as usize));
    }

    #[test]
    fn stock_selection_matches_pack_tables_when_no_plugin_answers() {
        let ctx = Context::new();
        let via_registry = get_formatter(&ctx, TYPE_RGB_8, Direction::Output, CMS_PACK_FLAGS_16BITS);
        let via_table = get_stock_output_formatter(TYPE_RGB_8, CMS_PACK_FLAGS_16BITS);
        match (via_registry, via_table) {
            (Some(Formatter::Out16(a)), Some(Formatter::Out16(b))) => assert_eq!(a as usize, b as usize),
            _ => panic!("both must select a 16-bit packer"),
        }
        let f = get_formatter(&ctx, TYPE_GRAY_FLT, Direction::Input, CMS_PACK_FLAGS_FLOAT);
        assert!(matches!(f, Some(Formatter::InFloat(_))));
    }

    #[test]
    fn reset_drops_factories_and_keeps_stock() {
        let mut ctx = Context::new();
        register_formatters_plugin(&mut ctx, Arc::new(Everything)).unwrap();
        reset_formatters_plugins(&mut ctx);
        let f = get_formatter(&ctx, TYPE_RGB_8, Direction::Input, CMS_PACK_FLAGS_16BITS).unwrap();
        assert!(matches!(f, Formatter::In16(g) if g as usize != probe_in as *const () as usize));
    }

    #[test]
    fn clone_keeps_factory_order() {
        let mut ctx = Context::new();
        register_formatters_plugin(&mut ctx, Arc::new(Everything)).unwrap();
        register_formatters_plugin(&mut ctx, Arc::new(ThreeChannels)).unwrap();
        register_formatters_plugin(&mut ctx, Arc::new(Third)).unwrap();
        let dup = ctx.dup(None);
        // Third is newest and answers everything.
        let f = get_formatter(&dup, TYPE_RGB_8, Direction::Input, CMS_PACK_FLAGS_16BITS).unwrap();
        assert_eq!(run_in16(&f, TYPE_RGB_8, &dup), 0x3333);
        // The original is unchanged by the duplicate.
        let f = get_formatter(&ctx, TYPE_RGB_8, Direction::Input, CMS_PACK_FLAGS_16BITS).unwrap();
        assert_eq!(run_in16(&f, TYPE_RGB_8, &ctx), 0x3333);
    }

    #[test]
    fn format_class_predicates() {
        assert!(formatter_is_float(TYPE_RGB_FLT));
        assert!(!formatter_is_float(TYPE_RGB_8));
        assert!(formatter_is_8bit(TYPE_RGB_8));
        assert!(!formatter_is_8bit(TYPE_RGB_16));
        // Double (bytes field 0) is not 8-bit.
        assert!(!formatter_is_8bit(PixelFormat(TYPE_RGB_FLT.0 & !7)));
    }

    #[test]
    fn profile_builders_give_rgb_formats() {
        let ctx = Context::new();
        let mut p = Profile::placeholder(&ctx);
        p.set_color_space(ColorSpaceSig::RGB);
        p.set_pcs(ColorSpaceSig::LAB);
        assert_eq!(formatter_for_colorspace_of_profile(&p, 1, false), TYPE_RGB_8);
        assert_eq!(formatter_for_colorspace_of_profile(&p, 4, true), TYPE_RGB_FLT);
        // nBytes is masked with 7: 8 becomes 0 (double), 9 becomes 1.
        assert_eq!(formatter_for_colorspace_of_profile(&p, 8, true).0, TYPE_RGB_FLT.0 & !7);
        assert_eq!(formatter_for_colorspace_of_profile(&p, 9, false), TYPE_RGB_8);
        // PCS of a Lab-PCS profile: 3 channels, Lab colourspace bits.
        let pcs = formatter_for_pcs_of_profile(&p, 2, false);
        assert_eq!(pcs.channels(), 3);
        assert_eq!(pcs.colorspace(), crate::format::PT_Lab);
        assert_eq!(pcs.bytes(), 2);
    }

    #[test]
    fn unsupported_colorspace_gives_zero_format() {
        let ctx = Context::new();
        let mut p = Profile::placeholder(&ctx);
        p.set_color_space(ColorSpaceSig(0x6E6F6E65)); // "none": no channel count
        assert_eq!(formatter_for_colorspace_of_profile(&p, 2, false), PixelFormat(0));
        assert_eq!(formatter_for_pcs_of_profile(&p, 2, false), PixelFormat(0));
        // Sanity: a known space keeps its colour bits.
        assert_eq!(colorspace_sh(PT_RGB) >> 16, PT_RGB);
    }
}
