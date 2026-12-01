//! PostScript level 2 resource generation (`cmsps2.c`): CSA and CRD. Units: ps2-writer-static, ps2-gamma-clut,
//! ps2-csa, ps2-crd-api (this file: CRD generation and the public entry points).
//!
//! C writes into a `cmsIOHANDLER`; here the entry points take an [`IoHandler`] (or an optional caller buffer,
//! where `None` is the size-only NULL handler). DIVERGENCE(ps2-crd-api): The `Created:` header line of a CRD needs a time, which C
//! reads from `time()`/`ctime()` in local time. Here the caller supplies a [`Clock`] (D13), and the clock's
//! UTC time is printed.
pub mod clut;
pub mod csa;
pub mod emit;

use crate::error::{signal_error, ErrorCode, Result};
use crate::format::{TYPE_Lab_16, TYPE_Lab_DBL, TYPE_NAMED_COLOR_INDEX};
use crate::io::{Clock, IoHandler, MemIo, NullIo};
use crate::iccio::info::read_media_white_point;
use crate::opt::optimize_pipeline;
use crate::pack::registry::formatter_for_colorspace_of_profile;
use crate::profile::Profile;
use crate::samp::detect::detect_black_point;
use crate::sig::{
    ProfileClassSig, StageSig, TagSig, FLAGS_BLACKPOINTCOMPENSATION, FLAGS_FORCE_CLUT,
    FLAGS_NODEFAULTRESOURCEDEF, FLAGS_NOWHITEONWHITEFIXUP, INTENT_ABSOLUTE_COLORIMETRIC,
    INTENT_RELATIVE_COLORIMETRIC,
};
use crate::tagtypes::TagValue;
use crate::virt::simple::create_lab4_profile;
use crate::xform::Transform;
use alloc::format;
use alloc::vec::Vec;
use clut::write_clut;
use csa::generate_csa;
use emit::{
    build_colorant_list, emit_header, emit_intent, emit_pqr_stage, emit_ps_escaped, emit_white_black_d50,
    emit_xyz2lab, header_ascii, PsWriter,
};

/// C: `cmsPSResourceType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PsResourceType {
    /// `cmsPS_RESOURCE_CSA`
    Csa,
    /// `cmsPS_RESOURCE_CRD`
    Crd,
}

/// C: `WriteOutputLUT` (src/cmsps2.c). Lab to profile CRD, always a forced CLUT.
///
/// Errors where C returns FALSE; as in C, the text already written stays in the sink.
pub fn write_output_lut(w: &mut PsWriter<'_>, profile: &Profile, intent: u32, flags: u32) -> Result<()> {
    let ctx = profile.context();
    let do_bpc = flags & FLAGS_BLACKPOINTCOMPENSATION != 0;
    let mut fix_white = flags & FLAGS_NOWHITEONWHITEFIXUP == 0;
    let mut in_frm = TYPE_Lab_16;

    let h_lab = create_lab4_profile(ctx, None)?;
    let mut output_format = formatter_for_colorspace_of_profile(profile, 2, false);
    let n_channels = output_format.channels();
    let color_space = profile.color_space();

    // For absolute colorimetric, the LUT is encoded as relative in order to preserve precision.
    let mut relative_intent = intent;
    if relative_intent == INTENT_ABSOLUTE_COLORIMETRIC {
        relative_intent = INTENT_RELATIVE_COLORIMETRIC;
    }

    // Use V4 Lab always
    let xform = Transform::new_multiprofile(ctx, &[&h_lab, profile], TYPE_Lab_DBL, output_format, relative_intent, 0);
    let xform = match xform {
        Ok(x) => x,
        Err(_) => {
            return Err(signal_error(
                ctx,
                ErrorCode::ColorspaceCheck,
                "Cannot create transform Lab -> Profile in CRD creation",
            ));
        }
    };

    let src = xform
        .pipeline()
        .ok_or_else(|| signal_error(ctx, ErrorCode::CorruptionDetected, "Cannot access link for CRD"))?;
    let mut device_link = src
        .dup()
        .map_err(|_| signal_error(ctx, ErrorCode::CorruptionDetected, "Cannot access link for CRD"))?;

    // We need a CLUT
    let mut flags = flags | FLAGS_FORCE_CLUT;
    if !optimize_pipeline(ctx, &mut device_link, relative_intent, &mut in_frm, &mut output_format, &mut flags) {
        return Err(signal_error(ctx, ErrorCode::CorruptionDetected, "Cannot create CLUT table for CRD"));
    }

    w.printf(b"<<\n");
    w.printf(b"/ColorRenderingType 1\n");

    let (_, black_point) = detect_black_point(profile, intent, 0);

    // Emit headers, etc.
    emit_white_black_d50(w, &black_point);
    let absolute_white =
        if intent == INTENT_ABSOLUTE_COLORIMETRIC { Some(read_media_white_point(profile)) } else { None };
    emit_pqr_stage(w, do_bpc, absolute_white.as_ref());
    emit_xyz2lab(w);

    // FIXUP: map Lab (100, 0, 0) to perfect white (see C comment).
    if intent == INTENT_ABSOLUTE_COLORIMETRIC {
        fix_white = false;
    }

    w.printf(b"/RenderTable ");

    if let Some(first) = device_link.stages().first() {
        if first.stage_type() != StageSig::C_LUT {
            return Err(signal_error(ctx, ErrorCode::CorruptionDetected, "Cannot create CLUT, revise your flags!"));
        }
        write_clut(w, first, "<", ">\n", "", "", fix_white, color_space);
    }

    w.printf(format!(" {} {{}} bind ", n_channels));
    for _ in 1..n_channels {
        w.printf(b"dup ");
    }
    w.printf(b"]\n");

    emit_intent(w, intent);
    w.printf(b">>\n");

    if flags & FLAGS_NODEFAULTRESOURCEDEF == 0 {
        w.printf(b"/Current exch /ColorRendering defineresource pop\n");
    }
    Ok(())
}

/// C: `WriteNamedColorCRD` (src/cmsps2.c). The HP spot table of a named colour profile.
pub fn write_named_color_crd(w: &mut PsWriter<'_>, named: &Profile, intent: u32, flags: u32) -> Result<()> {
    let ctx = named.context();
    let output_format = formatter_for_colorspace_of_profile(named, 2, false);
    let n_colorant = output_format.channels();

    let xform = Transform::new(ctx, named, TYPE_NAMED_COLOR_INDEX, None, output_format, intent, flags)?;
    let list = xform
        .named_color_list()
        .ok_or_else(|| crate::cms_err!(Internal, "no named color list"))?;

    w.printf(b"<<\n");
    w.printf(b"(colorlistcomment) (Named profile) \n");
    w.printf(b"(Prefix) [ (Pantone ) (PANTONE ) ]\n");
    w.printf(b"(Suffix) [ ( CV) ( CVC) ( C) ]\n");

    for i in 0..list.count() {
        let Some(info) = list.info(i) else { continue };
        let idx = (i as u16).to_ne_bytes();
        let mut raw = [0u8; 2 * crate::types::MAX_CHANNELS];
        xform.apply(&idx, &mut raw, 1);
        let out: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_ne_bytes([c[0], c[1]])).collect();
        let colorant = build_colorant_list(&out, n_colorant);

        w.printf(b"  (");
        // C copies the name into a 256-byte buffer and escapes up to its first NUL.
        let name: Vec<u8> = info.name.iter().copied().take_while(|&c| c != 0).take(255).collect();
        emit_ps_escaped(w, &name);
        w.printf(format!(") [ {} ]\n", colorant));
    }

    w.printf(b"   >>");
    if flags & FLAGS_NODEFAULTRESOURCEDEF == 0 {
        w.printf(b" /Current exch /HPSpotTable defineresource pop\n");
    }
    Ok(())
}

/// C: `GenerateCRD` (src/cmsps2.c). `Err` where C returns 0.
pub fn generate_crd(
    w: &mut PsWriter<'_>,
    profile: &Profile,
    intent: u32,
    flags: u32,
    clock: &dyn Clock,
) -> Result<()> {
    if flags & FLAGS_NODEFAULTRESOURCEDEF == 0 {
        let text = |sig: TagSig| match profile.read_tag(sig) {
            Ok(Some(v)) => match &*v {
                TagValue::Mlu(m) => header_ascii(Some(m)),
                _ => Vec::new(),
            },
            _ => Vec::new(),
        };
        let desc = text(TagSig::PROFILE_DESCRIPTION);
        let copy = text(TagSig::COPYRIGHT);
        emit_header(w, "Color Rendering Dictionary (CRD)", &desc, &copy, &clock.now_utc());
    }

    if profile.device_class() == ProfileClassSig::NAMED_COLOR {
        write_named_color_crd(w, profile, intent, flags)?;
    } else {
        // CRD are always implemented as LUT
        write_output_lut(w, profile, intent, flags)?;
    }

    if flags & FLAGS_NODEFAULTRESOURCEDEF == 0 {
        w.printf(b"%%EndResource\n");
        w.printf(b"\n% CRD End\n");
    }
    Ok(())
}

/// C: `cmsGetPostScriptColorResource`. Anything but CSA is a CRD. Returns the used space of `io`, or 0 on
/// failure, as in C.
pub fn get_postscript_color_resource(
    kind: PsResourceType,
    profile: &Profile,
    intent: u32,
    flags: u32,
    io: &mut dyn IoHandler,
    clock: &dyn Clock,
) -> u32 {
    let ok = {
        let mut w = PsWriter::new(&mut *io);
        match kind {
            PsResourceType::Csa => generate_csa(&mut w, profile, intent, flags).is_ok(),
            PsResourceType::Crd => generate_crd(&mut w, profile, intent, flags, clock).is_ok(),
        }
    };
    if ok {
        io.used_space()
    } else {
        0
    }
}

/// Shared body of `cmsGetPostScriptCRD` / `cmsGetPostScriptCSA`: `None` is the size-only NULL handler,
/// `Some(buf)` the memory handler, which truncates at `buf.len()`; the used bytes are copied into `buf`.
fn run_with_buffer(
    kind: PsResourceType,
    profile: &Profile,
    intent: u32,
    flags: u32,
    buffer: Option<&mut [u8]>,
    clock: &dyn Clock,
) -> u32 {
    match buffer {
        None => {
            let mut io = NullIo::new();
            get_postscript_color_resource(kind, profile, intent, flags, &mut io, clock)
        }
        Some(buf) => {
            let Ok(mut io) = MemIo::open_write(buf.len() as u32) else { return 0 };
            let used = get_postscript_color_resource(kind, profile, intent, flags, &mut io, clock);
            // C writes straight into the caller's buffer, also when the result is a failure.
            // Only the written prefix is touched; the tail of the caller's buffer stays as it was.
            let written = (io.used_space() as usize).min(buf.len());
            let data = io.into_data();
            buf[..written].copy_from_slice(&data[..written]);
            used
        }
    }
}

/// C: `cmsGetPostScriptCRD`. Builds a Color Rendering Dictionary. `buffer == None` only measures.
pub fn get_postscript_crd(
    profile: &Profile,
    intent: u32,
    flags: u32,
    buffer: Option<&mut [u8]>,
    clock: &dyn Clock,
) -> u32 {
    run_with_buffer(PsResourceType::Crd, profile, intent, flags, buffer, clock)
}

/// C: `cmsGetPostScriptCSA`. Builds a Color Space Array. `buffer == None` only measures. A CSA has no
/// header, so no clock is needed.
pub fn get_postscript_csa(profile: &Profile, intent: u32, flags: u32, buffer: Option<&mut [u8]>) -> u32 {
    run_with_buffer(
        PsResourceType::Csa,
        profile,
        intent,
        flags,
        buffer,
        &crate::io::FixedClock(crate::types::DateTime::default()),
    )
}
