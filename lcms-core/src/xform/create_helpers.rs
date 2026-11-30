//! Transform creation helpers. C: the static helpers of src/cmsxform.c that cmsCreateExtendedTransform uses
//! (`AllocEmptyTransform`, `GetXFormColorSpaces`, `IsProperColorSpace`, `NormalizeXYZ`, `SetWhitePoint`) and
//! `cmsChangeBuffersFormat`. Unit: xform-create-helpers.
//!
//! * The single formatter slot per side of [`Transform`] (see `state.rs`) holds the float formatter for float
//!   transforms and the 16-bit one otherwise. In the plug-in branch C fills both pairs; here the 16-bit formatter
//!   is stored when it exists, else the float one. The plug-in kernel is the only user of those.
//! DIVERGENCE(xform-create-helpers): see port/DIVERGENCES.md (single formatter slot; UserData; no NULL profiles).
//! * C `p->UserData` is left `None`; a plug-in factory has no way to set it in the Rust trait.
use super::run::{
    cached_xform, cached_xform_gamut_check, float_xform, null_float_xform, null_xform, pack_nothing,
    parallelize_if_suitable, precalculated_xform, precalculated_xform_gamut_check, unroll_nothing,
};
use super::{Kernel, Transform};
use crate::context::Context;
use crate::error::{signal_error, ErrorCode, Result};
use crate::format::{Direction, Formatter, PixelFormat};
use crate::lut::Pipeline;
use crate::opt::optimize_pipeline;
use crate::pack::registry::{formatter_is_float, get_formatter};
use crate::pcs::spaces::{channels_of, lcms_color_space};
use crate::profile::Profile;
use crate::sig::{
    ColorSpaceSig, ProfileClassSig, CMS_PACK_FLAGS_16BITS, CMS_PACK_FLAGS_FLOAT, FLAGS_CAN_CHANGE_FORMATTER,
    FLAGS_COPY_ALPHA, FLAGS_GAMUTCHECK, FLAGS_NOCACHE, FLAGS_NOOPTIMIZE, FLAGS_NULLTRANSFORM,
};
use crate::format::{PT_ANY, PT_Lab, PT_LabV2};
use crate::types::{CieXyz, D50X, D50Y, D50Z, MAX_CHANNELS};

fn fmt16(ctx: &Context, ty: PixelFormat, dir: Direction) -> Option<Formatter> {
    get_formatter(ctx, ty, dir, CMS_PACK_FLAGS_16BITS)
}
fn fmt_float(ctx: &Context, ty: PixelFormat, dir: Direction) -> Option<Formatter> {
    get_formatter(ctx, ty, dir, CMS_PACK_FLAGS_FLOAT)
}

/// C: `AllocEmptyTransform` (src/cmsxform.c). Builds the transform shell: lets a transform plug-in take over,
/// else runs the pipeline optimizer, picks the formatters and the kernel, and mutates `in_fmt`, `out_fmt` and
/// `flags` (in/out parameters in C) exactly as C does. On error the pipeline is dropped (C frees it).
pub fn alloc_empty_transform(
    ctx: &Context,
    lut: Option<Pipeline>,
    intent: u32,
    in_fmt: &mut PixelFormat,
    out_fmt: &mut PixelFormat,
    flags: &mut u32,
) -> Result<Transform> {
    let mut lut = lut;
    let mut p = Transform {
        ctx: ctx.clone(),
        in_fmt: PixelFormat(0),
        out_fmt: PixelFormat(0),
        flags: 0,
        lut: None,
        gamut_check: None,
        from_input: None,
        to_output: None,
        kernel: Kernel::Builtin(null_xform),
        cache_in: [0; MAX_CHANNELS],
        cache_out: [0; MAX_CHANNELS],
        entry_cs: ColorSpaceSig(0),
        exit_cs: ColorSpaceSig(0),
        entry_wp: CieXyz::default(),
        exit_wp: CieXyz::default(),
        sequence: None,
        input_colorants: None,
        output_colorants: None,
        rendering_intent: 0,
        adaptation_state: 0.0,
        worker: None,
        user_data: None,
    };

    if lut.is_some() {
        if *flags & FLAGS_NOOPTIMIZE == 0 {
            // Newest plug-in first (the list is kept in that order), the first that accepts takes control.
            for factory in ctx.xform_plugins() {
                if let Some(k) = factory.make(ctx, &mut lut, in_fmt, out_fmt, flags) {
                    p.lut = lut;
                    p.kernel = Kernel::Plugin(k);
                    p.in_fmt = *in_fmt;
                    p.out_fmt = *out_fmt;
                    p.flags = *flags;
                    // No error if a formatter does not exist: the plug-in decides what to do.
                    p.from_input = fmt16(ctx, *in_fmt, Direction::Input)
                        .or_else(|| fmt_float(ctx, *in_fmt, Direction::Input));
                    p.to_output = fmt16(ctx, *out_fmt, Direction::Output)
                        .or_else(|| fmt_float(ctx, *out_fmt, Direction::Output));
                    p.worker = parallelize_if_suitable(ctx);
                    return Ok(p);
                }
            }
        }
        // Not suitable for a transform plug-in, let's check the pipeline optimizers.
        if let Some(l) = lut.as_mut() {
            optimize_pipeline(ctx, l, intent, in_fmt, out_fmt, flags);
        }
    }
    p.lut = lut;

    if formatter_is_float(*in_fmt) || formatter_is_float(*out_fmt) {
        p.from_input = fmt_float(ctx, *in_fmt, Direction::Input);
        p.to_output = fmt_float(ctx, *out_fmt, Direction::Output);
        if p.from_input.is_none() || p.to_output.is_none() {
            return Err(signal_error(ctx, ErrorCode::UnknownExtension, "Unsupported raster format"));
        }
        p.kernel = if *flags & FLAGS_NULLTRANSFORM != 0 {
            Kernel::Builtin(null_float_xform)
        } else {
            // Float transforms don't use cache, always are non-NULL
            Kernel::Builtin(float_xform)
        };
    } else {
        // Formats are intended to be changed before use
        if in_fmt.0 == 0 && out_fmt.0 == 0 {
            p.from_input = Some(Formatter::In16(unroll_nothing));
            p.to_output = Some(Formatter::Out16(pack_nothing));
            *flags |= FLAGS_CAN_CHANGE_FORMATTER;
        } else {
            p.from_input = fmt16(ctx, *in_fmt, Direction::Input);
            p.to_output = fmt16(ctx, *out_fmt, Direction::Output);
            if p.from_input.is_none() || p.to_output.is_none() {
                return Err(signal_error(ctx, ErrorCode::UnknownExtension, "Unsupported raster format"));
            }
            let bytes_per_pixel_input = in_fmt.bytes();
            if bytes_per_pixel_input == 0 || bytes_per_pixel_input >= 2 {
                *flags |= FLAGS_CAN_CHANGE_FORMATTER;
            }
        }

        p.kernel = if *flags & FLAGS_NULLTRANSFORM != 0 {
            Kernel::Builtin(null_xform)
        } else if *flags & FLAGS_NOCACHE != 0 {
            if *flags & FLAGS_GAMUTCHECK != 0 {
                Kernel::Builtin(precalculated_xform_gamut_check)
            } else {
                Kernel::Builtin(precalculated_xform)
            }
        } else if *flags & FLAGS_GAMUTCHECK != 0 {
            Kernel::Builtin(cached_xform_gamut_check)
        } else {
            Kernel::Builtin(cached_xform)
        };
    }

    // Check consistency for alpha channel copy
    if *flags & FLAGS_COPY_ALPHA != 0 && in_fmt.extra() != out_fmt.extra() {
        return Err(signal_error(ctx, ErrorCode::NotSuitable, "Mismatched alpha channels"));
    }

    p.in_fmt = *in_fmt;
    p.out_fmt = *out_fmt;
    p.flags = *flags;
    p.user_data = None;
    p.worker = parallelize_if_suitable(ctx);
    Ok(p)
}

/// C: `GetXFormColorSpaces` (src/cmsxform.c). Entry and exit colour spaces of a profile chain. `None` is the C
/// `FALSE` (empty chain; a NULL profile cannot occur with `&Profile`).
pub fn get_xform_color_spaces(profiles: &[&Profile]) -> Option<(ColorSpaceSig, ColorSpaceSig)> {
    if profiles.is_empty() {
        return None;
    }
    let n_profiles = profiles.len();
    let mut input = profiles[0].color_space();
    let mut post = input;

    for (i, h) in profiles.iter().enumerate() {
        let is_input = post != ColorSpaceSig::XYZ && post != ColorSpaceSig::LAB;
        let cls = h.device_class();

        let (cs_in, cs_out) = if cls == ProfileClassSig::NAMED_COLOR {
            (ColorSpaceSig::COLOR_1, if n_profiles > 1 { h.pcs() } else { h.color_space() })
        } else if is_input || cls == ProfileClassSig::LINK {
            (h.color_space(), h.pcs())
        } else {
            (h.pcs(), h.color_space())
        };

        if i == 0 {
            input = cs_in;
        }
        post = cs_out;
    }
    Some((input, post))
}

/// C: `IsProperColorSpace` (src/cmsxform.c). Whether pixel format `fmt` suits colour space `check`.
pub fn is_proper_color_space(check: ColorSpaceSig, fmt: PixelFormat) -> bool {
    let space1 = fmt.colorspace() as i32;
    let space2 = lcms_color_space(check);

    if fmt.0 == 0 {
        return true; // Bypass used by linkicc
    }
    if space1 == PT_ANY as i32 {
        return fmt.channels() == channels_of(check);
    }
    if space1 == space2 {
        return true;
    }
    if space1 == PT_LabV2 as i32 && space2 == PT_Lab as i32 {
        return true;
    }
    if space1 == PT_Lab as i32 && space2 == PT_LabV2 as i32 {
        return true;
    }
    false
}

/// C: `NormalizeXYZ` (src/cmsxform.c). Undoes the x100 media white of some old (W2K) profiles.
pub fn normalize_xyz(dest: &mut CieXyz) {
    while dest.X > 2. && dest.Y > 2. && dest.Z > 2. {
        dest.X /= 10.;
        dest.Y /= 10.;
        dest.Z /= 10.;
    }
}

/// C: `SetWhitePoint` (src/cmsxform.c). `None` (no media white tag) gives D50.
pub fn set_white_point(wt_pt: &mut CieXyz, src: Option<&CieXyz>) {
    match src {
        None => {
            wt_pt.X = D50X;
            wt_pt.Y = D50Y;
            wt_pt.Z = D50Z;
        }
        Some(s) => {
            wt_pt.X = s.X;
            wt_pt.Y = s.Y;
            wt_pt.Z = s.Z;
            normalize_xyz(wt_pt);
        }
    }
}

/// C: `cmsChangeBuffersFormat` (src/cmsxform.c). Needs `FLAGS_CAN_CHANGE_FORMATTER` in the original flags.
/// Float formatters and the kernel choice are not touched.
pub fn change_buffers_format(x: &mut Transform, in_fmt: PixelFormat, out_fmt: PixelFormat) -> Result<()> {
    if x.flags & FLAGS_CAN_CHANGE_FORMATTER == 0 {
        return Err(signal_error(
            &x.ctx,
            ErrorCode::NotSuitable,
            "cmsChangeBuffersFormat works only on transforms created originally with 16 bits of precision",
        ));
    }
    let from_input = fmt16(&x.ctx, in_fmt, Direction::Input);
    let to_output = fmt16(&x.ctx, out_fmt, Direction::Output);
    if from_input.is_none() || to_output.is_none() {
        return Err(signal_error(&x.ctx, ErrorCode::UnknownExtension, "Unsupported raster format"));
    }
    x.in_fmt = in_fmt;
    x.out_fmt = out_fmt;
    x.from_input = from_input;
    x.to_output = to_output;
    Ok(())
}

impl Transform {
    /// Test hook: index of the built-in kernel (0 float, 1 null float, 2 null, 3 precalculated, 4 precalculated
    /// with gamut check, 5 cached, 6 cached with gamut check), 99 for a plug-in kernel or any other function.
    #[doc(hidden)]
    pub fn builtin_kernel_index(&self) -> i32 {
        let Kernel::Builtin(f) = &self.kernel else { return 99 };
        let f = *f as usize;
        let all: [usize; 7] = [
            float_xform as usize,
            null_float_xform as usize,
            null_xform as usize,
            precalculated_xform as usize,
            precalculated_xform_gamut_check as usize,
            cached_xform as usize,
            cached_xform_gamut_check as usize,
        ];
        all.iter().position(|&k| k == f).map_or(99, |i| i as i32)
    }
}
